//! The matching that costs nothing, over everything still open: the steps
//! `match_other_stores`, `match_likeness` and `payments_missed`
//! (`workflows::matching`). A sure rule applies; anything else is a
//! suggestion (`crate::suggestions`). See `context/receipts/suggestions.md`.

use std::collections::BTreeSet;

use rusqlite::{Connection, params};
use serde::Serialize;

use super::catalog::{self, Fields};
use super::products::{IngredientCandidate, ingredient_score, likely, live_ingredients};
use super::text::{normalize, tokens};
use super::{AUTO, transactions};
use crate::suggestions::{self, New, PRODUCT_INGREDIENT, RECEIPT_TRANSACTION};

/// A product that still needs an ingredient: live, not ignored, food, drink
/// or not yet known.
const OPEN_FOOD: &str = "p.deleted_at IS NULL AND p.ignored_at IS NULL AND p.ingredient_id IS NULL
    AND (p.category IS NULL OR p.category IN ('food', 'drink'))";

struct Open {
    id: String,
    store_id: String,
    name: String,
    brand: Option<String>,
    barcode: Option<String>,
    category: Option<String>,
}

fn open_food(conn: &Connection) -> rusqlite::Result<Vec<Open>> {
    conn.prepare(&format!(
        "SELECT p.id, p.store_id, p.name, p.brand, p.barcode, p.category FROM products p
          WHERE {OPEN_FOOD} ORDER BY p.created_at"
    ))?
    .query_map([], |r| {
        Ok(Open {
            id: r.get(0)?,
            store_id: r.get(1)?,
            name: r.get(2)?,
            brand: r.get(3)?,
            barcode: r.get(4)?,
            category: r.get(5)?,
        })
    })?
    .collect()
}

/// What [other_stores] did.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherStores {
    /// Linked: the same barcode on a linked product at another store.
    pub linked: usize,
    /// Suggested: the same brand and name on one.
    pub suggested: usize,
    /// Left alone: the other stores' products are different ingredients.
    pub conflicting: usize,
    /// Lines the links priced.
    pub priced: usize,
}

/// A linked product of another store: (product, its ingredient, its
/// category, its store's name, its name).
type Linked = (String, String, Option<String>, String, String);

fn linked_elsewhere(
    conn: &Connection,
    p: &Open,
    by: &str,
    value: &str,
) -> rusqlite::Result<Vec<Linked>> {
    conn.prepare(&format!(
        "SELECT q.id, q.ingredient_id, q.category, s.name, q.name FROM products q
           JOIN stores s ON s.id = q.store_id
           JOIN ingredients i ON i.id = q.ingredient_id AND i.deleted_at IS NULL
          WHERE q.deleted_at IS NULL AND q.store_id <> ?1 AND {by} = ?2
          ORDER BY q.id"
    ))?
    .query_map(params![p.store_id, value], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
    })?
    .collect()
}

fn ingredients_of(found: &[Linked]) -> BTreeSet<&str> {
    found.iter().map(|(_, i, ..)| i.as_str()).collect()
}

/// `match_other_stores`: a product another store sells linked. The same
/// barcode is sure: linked (`auto`), taking that product's category first
/// when it has none. The same brand and normalised name is suggested. When
/// the other stores' products are different ingredients, nothing.
pub fn other_stores(
    conn: &Connection,
    run_id: Option<&str>,
    now: i64,
) -> anyhow::Result<OtherStores> {
    let mut out = OtherStores::default();
    for p in open_food(conn)? {
        if let Some(code) = p.barcode.as_deref().filter(|c| !c.is_empty()) {
            let found = linked_elsewhere(conn, &p, "q.barcode", code)?;
            match ingredients_of(&found).len() {
                0 => {}
                1 => {
                    let (q, ingredient, category, ..) = &found[0];
                    if p.category.is_none() {
                        if let Some(c) = category.as_deref().filter(|c| *c != "food") {
                            catalog::set_fields(
                                conn,
                                &p.id,
                                &Fields {
                                    category: Some(Some(c.to_string())),
                                    ..Default::default()
                                },
                                AUTO,
                                Some(&format!("product {q}")),
                                now,
                            )
                            .map_err(|e| anyhow::anyhow!("{e}"))?;
                        }
                    }
                    out.priced += catalog::link(conn, &p.id, ingredient, AUTO, now)
                        .map_err(|e| anyhow::anyhow!("{e}"))?;
                    out.linked += 1;
                    continue;
                }
                _ => {
                    out.conflicting += 1;
                    continue;
                }
            }
        }
        let Some(brand) = p.brand.as_deref().map(str::trim).filter(|b| !b.is_empty()) else {
            continue;
        };
        let key = normalize(&p.name);
        let found: Vec<Linked> =
            linked_elsewhere(conn, &p, "lower(trim(q.brand))", &brand.to_lowercase())?
                .into_iter()
                .filter(|(.., name)| normalize(name) == key)
                .collect();
        match ingredients_of(&found).len() {
            0 => {}
            1 => {
                let (_, ingredient, _, store, name) = &found[0];
                let reason = format!("the same brand and name at {store} ({name})");
                if suggestions::suggest(
                    conn,
                    &New {
                        kind: PRODUCT_INGREDIENT,
                        target_id: &p.id,
                        value: ingredient,
                        confidence: Some(0.9),
                        reason: Some(&reason),
                        origin: "rule",
                        run_id,
                        ..Default::default()
                    },
                    now,
                )?
                .is_some()
                {
                    out.suggested += 1;
                }
            }
            _ => out.conflicting += 1,
        }
    }
    Ok(out)
}

/// What [likeness] did.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Likeness {
    pub suggested: usize,
    /// Products with a best one at the threshold, tied with another.
    pub tied: usize,
    /// Products whose best one shares a single word with them.
    pub one_word: usize,
}

/// `match_likeness`: each product that still needs an ingredient, scored
/// against every ingredient as the receipt page scores a line
/// (`products::ingredient_score`, `products::likely`); the best one at
/// `LIKELY_INGREDIENT` or above is suggested, unless another scores the
/// same or it shares a single word with a longer printing (the receipt page
/// still offers that one).
pub fn likeness(conn: &Connection, run_id: Option<&str>, now: i64) -> anyhow::Result<Likeness> {
    let ingredients = live_ingredients(conn)?;
    let mut out = Likeness::default();
    for p in open_food(conn)? {
        let printed = tokens(&p.name);
        let mut candidates: Vec<IngredientCandidate> = ingredients
            .iter()
            .map(|i| IngredientCandidate {
                id: i.id.clone(),
                name: i.name.clone(),
                brand: i.brand.clone(),
                score: ingredient_score(
                    &printed,
                    p.barcode.as_deref(),
                    &i.name,
                    i.brand.as_deref(),
                    i.barcode.as_deref(),
                ),
                learned: false,
            })
            .filter(|c| c.score > 0.0)
            .collect();
        candidates.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let Some(best) = likely(&candidates) else {
            continue;
        };
        if candidates.iter().filter(|c| c.score == best.score).count() > 1 {
            out.tied += 1;
            continue;
        }
        let shared = printed
            .iter()
            .filter(|t| {
                let mut words = tokens(&best.name);
                words.extend(best.brand.as_deref().map(tokens).unwrap_or_default());
                words.contains(t)
            })
            .count();
        // One shared word is not enough ("Pileći filet", "Radler XXL"), unless
        // the printing is one word, or the barcode is the same.
        if best.score < 2.0 && shared < printed.len().min(2) {
            out.one_word += 1;
            continue;
        }
        let reason = if best.score >= 2.0 {
            format!("the same barcode as {}", best.name)
        } else {
            format!(
                "{shared} of {} printed words in {}",
                printed.len(),
                best.name
            )
        };
        if suggestions::suggest(
            conn,
            &New {
                kind: PRODUCT_INGREDIENT,
                target_id: &p.id,
                value: &best.id,
                confidence: Some(best.score.min(1.0)),
                reason: Some(&reason),
                origin: "likeness",
                run_id,
                ..Default::default()
            },
            now,
        )?
        .is_some()
        {
            out.suggested += 1;
        }
    }
    Ok(out)
}

/// One receipt [payments] left without a suggestion, and why.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unpaid {
    pub receipt_id: String,
    pub reason: String,
}

/// What [payments] did.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Payments {
    /// Receipts without a transaction looked at (cash ones are not).
    pub receipts: usize,
    pub suggested: usize,
    /// Why the others have none.
    pub unpaid: Vec<Unpaid>,
}

/// `payments_missed`: each read receipt without a transaction, not paid in
/// cash: the transaction clearly nearest is suggested with the hard tests
/// it failed (`transactions::missed`); otherwise why there is none.
pub fn payments(conn: &Connection, run_id: Option<&str>, now: i64) -> anyhow::Result<Payments> {
    let ids: Vec<String> = conn
        .prepare(
            "SELECT id FROM receipts WHERE deleted_at IS NULL AND parsed = 1 AND transaction_id IS NULL
              ORDER BY created_at",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Payments::default();
    for id in ids {
        let Some(reading) = super::reading(conn, &id)? else {
            continue;
        };
        let Some(missed) = transactions::missed(conn, &id, &reading)? else {
            continue;
        };
        out.receipts += 1;
        match missed.transaction_id {
            Some(t) => {
                if suggestions::suggest(
                    conn,
                    &New {
                        kind: RECEIPT_TRANSACTION,
                        target_id: &id,
                        value: &t,
                        reason: Some(&missed.reason),
                        origin: "rule",
                        run_id,
                        ..Default::default()
                    },
                    now,
                )?
                .is_some()
                {
                    out.suggested += 1;
                }
            }
            None => out.unpaid.push(Unpaid {
                receipt_id: id,
                reason: missed.reason,
            }),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
