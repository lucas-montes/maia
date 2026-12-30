//! Receipt line ↔ ingredient, and the price the line records.
//!
//! A receipt is in the shop's language and rarely prints a barcode, so a name
//! that merely looks alike only *suggests*. What is trusted is what the user
//! already matched at the same store: every match links the store's product
//! for this printed name (and this article code, see [`super::catalog`]) to
//! that ingredient, in that package. The next receipt from the store prices
//! the same line by itself.
//!
//! The price comes from the reading: the line total after its own discount;
//! a weighed line (`1.234 kg`) is priced by its weight, a counted one per
//! piece. Each price and each learned name is an effect of the receipt.
//! Undoing a price also forgets the name it was learned or applied from, and
//! rejects that ingredient for that line, so it is not learned again from it.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};

use super::catalog::{self, LineProduct};
use super::effects::{self, Effect, NewEffect, UndoError};
use super::text::{self, normalize, overlap, tokens};
use super::transactions::receipt_day;
use super::{AUTO, MANUAL};
use crate::receipt_ocr::{ParsedItem, ParsedReceipt};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LineMatch {
    pub ingredient_id: String,
    pub ingredient_name: String,
    pub ingredient_price_id: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IngredientCandidate {
    pub id: String,
    pub name: String,
    pub brand: Option<String>,
    pub score: f64,
    /// The store already knows this printed name as this ingredient.
    pub learned: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LineView {
    pub line: usize,
    pub name: String,
    pub kind: String,
    pub quantity: Option<f64>,
    pub unit: Option<String>,
    pub price: f64,
    pub currency: String,
    pub matched: Option<LineMatch>,
    pub candidates: Vec<IngredientCandidate>,
    /// The candidate to offer for the line's product ([likely]).
    pub likely: Option<String>,
    /// The product the line is, once the receipt has a store.
    pub product: Option<LineProduct>,
    /// For a sold line without a product, the store's products it may be.
    pub product_candidates: Vec<catalog::ProductCandidate>,
}

/// The key a printed name is learned under.
pub fn printed_key(item: &ParsedItem) -> String {
    normalize(&item.name)
}

pub fn code_key(item: &ParsedItem) -> Option<String> {
    item.code
        .as_deref()
        .map(|c| {
            c.chars()
                .filter(char::is_ascii_alphanumeric)
                .collect::<String>()
        })
        .filter(|c| c.len() >= 4)
        .map(|c| format!("code:{c}"))
}

/// What the line cost, and how many grams that bought when the reading says.
pub fn price_of(item: &ParsedItem) -> (f64, Option<f64>) {
    let q = item.quantity.filter(|q| *q > 0.0);
    match (item.unit.as_deref(), q) {
        (Some("kg") | Some("l"), Some(q)) => (item.price, Some(q * 1000.0)),
        (Some("g") | Some("ml"), Some(q)) => (item.price, Some(q)),
        (_, Some(q)) if q > 1.0 => (item.unit_price.unwrap_or(item.price / q), None),
        _ => (item.price, None),
    }
}

/// A live match of the line, unless the line now reads as something else.
pub(super) fn current_match(
    conn: &Connection,
    receipt_id: &str,
    line: usize,
    item: &ParsedItem,
) -> rusqlite::Result<Option<LineMatch>> {
    let row: Option<(String, String, Option<String>, String, Option<String>)> = conn
        .query_row(
            "SELECT m.printed, m.ingredient_id, m.ingredient_price_id, m.source, i.name
             FROM receipt_line_matches m LEFT JOIN ingredients i ON i.id = m.ingredient_id
             WHERE m.receipt_id = ?1 AND m.line = ?2",
            params![receipt_id, line as i64],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    Ok(row
        .filter(|(printed, ..)| *printed == printed_key(item))
        .map(
            |(_, ingredient_id, ingredient_price_id, source, name)| LineMatch {
                ingredient_id,
                ingredient_name: name.unwrap_or_default(),
                ingredient_price_id,
                source,
            },
        ))
}

fn store_of(conn: &Connection, receipt_id: &str) -> rusqlite::Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT store_id FROM receipts WHERE id = ?1",
            params![receipt_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten())
}

struct Alias {
    ingredient_id: String,
    package_grams: Option<f64>,
}

/// The ingredient the store's product for this line is linked to: the code's
/// product first, then the name's.
fn alias(conn: &Connection, store_id: &str, item: &ParsedItem) -> rusqlite::Result<Option<Alias>> {
    for key in catalog::keys_of(item) {
        let found = conn
            .query_row(
                "SELECT p.ingredient_id, CASE WHEN p.package_unit = 'g' THEN p.package_amount END FROM product_keys k
                 JOIN products p ON p.id = k.product_id AND p.deleted_at IS NULL
                 JOIN ingredients i ON i.id = p.ingredient_id AND i.deleted_at IS NULL
                 WHERE k.store_id = ?1 AND k.key = ?2",
                params![store_id, key],
                |r| {
                    Ok(Alias {
                        ingredient_id: r.get(0)?,
                        package_grams: r.get(1)?,
                    })
                },
            )
            .optional()?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

/// From this score up, the best candidate is offered as the line's (or the
/// product's) likely ingredient: below half the printed words it is mostly
/// a shared word ("filet", "xxl").
pub const LIKELY_INGREDIENT: f64 = 0.5;

/// A live ingredient, as the scoring sees it.
#[derive(Debug, Clone)]
pub struct Ingredient {
    pub id: String,
    pub name: String,
    pub brand: Option<String>,
    pub barcode: Option<String>,
}

/// Every live ingredient that is not archived.
pub fn live_ingredients(conn: &Connection) -> rusqlite::Result<Vec<Ingredient>> {
    conn.prepare(
        "SELECT id, name, brand, barcode FROM ingredients WHERE deleted_at IS NULL AND is_archived = 0",
    )?
    .query_map([], |r| {
        Ok(Ingredient {
            id: r.get(0)?,
            name: r.get(1)?,
            brand: r.get(2)?,
            barcode: r.get(3)?,
        })
    })?
    .collect()
}

/// How much a printing ([printed], its tokens, and [code]) looks like an
/// ingredient: the share of the printed words in its name and brand, plus 2
/// for the same barcode.
pub fn ingredient_score(
    printed: &[String],
    code: Option<&str>,
    name: &str,
    brand: Option<&str>,
    barcode: Option<&str>,
) -> f64 {
    let mut words = tokens(name);
    words.extend(brand.map(tokens).unwrap_or_default());
    let mut score = overlap(printed, &words);
    let code = code.map(text::tax_key);
    if code.is_some() && barcode.map(text::tax_key) == code {
        score += 2.0;
    }
    score
}

/// The candidate to offer, of [candidates] best first: the learned one, or
/// the first at [LIKELY_INGREDIENT] or above.
pub fn likely(candidates: &[IngredientCandidate]) -> Option<&IngredientCandidate> {
    candidates
        .iter()
        .find(|c| c.learned || c.score >= LIKELY_INGREDIENT)
}

/// Every line of the reading, what it is matched to, and for an unmatched
/// product the ingredients it may be, best first.
pub fn lines(
    conn: &Connection,
    receipt_id: &str,
    reading: &ParsedReceipt,
) -> rusqlite::Result<Vec<LineView>> {
    let store = store_of(conn, receipt_id)?;
    let ingredients = live_ingredients(conn)?;
    let mut products: std::collections::HashMap<usize, LineProduct> =
        catalog::of_lines(conn, receipt_id)?.into_iter().collect();
    let mut out = Vec::with_capacity(reading.items.len());
    for (i, item) in reading.items.iter().enumerate() {
        let product = products.remove(&i);
        let matched = current_match(conn, receipt_id, i, item)?;
        let mut candidates = Vec::new();
        if matched.is_none() && item.kind() == "product" {
            let learned = match &store {
                Some(s) => alias(conn, s, item)?.map(|a| a.ingredient_id),
                None => None,
            };
            let printed = tokens(&item.name);
            for Ingredient {
                id,
                name,
                brand,
                barcode,
            } in &ingredients
            {
                if effects::is_rejected(
                    conn,
                    receipt_id,
                    effects::REJECT_INGREDIENT,
                    id,
                    Some(i as i64),
                )? {
                    continue;
                }
                let mut score = ingredient_score(
                    &printed,
                    item.code.as_deref(),
                    name,
                    brand.as_deref(),
                    barcode.as_deref(),
                );
                let is_learned = learned.as_deref() == Some(id.as_str());
                if is_learned {
                    score += 3.0;
                }
                if score > 0.0 {
                    candidates.push(IngredientCandidate {
                        id: id.clone(),
                        name: name.clone(),
                        brand: brand.clone(),
                        score,
                        learned: is_learned,
                    });
                }
            }
            candidates.sort_by(|a, b| {
                b.score
                    .partial_cmp(&a.score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            candidates.truncate(5);
        }
        out.push(LineView {
            line: i,
            name: item.name.clone(),
            kind: item.kind().to_string(),
            quantity: item.quantity,
            unit: item.unit.clone(),
            price: item.price,
            currency: if item.currency.is_empty() {
                reading.currency.clone()
            } else {
                item.currency.clone()
            },
            matched,
            likely: likely(&candidates).map(|c| c.id.clone()),
            candidates,
            product_candidates: match (&product, &store) {
                (None, Some(s)) if item.kind() == "product" => catalog::candidates(conn, s, item)?,
                _ => Vec::new(),
            },
            product,
        });
    }
    Ok(out)
}

/// What a match records beyond the line.
pub struct MatchInput<'a> {
    pub ingredient_id: &'a str,
    /// Grams in the package, when the reading does not say (a counted line).
    pub package_grams: Option<f64>,
    pub source_url: Option<&'a str>,
    /// Learn the printed name (and code) for the store. A rule applying a
    /// learned name does not learn it again.
    pub learn: bool,
    pub source: &'a str,
}

/// Matches one line to an ingredient and records its price, at the receipt's
/// store, dated on the receipt's day. Runs in the caller's transaction.
pub fn match_line(
    conn: &Connection,
    receipt_id: &str,
    reading: &ParsedReceipt,
    line: usize,
    input: MatchInput<'_>,
    now: i64,
) -> anyhow::Result<String> {
    let Some(item) = reading.items.get(line) else {
        anyhow::bail!("the receipt has no line {line}");
    };
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM ingredients WHERE id = ?1 AND deleted_at IS NULL)",
        params![input.ingredient_id],
        |r| r.get(0),
    )?;
    if !exists {
        anyhow::bail!("ingredient {} not found", input.ingredient_id);
    }
    // A price needs a store. A manual match on a receipt with none makes one
    // from the reading, as the old match did by name.
    let store_id = match store_of(conn, receipt_id)? {
        Some(s) => s,
        None => match super::stores::resolve(conn, receipt_id, reading, now)? {
            Some(s) => s,
            None => super::stores::create(
                conn,
                receipt_id,
                &super::stores::Issuer::of(reading),
                None,
                input.source,
                now,
            )?,
        },
    };

    // Replacing an earlier match of the line ends it first.
    if let Some(previous) = current_match(conn, receipt_id, line, item)? {
        for e in effects::for_receipt(conn, receipt_id)? {
            if e.undone_at.is_none()
                && e.line == Some(line as i64)
                && e.kind == effects::PRICE_RECORDED
            {
                undo_price(conn, &e, false, now)?;
            }
        }
        if previous.ingredient_id != input.ingredient_id && previous.source != MANUAL {
            effects::reject(
                conn,
                receipt_id,
                effects::REJECT_INGREDIENT,
                &previous.ingredient_id,
                Some(line as i64),
                now,
            )?;
        }
    }

    let (price, grams_read) = price_of(item);
    let package_grams = grams_read
        .or(input.package_grams)
        .or_else(|| last_package(conn, input.ingredient_id).ok().flatten());
    let currency = if item.currency.is_empty() {
        reading.currency.clone()
    } else {
        item.currency.clone()
    };
    let created_at: i64 = conn.query_row(
        "SELECT created_at FROM receipts WHERE id = ?1",
        params![receipt_id],
        |r| r.get(0),
    )?;
    // Noon on the receipt's day: one observation per ingredient, store and day.
    let recorded_at = text::day_start_ms(receipt_day(reading, created_at)) + 12 * 3_600_000;

    let before: Option<(String, f64, String, Option<f64>, Option<String>, Option<i64>)> = conn
        .query_row(
            "SELECT id, price, currency_code, package_grams, source_url, deleted_at FROM ingredient_prices
             WHERE ingredient_id = ?1 AND store_id = ?2 AND recorded_at = ?3",
            params![input.ingredient_id, store_id, recorded_at],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    conn.execute(
        "INSERT INTO ingredient_prices
            (id, ingredient_id, store_id, price, currency_code, package_grams, recorded_at, source_url, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, NULL)
         ON CONFLICT(ingredient_id, store_id, recorded_at) DO UPDATE SET
            price = excluded.price, currency_code = excluded.currency_code,
            package_grams = excluded.package_grams, source_url = excluded.source_url,
            updated_at = excluded.updated_at, deleted_at = NULL",
        params![
            uuid::Uuid::now_v7().to_string(),
            input.ingredient_id,
            store_id,
            price,
            currency,
            package_grams,
            recorded_at,
            input.source_url,
            now
        ],
    )?;
    let price_id: String = conn.query_row(
        "SELECT id FROM ingredient_prices WHERE ingredient_id = ?1 AND store_id = ?2 AND recorded_at = ?3",
        params![input.ingredient_id, store_id, recorded_at],
        |r| r.get(0),
    )?;
    let printed = printed_key(item);
    conn.execute(
        "INSERT INTO receipt_line_matches (receipt_id, line, printed, ingredient_id, ingredient_price_id, source, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(receipt_id, line) DO UPDATE SET printed = excluded.printed, ingredient_id = excluded.ingredient_id,
             ingredient_price_id = excluded.ingredient_price_id, source = excluded.source, created_at = excluded.created_at",
        params![receipt_id, line as i64, printed, input.ingredient_id, price_id, input.source, now],
    )?;
    effects::record(
        conn,
        NewEffect {
            receipt_id,
            kind: effects::PRICE_RECORDED,
            target_table: "ingredient_prices",
            target_id: &price_id,
            line: Some(line as i64),
            before: match &before {
                Some((_, price, currency, grams, url, deleted)) => json!({
                    "existed": deleted.is_none(),
                    "price": price, "currencyCode": currency, "packageGrams": grams, "sourceUrl": url,
                }),
                None => json!({ "existed": false }),
            },
            after: json!({
                "ingredientId": input.ingredient_id, "storeId": store_id, "price": price,
                "currencyCode": currency, "packageGrams": package_grams, "printed": item.name,
            }),
            source: input.source,
        },
        now,
    )?;

    if input.learn {
        // The line's own product, for a key the store does not file yet.
        let line_product = match catalog::product_of_line(conn, receipt_id, reading, line, now)? {
            Some(p) => p,
            None => match catalog::find(conn, &store_id, item)? {
                Some(p) => p,
                None => catalog::create(conn, &store_id, item, Some(receipt_id), now)?,
            },
        };
        for key in catalog::keys_of(item) {
            learn(
                conn,
                Learn {
                    receipt_id,
                    line,
                    store_id: &store_id,
                    key: &key,
                    line_product: &line_product,
                    printed_as: &item.name,
                    ingredient_id: input.ingredient_id,
                    package_grams: package_grams.filter(|_| grams_read.is_none()),
                    source: input.source,
                },
                now,
            )?;
        }
    }
    Ok(price_id)
}

struct Learn<'a> {
    receipt_id: &'a str,
    line: usize,
    store_id: &'a str,
    key: &'a str,
    /// The product to file `key` under when the store has none for it.
    line_product: &'a str,
    printed_as: &'a str,
    ingredient_id: &'a str,
    package_grams: Option<f64>,
    source: &'a str,
}

/// Links the store's product for `key` to the ingredient: the next line printed
/// so is priced by itself. An effect of the receipt, undone by
/// [`undo_effect`].
fn learn(conn: &Connection, l: Learn<'_>, now: i64) -> rusqlite::Result<()> {
    let product = match catalog::by_key(conn, l.store_id, l.key)? {
        Some(p) => p,
        None => {
            catalog::add_key(
                conn,
                l.store_id,
                l.key,
                l.line_product,
                Some(l.receipt_id),
                now,
            )?;
            l.line_product.to_string()
        }
    };
    let (before_ingredient, before_grams, before_source): (
        Option<String>,
        Option<f64>,
        Option<String>,
    ) = conn.query_row(
        "SELECT ingredient_id, CASE WHEN package_unit = 'g' THEN package_amount END, link_source FROM products WHERE id = ?1",
        params![product],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if before_ingredient.as_deref() == Some(l.ingredient_id)
        && (l.package_grams.is_none() || before_grams == l.package_grams)
    {
        return Ok(());
    }
    // Grams given set the package; none leave it as it is (one its receipts
    // gave, or in ml).
    conn.execute(
        "UPDATE products SET ingredient_id = ?1, link_source = ?3, updated_at = ?4,
                package_amount = coalesce(?2, package_amount),
                package_unit = CASE WHEN ?2 IS NULL THEN package_unit ELSE 'g' END,
                package_count = CASE WHEN ?2 IS NULL THEN package_count ELSE 1 END
          WHERE id = ?5",
        params![l.ingredient_id, l.package_grams, l.source, now, product],
    )?;
    effects::record(
        conn,
        NewEffect {
            receipt_id: l.receipt_id,
            kind: effects::PRODUCT_ALIAS_LEARNED,
            target_table: "product_keys",
            target_id: &format!("{}|{}", l.store_id, l.key),
            line: Some(l.line as i64),
            before: match before_ingredient {
                Some(i) => {
                    json!({ "ingredientId": i, "packageGrams": before_grams, "linkSource": before_source })
                }
                None => json!({ "packageGrams": before_grams }),
            },
            after: json!({
                "ingredientId": l.ingredient_id, "packageGrams": l.package_grams, "printed": l.printed_as,
                "storeId": l.store_id, "key": l.key, "productId": product,
            }),
            source: l.source,
        },
        now,
    )?;
    Ok(())
}

/// The product an alias effect linked: the one it names, else the one its key
/// files now.
fn linked_product(conn: &Connection, effect: &Effect) -> rusqlite::Result<Option<String>> {
    if let Some(p) = effect.after.get("productId").and_then(Value::as_str) {
        return Ok(Some(p.to_string()));
    }
    match (
        effect.after.get("storeId").and_then(Value::as_str),
        effect.after.get("key").and_then(Value::as_str),
    ) {
        (Some(store), Some(key)) => catalog::by_key(conn, store, key),
        _ => Ok(None),
    }
}

/// Takes the ingredient off a product, if it is still that one.
fn unlink(conn: &Connection, product: &str, ingredient: &str, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE products SET ingredient_id = NULL, link_source = NULL, updated_at = ?1 WHERE id = ?2 AND ingredient_id = ?3",
        params![now, product, ingredient],
    )?;
    Ok(())
}

/// The package size last recorded for an ingredient, at any store.
fn last_package(conn: &Connection, ingredient_id: &str) -> rusqlite::Result<Option<f64>> {
    Ok(conn
        .query_row(
            "SELECT package_grams FROM ingredient_prices
             WHERE ingredient_id = ?1 AND package_grams IS NOT NULL AND deleted_at IS NULL
             ORDER BY recorded_at DESC LIMIT 1",
            params![ingredient_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten())
}

/// The rule's pass: every product line the store already knows by its printed
/// name or code is priced, unless the line is matched or that ingredient was
/// rejected for it. Returns how many lines it priced.
pub fn resolve(
    conn: &Connection,
    receipt_id: &str,
    reading: &ParsedReceipt,
    now: i64,
) -> anyhow::Result<usize> {
    catalog::sight(conn, receipt_id, reading, now)?;
    let Some(store_id) = store_of(conn, receipt_id)? else {
        return Ok(0);
    };
    let mut priced = 0;
    for (i, item) in reading.items.iter().enumerate() {
        if item.kind() != "product" || current_match(conn, receipt_id, i, item)?.is_some() {
            continue;
        }
        let Some(a) = alias(conn, &store_id, item)? else {
            continue;
        };
        if effects::is_rejected(
            conn,
            receipt_id,
            effects::REJECT_INGREDIENT,
            &a.ingredient_id,
            Some(i as i64),
        )? {
            continue;
        }
        match_line(
            conn,
            receipt_id,
            reading,
            i,
            MatchInput {
                ingredient_id: &a.ingredient_id,
                package_grams: a.package_grams,
                source_url: None,
                learn: false,
                source: AUTO,
            },
            now,
        )?;
        priced += 1;
    }
    Ok(priced)
}

/// Undoes a recorded price: restores what the day's row held before, or
/// deletes it, and drops the line's match. With `forget`, the name the line
/// was learned under goes too, and the ingredient is rejected for the line.
fn undo_price(conn: &Connection, effect: &Effect, forget: bool, now: i64) -> Result<(), UndoError> {
    let target = effect.target_id.as_str();
    let row: Option<(f64, Option<f64>)> = conn
        .query_row(
            "SELECT price, package_grams FROM ingredient_prices WHERE id = ?1 AND deleted_at IS NULL",
            params![target],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let after_price = effect.after.get("price").and_then(Value::as_f64);
    if let Some((price, _)) = row {
        if after_price.is_some_and(|p| (p - price).abs() > 1e-9) {
            return Err(UndoError::Changed("the price was edited".into()));
        }
    }
    let before = &effect.before;
    if before.get("existed").and_then(Value::as_bool) == Some(true) {
        conn.execute(
            "UPDATE ingredient_prices SET price = ?1, currency_code = ?2, package_grams = ?3, source_url = ?4, updated_at = ?5
             WHERE id = ?6",
            params![
                before.get("price").and_then(Value::as_f64),
                before.get("currencyCode").and_then(Value::as_str),
                before.get("packageGrams").and_then(Value::as_f64),
                before.get("sourceUrl").and_then(Value::as_str),
                now,
                target
            ],
        )?;
    } else {
        // `updated_at` moves: the phone pulls prices and must see the delete.
        conn.execute(
            "UPDATE ingredient_prices SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, target],
        )?;
    }
    let line = effect.line.unwrap_or(-1);
    conn.execute(
        "DELETE FROM receipt_line_matches WHERE receipt_id = ?1 AND line = ?2 AND ingredient_price_id = ?3",
        params![effect.receipt_id, line, target],
    )?;
    crate::matching::effects::mark_undone(conn, &effect.id, now)?;
    if forget {
        if let Some(ingredient) = effect.after.get("ingredientId").and_then(Value::as_str) {
            effects::reject(
                conn,
                &effect.receipt_id,
                effects::REJECT_INGREDIENT,
                ingredient,
                Some(line),
                now,
            )?;
            // The name the line was priced from: learned here, or applied here.
            if let (Some(store), Some(printed)) = (
                effect.after.get("storeId").and_then(Value::as_str),
                effect.after.get("printed").and_then(Value::as_str),
            ) {
                let mut products: Vec<String> = catalog::by_key(conn, store, &normalize(printed))?
                    .into_iter()
                    .collect();
                for learned in effects::for_receipt(conn, &effect.receipt_id)? {
                    if learned.undone_at.is_none()
                        && learned.line == Some(line)
                        && learned.kind == effects::PRODUCT_ALIAS_LEARNED
                    {
                        products.extend(linked_product(conn, &learned)?);
                    }
                }
                for product in products {
                    unlink(conn, &product, ingredient, now)?;
                }
                conn.execute(
                    "UPDATE receipt_effects SET undone_at = ?1
                     WHERE receipt_id = ?2 AND kind = ?3 AND line = ?4 AND undone_at IS NULL",
                    params![now, effect.receipt_id, effects::PRODUCT_ALIAS_LEARNED, line],
                )?;
                effects::undo_events(conn, &effect.receipt_id, now)?;
            }
        }
    }
    Ok(())
}

/// Undoes a recorded price and nothing else: the learned name stays.
pub fn undo_price_only(conn: &Connection, effect: &Effect, now: i64) -> Result<(), UndoError> {
    undo_price(conn, effect, false, now)
}

/// Undo for the two product effects, called from [`effects::undo`].
pub fn undo_effect(conn: &Connection, effect: &Effect, now: i64) -> Result<(), UndoError> {
    match effect.kind.as_str() {
        effects::PRICE_RECORDED => undo_price(conn, effect, true, now),
        effects::PRODUCT_ALIAS_LEARNED => {
            let ingredient = effect.after.get("ingredientId").and_then(Value::as_str);
            if let (Some(product), Some(ingredient)) = (linked_product(conn, effect)?, ingredient) {
                match effect.before.get("ingredientId").and_then(Value::as_str) {
                    // A product that was another ingredient before goes back to it.
                    Some(previous) => {
                        // The package goes back too when the link set one (in grams).
                        let set_grams = effect
                            .after
                            .get("packageGrams")
                            .is_some_and(|g| !g.is_null());
                        conn.execute(
                            "UPDATE products SET ingredient_id = ?1, link_source = ?3, updated_at = ?4,
                                    package_amount = CASE WHEN ?7 THEN ?2 ELSE package_amount END,
                                    package_unit = CASE WHEN ?7 THEN (CASE WHEN ?2 IS NULL THEN NULL ELSE 'g' END) ELSE package_unit END,
                                    package_count = CASE WHEN ?7 THEN (CASE WHEN ?2 IS NULL THEN NULL ELSE 1 END) ELSE package_count END
                             WHERE id = ?5 AND ingredient_id = ?6",
                            params![
                                previous,
                                effect.before.get("packageGrams").and_then(Value::as_f64),
                                effect.before.get("linkSource").and_then(Value::as_str).unwrap_or(MANUAL),
                                now,
                                product,
                                ingredient,
                                set_grams
                            ],
                        )?;
                    }
                    None => unlink(conn, &product, ingredient, now)?,
                }
            }
            crate::matching::effects::mark_undone(conn, &effect.id, now)?;
            Ok(())
        }
        _ => Err(UndoError::Db(format!(
            "not a product effect: {}",
            effect.kind
        ))),
    }
}

/// A manual match from the receipt's page: records the price and learns the name.
pub fn match_manually(
    conn: &Connection,
    receipt_id: &str,
    line: usize,
    ingredient_id: &str,
    package_grams: Option<f64>,
    source_url: Option<&str>,
    source: &str,
    now: i64,
) -> anyhow::Result<String> {
    let Some(reading) = super::reading(conn, receipt_id)? else {
        anyhow::bail!("the receipt has not been read");
    };
    match_line(
        conn,
        receipt_id,
        &reading,
        line,
        MatchInput {
            ingredient_id,
            package_grams,
            source_url,
            learn: true,
            source,
        },
        now,
    )
}

/// Ends a line's match from the receipt's page, forgetting the name with it.
pub fn unmatch(
    conn: &Connection,
    receipt_id: &str,
    line: usize,
    now: i64,
) -> Result<(), UndoError> {
    let live: Vec<Effect> = effects::for_receipt(conn, receipt_id)?
        .into_iter()
        .filter(|e| {
            e.undone_at.is_none()
                && e.line == Some(line as i64)
                && e.kind == effects::PRICE_RECORDED
        })
        .collect();
    if live.is_empty() {
        return Err(UndoError::NotFound(format!("a match on line {line}")));
    }
    for e in live {
        undo_price(conn, &e, true, now)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    type Conn = r2d2::PooledConnection<r2d2_sqlite::SqliteConnectionManager>;

    fn conn() -> Conn {
        let conn = crate::db::init_memory().unwrap().get().unwrap();
        conn.execute(
            "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('lidl', 'lidl', 1, 1)",
            [],
        )
        .unwrap();
        for (id, name, brand) in [
            ("banana", "Banana", None),
            ("mozz", "Mozzarella Grated Xxl", Some("Milbona")),
        ] {
            conn.execute(
                "INSERT INTO ingredients (id, name, brand, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 1, 1, 1, 1, 1, 1)",
                params![id, name, brand],
            )
            .unwrap();
        }
        conn
    }

    fn reading() -> ParsedReceipt {
        ParsedReceipt {
            merchant: "LIDL HRVATSKA d.o.o. k.d.".into(),
            brand: Some("Lidl".into()),
            date: "2026-09-01T10:00:00".into(),
            total: 4.0,
            currency: "EUR".into(),
            items: vec![
                ParsedItem {
                    name: "BANANE".into(),
                    quantity: Some(1.234),
                    unit: Some("kg".into()),
                    unit_price: Some(1.29),
                    price: 1.59,
                    currency: "EUR".into(),
                    ..Default::default()
                },
                ParsedItem {
                    name: "MILBONA MOZZARELLA RIBANA".into(),
                    quantity: Some(2.0),
                    unit: Some("pcs".into()),
                    unit_price: Some(1.99),
                    price: 3.98,
                    currency: "EUR".into(),
                    ..Default::default()
                },
                ParsedItem {
                    name: "POVRATNA NAKNADA".into(),
                    price: 0.14,
                    kind: Some("deposit".into()),
                    currency: "EUR".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    fn receipt(conn: &Connection, id: &str) {
        conn.execute(
            "INSERT INTO receipts (id, local_path, parsed, parsed_json, store_id, store_source, created_at, updated_at)
             VALUES (?1, '', 1, ?2, 'lidl', 'manual', 1, 1)",
            params![id, serde_json::to_string(&reading()).unwrap()],
        )
        .unwrap();
    }

    fn price(conn: &Connection, id: &str) -> (f64, Option<f64>, Option<i64>) {
        conn.query_row(
            "SELECT price, package_grams, deleted_at FROM ingredient_prices WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
    }

    #[test]
    fn a_weighed_line_is_priced_by_its_weight_and_a_counted_one_per_piece() {
        assert_eq!(price_of(&reading().items[0]), (1.59, Some(1234.0)));
        assert_eq!(price_of(&reading().items[1]), (1.99, None));
    }

    #[test]
    fn a_line_matched_once_prices_itself_on_the_next_receipt() {
        let conn = conn();
        receipt(&conn, "r1");
        let id = match_manually(&conn, "r1", 0, "banana", None, None, MANUAL, 5).unwrap();
        assert_eq!(price(&conn, &id), (1.59, Some(1234.0), None));

        receipt(&conn, "r2");
        // Another day, so another observation.
        let mut later = reading();
        later.date = "2026-09-08T10:00:00".into();
        conn.execute(
            "UPDATE receipts SET parsed_json = ?1 WHERE id = 'r2'",
            params![serde_json::to_string(&later).unwrap()],
        )
        .unwrap();
        assert_eq!(resolve(&conn, "r2", &later, 6).unwrap(), 1);
        let lines = lines(&conn, "r2", &later).unwrap();
        assert_eq!(
            lines[0]
                .matched
                .as_ref()
                .map(|m| (m.ingredient_id.as_str(), m.source.as_str())),
            Some(("banana", AUTO))
        );
        // The deposit is never a product.
        assert!(lines[2].candidates.is_empty() && lines[2].matched.is_none());
    }

    #[test]
    fn a_name_that_looks_alike_is_only_suggested() {
        let conn = conn();
        receipt(&conn, "r1");
        assert_eq!(resolve(&conn, "r1", &reading(), 5).unwrap(), 0);
        let lines = lines(&conn, "r1", &reading()).unwrap();
        assert_eq!(lines[1].candidates[0].id, "mozz");
        assert!(!lines[1].candidates[0].learned);
        assert_eq!(
            lines[1].likely.as_deref(),
            Some("mozz"),
            "2 of 3 printed words"
        );
        assert_eq!(lines[0].likely, None, "no candidate");
    }

    /// The receipt page offers the best candidate from half the printed
    /// words up; one shared word of three is only a candidate.
    #[test]
    fn a_line_offers_the_likely_ingredient_from_half_its_words() {
        let conn = conn();
        receipt(&conn, "r1");
        let mut r = reading();
        r.items[0].name = "SVJEZA MOZZARELLA KUGLICE".into();
        r.items[1].name = "MOZZARELLA XXL".into();
        let lines = lines(&conn, "r1", &r).unwrap();
        assert_eq!(lines[0].candidates[0].id, "mozz");
        assert_eq!(lines[0].likely, None);
        assert_eq!(lines[1].likely.as_deref(), Some("mozz"));
    }

    #[test]
    fn undoing_a_price_forgets_the_name_and_keeps_it_forgotten() {
        let conn = conn();
        receipt(&conn, "r1");
        match_manually(&conn, "r1", 1, "mozz", Some(150.0), None, MANUAL, 5).unwrap();
        receipt(&conn, "r2");
        let mut later = reading();
        later.date = "2026-09-08T10:00:00".into();
        assert_eq!(resolve(&conn, "r2", &later, 6).unwrap(), 1);
        let auto = effects::for_receipt(&conn, "r2")
            .unwrap()
            .into_iter()
            .find(|e| e.kind == effects::PRICE_RECORDED)
            .unwrap();
        // The package size learned with the name came along.
        assert_eq!(auto.after["packageGrams"], 150.0);
        effects::undo(&conn, &auto.id, 7).unwrap();
        assert_eq!(price(&conn, &auto.target_id).2, Some(7));
        let left: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM products WHERE ingredient_id IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0, "the name is forgotten");
        assert_eq!(resolve(&conn, "r2", &later, 8).unwrap(), 0);
        let lines = lines(&conn, "r2", &later).unwrap();
        assert!(
            lines[1].candidates.iter().all(|c| c.id != "mozz"),
            "and the ingredient is not offered for that line again"
        );
    }

    #[test]
    fn matching_the_same_day_twice_keeps_one_price_and_undo_restores_the_first() {
        let conn = conn();
        receipt(&conn, "r1");
        let first = match_manually(&conn, "r1", 1, "mozz", Some(150.0), None, MANUAL, 5).unwrap();
        receipt(&conn, "r2");
        let mut dearer = reading();
        dearer.items[1].unit_price = Some(2.49);
        conn.execute(
            "UPDATE receipts SET parsed_json = ?1 WHERE id = 'r2'",
            params![serde_json::to_string(&dearer).unwrap()],
        )
        .unwrap();
        let second = match_manually(&conn, "r2", 1, "mozz", None, None, MANUAL, 6).unwrap();
        assert_eq!(
            first, second,
            "one observation per ingredient, store and day"
        );
        assert_eq!(price(&conn, &first).0, 2.49);
        let e = effects::for_receipt(&conn, "r2")
            .unwrap()
            .into_iter()
            .find(|e| e.kind == effects::PRICE_RECORDED)
            .unwrap();
        effects::undo(&conn, &e.id, 7).unwrap();
        assert_eq!(price(&conn, &first), (1.99, Some(150.0), None));
    }
}
