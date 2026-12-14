//! Products: what a shop sells, as its receipts print it.
//!
//! Every product line of a read receipt whose store is known is a *sighting* of
//! a product of that store. A product is found by its *keys* (`product_keys`):
//! the normalised printed name, and `code:<code>` when the line prints an
//! article code. A line no key knows makes a new product, food or not. Deposits,
//! bags and fees make none.
//!
//! A product may be linked to an ingredient (`products.ingredient_id`); a line
//! whose product has one is priced by the rules (see [`super::products`]). Each
//! value a product holds is also a *fact* (`product_facts`) saying where it came
//! from: the receipt, the user, Open Food Facts or an AI.
//!
//! Sightings are derived from the reading and re-derived by [`sight`] whenever
//! the reading or the store changes, so they are not receipt effects. A product
//! left with no sighting, no ingredient and nothing the user gave it is removed.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::products::{code_key, printed_key};
use super::text;
use super::transactions::receipt_day;
use crate::receipt_ocr::{ParsedItem, ParsedReceipt};

/// What a product can be, beyond food. Extended here, nowhere else.
pub const CATEGORIES: [&str; 5] = ["food", "drink", "household", "hygiene", "other"];

/// Where a fact came from.
pub const FROM_RECEIPT: &str = "receipt";
pub const FROM_USER: &str = "manual";
pub const FROM_OPENFOODFACTS: &str = "openfoodfacts";
pub const FROM_AI: &str = "ai";

/// The product a receipt line is a sighting of, as the receipt page shows it.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LineProduct {
    pub id: String,
    pub name: String,
    pub category: Option<String>,
    pub ingredient_id: Option<String>,
    pub ignored: bool,
}

/// A barcode is 8, 12, 13 or 14 digits; anything else a shop prints is its own
/// article number.
pub fn barcode_of(item: &ParsedItem) -> Option<String> {
    let code: String = item
        .code
        .as_deref()?
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    (code.chars().all(|c| c.is_ascii_digit()) && matches!(code.len(), 8 | 12 | 13 | 14))
        .then_some(code)
}

/// Every key the line is filed under. The code first: it outlives a change in
/// how the name is printed.
pub fn keys_of(item: &ParsedItem) -> Vec<String> {
    code_key(item)
        .into_iter()
        .chain(std::iter::once(printed_key(item)))
        .filter(|k| !k.is_empty())
        .collect()
}

/// The product a store knows under one of the line's keys.
pub fn find(
    conn: &Connection,
    store_id: &str,
    item: &ParsedItem,
) -> rusqlite::Result<Option<String>> {
    for key in keys_of(item) {
        let found = conn
            .query_row(
                "SELECT k.product_id FROM product_keys k JOIN products p ON p.id = k.product_id AND p.deleted_at IS NULL
                 WHERE k.store_id = ?1 AND k.key = ?2",
                params![store_id, key],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

/// The product a store knows under exactly this key.
pub fn by_key(conn: &Connection, store_id: &str, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT product_id FROM product_keys WHERE store_id = ?1 AND key = ?2",
        params![store_id, key],
        |r| r.get(0),
    )
    .optional()
}

/// Files `key` under the product, unless the store already files it elsewhere.
pub fn add_key(
    conn: &Connection,
    store_id: &str,
    key: &str,
    product_id: &str,
    receipt_id: Option<&str>,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO product_keys (store_id, key, product_id, receipt_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![store_id, key, product_id, receipt_id, now],
    )?;
    Ok(())
}

/// Records where a value came from. `reference` is the receipt, URL or model.
pub fn add_fact(
    conn: &Connection,
    product_id: &str,
    field: &str,
    value: Option<&str>,
    source: &str,
    reference: Option<&str>,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO product_facts (id, product_id, field, value, source, reference, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![uuid::Uuid::now_v7().to_string(), product_id, field, value, source, reference, now],
    )?;
    Ok(())
}

/// A new product of the store, named and coded as the line prints it.
pub fn create(
    conn: &Connection,
    store_id: &str,
    item: &ParsedItem,
    receipt_id: Option<&str>,
    now: i64,
) -> rusqlite::Result<String> {
    let id = uuid::Uuid::now_v7().to_string();
    let barcode = barcode_of(item);
    conn.execute(
        "INSERT INTO products (id, store_id, name, barcode, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![id, store_id, item.name, barcode, now],
    )?;
    add_fact(
        conn,
        &id,
        "name",
        Some(&item.name),
        FROM_RECEIPT,
        receipt_id,
        now,
    )?;
    if let Some(code) = &barcode {
        add_fact(
            conn,
            &id,
            "barcode",
            Some(code),
            FROM_RECEIPT,
            receipt_id,
            now,
        )?;
    }
    for key in keys_of(item) {
        add_key(conn, store_id, &key, &id, receipt_id, now)?;
    }
    Ok(id)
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

/// The product of one line, making the receipt's sightings first.
pub fn product_of_line(
    conn: &Connection,
    receipt_id: &str,
    reading: &ParsedReceipt,
    line: usize,
    now: i64,
) -> rusqlite::Result<Option<String>> {
    sight(conn, receipt_id, reading, now)?;
    conn.query_row(
        "SELECT product_id FROM product_sightings WHERE receipt_id = ?1 AND line = ?2",
        params![receipt_id, line as i64],
        |r| r.get(0),
    )
    .optional()
}

/// Makes the receipt's sightings match its reading and store: one per product
/// line, each on the store's product for that line, made when none fits.
/// Idempotent; runs in the caller's transaction.
pub fn sight(
    conn: &Connection,
    receipt_id: &str,
    reading: &ParsedReceipt,
    now: i64,
) -> rusqlite::Result<()> {
    let Some(store_id) = store_of(conn, receipt_id)? else {
        return forget_receipt(conn, receipt_id);
    };
    let created_at: i64 = conn.query_row(
        "SELECT created_at FROM receipts WHERE id = ?1",
        params![receipt_id],
        |r| r.get(0),
    )?;
    let seen_at = text::day_start_ms(receipt_day(reading, created_at)) + 12 * 3_600_000;
    for (i, item) in reading.items.iter().enumerate() {
        if item.kind() != "product" {
            conn.execute(
                "DELETE FROM product_sightings WHERE receipt_id = ?1 AND line = ?2",
                params![receipt_id, i as i64],
            )?;
            continue;
        }
        // The same printing at the same store stays on its product, even one the
        // user moved it to.
        let kept: Option<String> = conn
            .query_row(
                "SELECT s.product_id FROM product_sightings s JOIN products p ON p.id = s.product_id
                 WHERE s.receipt_id = ?1 AND s.line = ?2 AND s.printed = ?3 AND p.store_id = ?4 AND p.deleted_at IS NULL",
                params![receipt_id, i as i64, item.name, store_id],
                |r| r.get(0),
            )
            .optional()?;
        let product = match kept {
            Some(p) => p,
            None => match find(conn, &store_id, item)? {
                Some(p) => p,
                None => create(conn, &store_id, item, Some(receipt_id), now)?,
            },
        };
        // A product found by its code learns how this line prints its name, and
        // the other way round.
        for key in keys_of(item) {
            add_key(conn, &store_id, &key, &product, Some(receipt_id), now)?;
        }
        let currency = if item.currency.is_empty() {
            &reading.currency
        } else {
            &item.currency
        };
        conn.execute(
            "INSERT INTO product_sightings (receipt_id, line, product_id, printed, quantity, unit, unit_price, price, currency, seen_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(receipt_id, line) DO UPDATE SET product_id = excluded.product_id, printed = excluded.printed,
                quantity = excluded.quantity, unit = excluded.unit, unit_price = excluded.unit_price, price = excluded.price,
                currency = excluded.currency, seen_at = excluded.seen_at",
            params![receipt_id, i as i64, product, item.name, item.quantity, item.unit, item.unit_price, item.price, currency, seen_at, now],
        )?;
    }
    conn.execute(
        "DELETE FROM product_sightings WHERE receipt_id = ?1 AND line >= ?2",
        params![receipt_id, reading.items.len() as i64],
    )?;
    prune(conn)
}

/// Drops the receipt's sightings, for a receipt deleted or without a store.
pub fn forget_receipt(conn: &Connection, receipt_id: &str) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM product_sightings WHERE receipt_id = ?1",
        params![receipt_id],
    )?;
    prune(conn)
}

/// Removes the products nothing holds on to: no sighting, no ingredient, not
/// ignored, and nothing the user, Open Food Facts or an AI said about them.
pub fn prune(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM products WHERE ingredient_id IS NULL AND ignored_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM product_sightings s WHERE s.product_id = products.id)
           AND NOT EXISTS (SELECT 1 FROM product_facts f WHERE f.product_id = products.id AND f.source <> 'receipt')",
        [],
    )?;
    Ok(())
}

/// The product of each line of the receipt that has one.
pub fn of_lines(
    conn: &Connection,
    receipt_id: &str,
) -> rusqlite::Result<Vec<(usize, LineProduct)>> {
    let mut stmt = conn.prepare(
        "SELECT s.line, p.id, p.name, p.category, p.ingredient_id, p.ignored_at IS NOT NULL
         FROM product_sightings s JOIN products p ON p.id = s.product_id
         WHERE s.receipt_id = ?1 AND p.deleted_at IS NULL",
    )?;
    stmt.query_map(params![receipt_id], |r| {
        Ok((
            r.get::<_, i64>(0)? as usize,
            LineProduct {
                id: r.get(1)?,
                name: r.get(2)?,
                category: r.get(3)?,
                ingredient_id: r.get(4)?,
                ignored: r.get(5)?,
            },
        ))
    })?
    .collect()
}

// ---- What the Products page reads and does ----

/// A product that still needs the user: its category is not known. Food or
/// drink without an ingredient is settled; the ingredient is nice to know. An
/// ignored product never is.
pub const OPEN_SQL: &str = "p.ignored_at IS NULL AND p.category IS NULL";

/// One row of the Products list.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProductRow {
    pub id: String,
    pub store_id: String,
    pub store_name: String,
    pub name: String,
    pub brand: Option<String>,
    pub barcode: Option<String>,
    pub category: Option<String>,
    pub package_grams: Option<f64>,
    pub ingredient_id: Option<String>,
    pub ingredient_name: Option<String>,
    pub link_source: Option<String>,
    pub ignored: bool,
    pub open: bool,
    pub seen: i64,
    pub last_seen_at: Option<i64>,
    pub last_price: Option<f64>,
    pub currency: Option<String>,
}

const ROW_SQL: &str = "SELECT p.id, p.store_id, s.name, p.name, p.brand, p.barcode, p.category, p.package_grams,
        p.ingredient_id, i.name, p.link_source, p.ignored_at IS NOT NULL, (OPEN),
        (SELECT count(*) FROM product_sightings x WHERE x.product_id = p.id),
        (SELECT max(seen_at) FROM product_sightings x WHERE x.product_id = p.id),
        (SELECT price FROM product_sightings x WHERE x.product_id = p.id ORDER BY seen_at DESC LIMIT 1),
        (SELECT currency FROM product_sightings x WHERE x.product_id = p.id ORDER BY seen_at DESC LIMIT 1)
     FROM products p JOIN stores s ON s.id = p.store_id AND s.deleted_at IS NULL
     LEFT JOIN ingredients i ON i.id = p.ingredient_id AND i.deleted_at IS NULL
     WHERE p.deleted_at IS NULL";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ProductRow> {
    Ok(ProductRow {
        id: r.get(0)?,
        store_id: r.get(1)?,
        store_name: r.get(2)?,
        name: r.get(3)?,
        brand: r.get(4)?,
        barcode: r.get(5)?,
        category: r.get(6)?,
        package_grams: r.get(7)?,
        ingredient_id: r.get(8)?,
        ingredient_name: r.get(9)?,
        link_source: r.get(10)?,
        ignored: r.get(11)?,
        open: r.get(12)?,
        seen: r.get(13)?,
        last_seen_at: r.get(14)?,
        last_price: r.get(15)?,
        currency: r.get(16)?,
    })
}

/// Every live product of a live store, most recently seen first.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<ProductRow>> {
    let sql = format!(
        "{} ORDER BY 15 DESC, p.name",
        ROW_SQL.replace("(OPEN)", &format!("({OPEN_SQL})"))
    );
    let mut stmt = conn.prepare(&sql)?;
    stmt.query_map([], row)?.collect()
}

pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<ProductRow>> {
    let sql = format!(
        "{} AND p.id = ?1",
        ROW_SQL.replace("(OPEN)", &format!("({OPEN_SQL})"))
    );
    conn.query_row(&sql, params![id], row).optional()
}

/// A value a product was given, and by whom.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Fact {
    pub field: String,
    pub value: Option<String>,
    pub source: String,
    pub reference: Option<String>,
    pub created_at: i64,
}

/// A receipt line the product was seen on.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Sighting {
    pub receipt_id: String,
    pub line: i64,
    pub printed: String,
    pub quantity: Option<f64>,
    pub unit: Option<String>,
    pub price: f64,
    pub currency: String,
    pub seen_at: i64,
    pub confirmed: bool,
    /// The ingredient the line is priced as, if it is.
    pub priced_as: Option<String>,
}

pub fn facts(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Fact>> {
    let mut stmt = conn.prepare(
        "SELECT field, value, source, reference, created_at FROM product_facts WHERE product_id = ?1 ORDER BY created_at DESC, rowid DESC",
    )?;
    stmt.query_map(params![id], |r| {
        Ok(Fact {
            field: r.get(0)?,
            value: r.get(1)?,
            source: r.get(2)?,
            reference: r.get(3)?,
            created_at: r.get(4)?,
        })
    })?
    .collect()
}

pub fn sightings(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Sighting>> {
    let mut stmt = conn.prepare(
        "SELECT x.receipt_id, x.line, x.printed, x.quantity, x.unit, x.price, x.currency, x.seen_at, r.confirmed_at IS NOT NULL, m.ingredient_id
         FROM product_sightings x JOIN receipts r ON r.id = x.receipt_id
         LEFT JOIN receipt_line_matches m ON m.receipt_id = x.receipt_id AND m.line = x.line
         WHERE x.product_id = ?1 ORDER BY x.seen_at DESC",
    )?;
    stmt.query_map(params![id], |r| {
        Ok(Sighting {
            receipt_id: r.get(0)?,
            line: r.get(1)?,
            printed: r.get(2)?,
            quantity: r.get(3)?,
            unit: r.get(4)?,
            price: r.get(5)?,
            currency: r.get(6)?,
            seen_at: r.get(7)?,
            confirmed: r.get(8)?,
            priced_as: r.get(9)?,
        })
    })?
    .collect()
}

pub fn keys(conn: &Connection, id: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt =
        conn.prepare("SELECT key FROM product_keys WHERE product_id = ?1 ORDER BY key")?;
    stmt.query_map(params![id], |r| r.get(0))?.collect()
}

/// Values given to a product. `None` leaves a field as it is; `Some(None)`
/// clears it.
#[derive(Debug, Default, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fields {
    #[serde(default, deserialize_with = "some")]
    pub name: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub brand: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub barcode: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub category: Option<Option<String>>,
    #[serde(default, deserialize_with = "some")]
    pub package_grams: Option<Option<f64>>,
}

/// A field that is present is `Some`, even when it is null.
fn some<'de, T: serde::Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    <Option<T> as serde::Deserialize>::deserialize(d).map(Some)
}

/// Why a change to a product was refused.
#[derive(Debug)]
pub enum Refused {
    NotFound,
    Invalid(String),
    Db(rusqlite::Error),
}

impl From<rusqlite::Error> for Refused {
    fn from(e: rusqlite::Error) -> Self {
        Refused::Db(e)
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::NotFound => write!(f, "no such product"),
            Refused::Invalid(why) => write!(f, "{why}"),
            Refused::Db(e) => write!(f, "{e}"),
        }
    }
}

fn exists(conn: &Connection, id: &str) -> Result<(), Refused> {
    let found: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM products WHERE id = ?1 AND deleted_at IS NULL)",
        params![id],
        |r| r.get(0),
    )?;
    if found {
        Ok(())
    } else {
        Err(Refused::NotFound)
    }
}

/// Sets the given fields, each a fact from `source` (with its `reference`).
/// A value equal to the current one is not recorded again.
pub fn set_fields(
    conn: &Connection,
    id: &str,
    fields: &Fields,
    source: &str,
    reference: Option<&str>,
    now: i64,
) -> Result<(), Refused> {
    exists(conn, id)?;
    let text = |v: &Option<Option<String>>| {
        v.clone()
            .map(|v| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
    };
    let mut changes: Vec<(&str, Option<String>)> = Vec::new();
    if let Some(name) = text(&fields.name) {
        changes.push((
            "name",
            Some(name.ok_or_else(|| Refused::Invalid("a product needs a name".into()))?),
        ));
    }
    if let Some(brand) = text(&fields.brand) {
        changes.push(("brand", brand));
    }
    if let Some(barcode) = text(&fields.barcode) {
        if let Some(code) = &barcode {
            if !crate::openfoodfacts::valid_barcode(code) {
                return Err(Refused::Invalid(format!(
                    "“{code}” is not a barcode: 8 to 14 digits"
                )));
            }
        }
        changes.push(("barcode", barcode));
    }
    if let Some(category) = text(&fields.category) {
        if let Some(c) = &category {
            if !CATEGORIES.contains(&c.as_str()) {
                return Err(Refused::Invalid(format!(
                    "unknown category “{c}”; one of {}",
                    CATEGORIES.join(", ")
                )));
            }
        }
        changes.push(("category", category));
    }
    if let Some(grams) = fields.package_grams {
        if grams.is_some_and(|g| !(g > 0.0)) {
            return Err(Refused::Invalid(
                "the package must weigh more than 0 g".into(),
            ));
        }
        changes.push(("package_grams", grams.map(|g| g.to_string())));
    }
    for (field, value) in changes {
        // Field names come from the list above, never from input.
        let current: Option<String> = conn.query_row(
            &format!("SELECT CAST({field} AS TEXT) FROM products WHERE id = ?1"),
            params![id],
            |r| r.get(0),
        )?;
        let same = match (field, &current, &value) {
            ("package_grams", Some(a), Some(b)) => a.parse::<f64>().ok() == b.parse::<f64>().ok(),
            _ => current == value,
        };
        if same {
            continue;
        }
        if field == "package_grams" {
            conn.execute(
                "UPDATE products SET package_grams = ?1, updated_at = ?2 WHERE id = ?3",
                params![
                    value.as_deref().and_then(|v| v.parse::<f64>().ok()),
                    now,
                    id
                ],
            )?;
        } else {
            conn.execute(
                &format!("UPDATE products SET {field} = ?1, updated_at = ?2 WHERE id = ?3"),
                params![value, now, id],
            )?;
        }
        add_fact(conn, id, field, value.as_deref(), source, reference, now)?;
    }
    Ok(())
}

/// Prices every sighting of the product as its ingredient, on any receipt,
/// confirmed or not, unless the line is already matched. Each price is an
/// effect of its receipt. Returns how many lines it priced.
fn price_sightings(conn: &Connection, id: &str, source: &str, now: i64) -> anyhow::Result<usize> {
    let Some((ingredient, grams)) = conn
        .query_row("SELECT ingredient_id, package_grams FROM products WHERE id = ?1 AND ingredient_id IS NOT NULL", params![id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<f64>>(1)?))
        })
        .optional()?
    else {
        return Ok(0);
    };
    let lines: Vec<(String, i64)> = conn
        .prepare("SELECT receipt_id, line FROM product_sightings WHERE product_id = ?1")?
        .query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut priced = 0;
    for (receipt, line) in lines {
        let Some(reading) = super::reading(conn, &receipt)? else {
            continue;
        };
        let Some(item) = reading.items.get(line as usize) else {
            continue;
        };
        if super::products::current_match(conn, &receipt, line as usize, item)?.is_some()
            || super::effects::is_rejected(
                conn,
                &receipt,
                super::effects::REJECT_INGREDIENT,
                &ingredient,
                Some(line),
            )?
        {
            continue;
        }
        super::products::match_line(
            conn,
            &receipt,
            &reading,
            line as usize,
            super::products::MatchInput {
                ingredient_id: &ingredient,
                package_grams: grams,
                source_url: None,
                learn: false,
                source,
            },
            now,
        )?;
        priced += 1;
    }
    Ok(priced)
}

/// Links the product to an ingredient and prices every line it was seen on.
pub fn link(
    conn: &Connection,
    id: &str,
    ingredient_id: &str,
    source: &str,
    now: i64,
) -> Result<usize, Refused> {
    exists(conn, id)?;
    let live: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM ingredients WHERE id = ?1 AND deleted_at IS NULL)",
        params![ingredient_id],
        |r| r.get(0),
    )?;
    if !live {
        return Err(Refused::Invalid(format!(
            "ingredient {ingredient_id} not found"
        )));
    }
    let before: Option<String> = conn.query_row(
        "SELECT ingredient_id FROM products WHERE id = ?1",
        params![id],
        |r| r.get(0),
    )?;
    if before.as_deref() != Some(ingredient_id) {
        if before.is_some() {
            unlink(conn, id, now)?;
        }
        let category: Option<String> = conn.query_row(
            "SELECT category FROM products WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )?;
        conn.execute(
            "UPDATE products SET ingredient_id = ?1, link_source = ?2, updated_at = ?3 WHERE id = ?4",
            params![ingredient_id, source, now, id],
        )?;
        // Food, unless something said otherwise; a fact like any other value.
        if category.is_none() {
            let reference = format!("ingredient {ingredient_id}");
            set_fields(
                conn,
                id,
                &Fields {
                    category: Some(Some("food".into())),
                    ..Default::default()
                },
                source,
                Some(&reference),
                now,
            )?;
        }
    }
    price_sightings(conn, id, source, now).map_err(|e| Refused::Invalid(e.to_string()))
}

/// Takes the ingredient off the product, and the prices its lines recorded as
/// that ingredient with it, except a price edited since.
pub fn unlink(conn: &Connection, id: &str, now: i64) -> Result<(), Refused> {
    exists(conn, id)?;
    let Some(ingredient): Option<String> = conn.query_row(
        "SELECT ingredient_id FROM products WHERE id = ?1",
        params![id],
        |r| r.get(0),
    )?
    else {
        return Ok(());
    };
    let lines: Vec<(String, i64)> = conn
        .prepare("SELECT receipt_id, line FROM product_sightings WHERE product_id = ?1")?
        .query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut prices = Vec::new();
    for (receipt, line) in lines {
        for e in super::effects::for_receipt(conn, &receipt)
            .map_err(|e| Refused::Invalid(e.to_string()))?
        {
            let priced_as = e
                .after
                .get("ingredientId")
                .and_then(serde_json::Value::as_str);
            if e.undone_at.is_none()
                && e.line == Some(line)
                && e.kind == super::effects::PRICE_RECORDED
                && priced_as == Some(ingredient.as_str())
            {
                prices.push(e);
            }
        }
    }
    // Lines of one day share a price row, each holding what the one before
    // left: the latest first, so each finds the value it wrote.
    prices.sort_by(|a, b| (b.created_at, &b.id).cmp(&(a.created_at, &a.id)));
    for e in prices {
        match super::products::undo_price_only(conn, &e, now) {
            Ok(())
            | Err(
                super::effects::UndoError::Changed(_) | super::effects::UndoError::AlreadyUndone,
            ) => {}
            Err(e) => return Err(Refused::Invalid(e.to_string())),
        }
    }
    conn.execute("UPDATE products SET ingredient_id = NULL, link_source = NULL, updated_at = ?1 WHERE id = ?2", params![now, id])?;
    Ok(())
}

/// Marks a product as not worth identifying, or takes the mark off.
pub fn ignore(conn: &Connection, id: &str, ignored: bool, now: i64) -> Result<(), Refused> {
    exists(conn, id)?;
    conn.execute(
        "UPDATE products SET ignored_at = CASE WHEN ?1 THEN coalesce(ignored_at, ?2) END, updated_at = ?2 WHERE id = ?3",
        params![ignored, now, id],
    )?;
    Ok(())
}

/// One product printed two ways: `from`'s keys, sightings and facts move to
/// `into`, which keeps its own values and takes `from`'s where it has none.
/// Lines that came along are priced when `into` has an ingredient.
pub fn merge(conn: &Connection, from: &str, into: &str, now: i64) -> Result<usize, Refused> {
    exists(conn, from)?;
    exists(conn, into)?;
    if from == into {
        return Err(Refused::Invalid(
            "a product cannot be merged into itself".into(),
        ));
    }
    let store = |id: &str| {
        conn.query_row(
            "SELECT store_id FROM products WHERE id = ?1",
            params![id],
            |r| r.get::<_, String>(0),
        )
    };
    if store(from)? != store(into)? {
        return Err(Refused::Invalid(
            "only products of the same shop can be merged".into(),
        ));
    }
    conn.execute(
        "UPDATE products SET
            brand = coalesce(brand, (SELECT brand FROM products WHERE id = ?1)),
            barcode = coalesce(barcode, (SELECT barcode FROM products WHERE id = ?1)),
            category = coalesce(category, (SELECT category FROM products WHERE id = ?1)),
            package_grams = coalesce(package_grams, (SELECT package_grams FROM products WHERE id = ?1)),
            link_source = CASE WHEN ingredient_id IS NULL THEN (SELECT link_source FROM products WHERE id = ?1) ELSE link_source END,
            ingredient_id = coalesce(ingredient_id, (SELECT ingredient_id FROM products WHERE id = ?1)),
            updated_at = ?2
         WHERE id = ?3",
        params![from, now, into],
    )?;
    for table in ["product_keys", "product_sightings", "product_facts"] {
        conn.execute(
            &format!("UPDATE {table} SET product_id = ?1 WHERE product_id = ?2"),
            params![into, from],
        )?;
    }
    add_fact(conn, into, "merged", Some(from), FROM_USER, None, now)?;
    conn.execute(
        "UPDATE products SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
        params![now, from],
    )?;
    price_sightings(conn, into, super::MANUAL, now).map_err(|e| Refused::Invalid(e.to_string()))
}

/// What a confirmed receipt still leaves open: no transaction (unless the
/// reading says it was paid in cash), and how many of its products are open.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StillOpen {
    pub transaction: bool,
    pub products: i64,
}

/// [`StillOpen`] for every confirmed receipt that leaves something open.
pub fn still_open(conn: &Connection) -> rusqlite::Result<Vec<(String, StillOpen)>> {
    let sql = format!(
        "SELECT * FROM (
            SELECT r.id,
                   r.transaction_id IS NULL AND coalesce(json_extract(r.parsed_json, '$.payment_method'), '') <> 'cash' AS no_transaction,
                   (SELECT count(DISTINCT x.product_id) FROM product_sightings x JOIN products p ON p.id = x.product_id
                     WHERE x.receipt_id = r.id AND p.deleted_at IS NULL AND {OPEN_SQL}) AS products
              FROM receipts r
             WHERE r.deleted_at IS NULL AND r.confirmed_at IS NOT NULL AND r.parsed = 1 AND r.parsed_json IS NOT NULL)
         WHERE no_transaction OR products > 0"
    );
    let mut stmt = conn.prepare(&sql)?;
    stmt.query_map([], |r| {
        Ok((
            r.get(0)?,
            StillOpen {
                transaction: r.get(1)?,
                products: r.get(2)?,
            },
        ))
    })?
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> r2d2::PooledConnection<r2d2_sqlite::SqliteConnectionManager> {
        let conn = crate::db::init_memory().unwrap().get().unwrap();
        conn.execute_batch(
            "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('lidl', 'Lidl', 1, 1), ('konzum', 'Konzum', 1, 1);
             INSERT INTO receipts (id, local_path, parsed, store_id, created_at, updated_at) VALUES ('r1', '', 1, 'lidl', 1, 1), ('r2', '', 1, 'lidl', 1, 1), ('r3', '', 1, 'konzum', 1, 1);",
        )
        .unwrap();
        conn
    }

    fn item(name: &str, code: Option<&str>, kind: Option<&str>) -> ParsedItem {
        ParsedItem {
            name: name.into(),
            price: 1.0,
            currency: "EUR".into(),
            code: code.map(Into::into),
            kind: kind.map(Into::into),
            ..Default::default()
        }
    }

    fn reading(items: Vec<ParsedItem>) -> ParsedReceipt {
        ParsedReceipt {
            merchant: "Lidl".into(),
            date: "2026-09-01".into(),
            total: 1.0,
            currency: "EUR".into(),
            items,
            ..Default::default()
        }
    }

    fn count(conn: &Connection, sql: &str) -> i64 {
        conn.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn every_product_line_food_or_not_is_a_sighting_and_others_are_not() {
        let conn = conn();
        let r = reading(vec![
            item("MLIJEKO 1L", Some("3850108020151"), None),
            item("DOMESTOS 750ML", None, None),
            item("POVRATNA NAKNADA", None, Some("deposit")),
        ]);
        sight(&conn, "r1", &r, 5).unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM product_sightings"), 2);
        assert_eq!(count(&conn, "SELECT count(*) FROM products"), 2);
        let barcode: Option<String> = conn
            .query_row(
                "SELECT barcode FROM products WHERE name = 'MLIJEKO 1L'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(barcode.as_deref(), Some("3850108020151"));
        let (source, reference): (String, String) =
            conn.query_row("SELECT source, reference FROM product_facts WHERE field = 'name' AND value = 'DOMESTOS 750ML'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((source.as_str(), reference.as_str()), ("receipt", "r1"));
        // Again: nothing new.
        sight(&conn, "r1", &r, 6).unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM products"), 2);
    }

    #[test]
    fn the_same_printing_at_the_same_store_is_one_product_and_another_store_another() {
        let conn = conn();
        let r = reading(vec![item("MLIJEKO 1L", None, None)]);
        sight(&conn, "r1", &r, 5).unwrap();
        sight(&conn, "r2", &r, 5).unwrap();
        sight(&conn, "r3", &r, 5).unwrap();
        assert_eq!(
            count(
                &conn,
                "SELECT count(DISTINCT product_id) FROM product_sightings WHERE receipt_id IN ('r1','r2')"
            ),
            1
        );
        assert_eq!(count(&conn, "SELECT count(*) FROM products"), 2);
    }

    #[test]
    fn a_code_finds_the_product_printed_another_way_and_learns_that_name() {
        let conn = conn();
        sight(
            &conn,
            "r1",
            &reading(vec![item("MLIJEKO 1L", Some("12345"), None)]),
            5,
        )
        .unwrap();
        sight(
            &conn,
            "r2",
            &reading(vec![item("MLIJ. SVJ. 1L", Some("12345"), None)]),
            5,
        )
        .unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM products"), 1);
        assert_eq!(count(&conn, "SELECT count(*) FROM product_keys"), 3);
    }

    #[test]
    fn a_renamed_line_moves_and_the_product_left_alone_goes() {
        let conn = conn();
        sight(&conn, "r1", &reading(vec![item("MLIEKO", None, None)]), 5).unwrap();
        sight(&conn, "r1", &reading(vec![item("MLIJEKO", None, None)]), 6).unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM products"), 1);
        assert_eq!(
            count(
                &conn,
                "SELECT count(*) FROM products WHERE name = 'MLIJEKO'"
            ),
            1
        );
        // A product the user said something about stays without sightings.
        let id: String = conn
            .query_row("SELECT id FROM products", [], |r| r.get(0))
            .unwrap();
        add_fact(&conn, &id, "category", Some("food"), FROM_USER, None, 7).unwrap();
        forget_receipt(&conn, "r1").unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM products"), 1);
    }

    #[test]
    fn a_receipt_without_a_store_has_no_sightings() {
        let conn = conn();
        sight(&conn, "r1", &reading(vec![item("MLIJEKO", None, None)]), 5).unwrap();
        conn.execute("UPDATE receipts SET store_id = NULL WHERE id = 'r1'", [])
            .unwrap();
        sight(&conn, "r1", &reading(vec![item("MLIJEKO", None, None)]), 6).unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM product_sightings"), 0);
        assert_eq!(count(&conn, "SELECT count(*) FROM products"), 0);
    }

    /// Saves the reading on the receipt and sees its lines, as a parse does.
    fn read(conn: &Connection, receipt: &str, r: &ParsedReceipt) {
        conn.execute(
            "UPDATE receipts SET parsed_json = ?1 WHERE id = ?2",
            params![serde_json::to_string(r).unwrap(), receipt],
        )
        .unwrap();
        sight(conn, receipt, r, 5).unwrap();
    }

    fn with_milk(conn: &Connection) -> String {
        conn.execute(
            "INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at)
             VALUES ('milk', 'Milk', 1, 1, 1, 1, 1, 1)",
            [],
        )
        .unwrap();
        let r = reading(vec![
            item("MLIJEKO 1L", None, None),
            item("DOMESTOS", None, None),
        ]);
        read(conn, "r1", &r);
        // The same day at the same store, at another price: one price row for both.
        let mut dearer = r.clone();
        dearer.items[0].price = 1.2;
        read(conn, "r2", &dearer);
        conn.execute("UPDATE receipts SET confirmed_at = 9 WHERE id = 'r2'", [])
            .unwrap();
        conn.query_row(
            "SELECT id FROM products WHERE name = 'MLIJEKO 1L'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn linking_prices_every_line_it_was_seen_on_confirmed_or_not_and_unlinking_takes_them_back() {
        let conn = conn();
        let milk = with_milk(&conn);
        assert_eq!(link(&conn, &milk, "milk", "manual", 10).unwrap(), 2);
        assert_eq!(
            count(
                &conn,
                "SELECT count(*) FROM receipt_line_matches WHERE ingredient_id = 'milk'"
            ),
            2
        );
        assert_eq!(
            count(
                &conn,
                "SELECT count(*) FROM receipt_effects WHERE kind = 'price_recorded' AND receipt_id = 'r2'"
            ),
            1,
            "an effect of each receipt"
        );
        let row = get(&conn, &milk).unwrap().unwrap();
        assert_eq!((row.category.as_deref(), row.open), (Some("food"), false));
        assert_eq!(
            count(
                &conn,
                "SELECT count(*) FROM product_facts WHERE field = 'category' AND value = 'food' AND source = 'manual'"
            ),
            1,
            "the category says where it came from"
        );
        // Again: nothing new.
        assert_eq!(link(&conn, &milk, "milk", "manual", 11).unwrap(), 0);

        unlink(&conn, &milk, 12).unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM receipt_line_matches"), 0);
        assert_eq!(
            count(
                &conn,
                "SELECT count(*) FROM ingredient_prices WHERE deleted_at IS NULL"
            ),
            0
        );
        assert!(
            !get(&conn, &milk).unwrap().unwrap().open,
            "food without an ingredient is settled: it keeps its category"
        );
    }

    #[test]
    fn a_value_says_where_it_came_from_and_a_bad_one_is_refused() {
        let conn = conn();
        with_milk(&conn);
        let cleaner: String = conn
            .query_row("SELECT id FROM products WHERE name = 'DOMESTOS'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(
            get(&conn, &cleaner).unwrap().unwrap().open,
            "no category yet"
        );
        let fields = Fields {
            category: Some(Some("household".into())),
            brand: Some(Some("Unilever".into())),
            ..Default::default()
        };
        set_fields(&conn, &cleaner, &fields, FROM_USER, None, 10).unwrap();
        let row = get(&conn, &cleaner).unwrap().unwrap();
        assert!(!row.open, "non-food needs no ingredient");
        let said: Vec<(String, String)> = facts(&conn, &cleaner)
            .unwrap()
            .into_iter()
            .map(|f| (f.field, f.source))
            .collect();
        assert!(
            said.contains(&("category".into(), "manual".into()))
                && said.contains(&("name".into(), "receipt".into()))
        );
        // The same value again is not a new fact.
        set_fields(&conn, &cleaner, &fields, FROM_USER, None, 11).unwrap();
        assert_eq!(
            count(
                &conn,
                "SELECT count(*) FROM product_facts WHERE field = 'category'"
            ),
            1
        );
        for bad in [
            Fields {
                category: Some(Some("toys".into())),
                ..Default::default()
            },
            Fields {
                barcode: Some(Some("12AB".into())),
                ..Default::default()
            },
            Fields {
                name: Some(None),
                ..Default::default()
            },
        ] {
            assert!(matches!(
                set_fields(&conn, &cleaner, &bad, FROM_USER, None, 12),
                Err(Refused::Invalid(_))
            ));
        }
        ignore(&conn, &cleaner, true, 13).unwrap();
        assert!(get(&conn, &cleaner).unwrap().unwrap().ignored);
    }

    #[test]
    fn merging_moves_the_lines_and_prices_them_as_the_product_kept() {
        let conn = conn();
        let milk = with_milk(&conn);
        link(&conn, &milk, "milk", "manual", 10).unwrap();
        read(
            &conn,
            "r1",
            &reading(vec![
                item("MLIJEKO 1L", None, None),
                item("DOMESTOS", None, None),
                item("MLIJ. 1L", None, None),
            ]),
        );
        let other: String = conn
            .query_row("SELECT id FROM products WHERE name = 'MLIJ. 1L'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(
            merge(&conn, &other, &milk, 11).unwrap(),
            1,
            "its line is priced as milk"
        );
        assert!(get(&conn, &other).unwrap().is_none());
        // The next receipt printing it that way finds the product kept.
        let r3 = reading(vec![item("MLIJ. 1L", None, None)]);
        conn.execute("UPDATE receipts SET store_id = 'lidl' WHERE id = 'r3'", [])
            .unwrap();
        read(&conn, "r3", &r3);
        assert_eq!(
            conn.query_row(
                "SELECT product_id FROM product_sightings WHERE receipt_id = 'r3'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            milk
        );
        // A rerun of the receipt it came from keeps the line on the product kept.
        read(
            &conn,
            "r1",
            &reading(vec![
                item("MLIJEKO 1L", None, None),
                item("DOMESTOS", None, None),
                item("MLIJ. 1L", None, None),
            ]),
        );
        assert_eq!(
            count(
                &conn,
                "SELECT count(*) FROM products WHERE deleted_at IS NULL AND name LIKE 'MLIJ%'"
            ),
            1
        );
    }

    #[test]
    fn a_confirmed_receipt_lists_what_it_leaves_open_until_it_is_filled_in() {
        let conn = conn();
        let milk = with_milk(&conn);
        // r2 is confirmed, without a transaction, its milk and cleaner unknown.
        assert_eq!(
            still_open(&conn).unwrap(),
            [(
                "r2".to_string(),
                StillOpen {
                    transaction: true,
                    products: 2
                }
            )]
        );
        // Food without an ingredient is settled.
        let food = Fields {
            category: Some(Some("food".into())),
            ..Default::default()
        };
        set_fields(&conn, &milk, &food, FROM_USER, None, 10).unwrap();
        assert_eq!(
            still_open(&conn).unwrap()[0].1.products,
            1,
            "only the cleaner"
        );
        let cleaner: String = conn
            .query_row("SELECT id FROM products WHERE name = 'DOMESTOS'", [], |r| {
                r.get(0)
            })
            .unwrap();
        ignore(&conn, &cleaner, true, 11).unwrap();
        assert_eq!(
            still_open(&conn).unwrap(),
            [(
                "r2".to_string(),
                StillOpen {
                    transaction: true,
                    products: 0
                }
            )]
        );
        // Paid in cash: no transaction to wait for.
        conn.execute("UPDATE receipts SET parsed_json = json_set(parsed_json, '$.payment_method', 'cash') WHERE id = 'r2'", []).unwrap();
        assert!(still_open(&conn).unwrap().is_empty());
    }
}
