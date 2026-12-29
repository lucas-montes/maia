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
use super::text::{self, Package};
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
    pub ingredient_name: Option<String>,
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
/// Its event is `product.changed`.
pub fn add_fact(
    conn: &Connection,
    product_id: &str,
    field: &str,
    value: Option<&str>,
    source: &str,
    reference: Option<&str>,
    now: i64,
) -> rusqlite::Result<()> {
    fact(
        conn,
        "product.changed",
        product_id,
        field,
        None,
        value,
        source,
        reference,
        now,
    )
}

/// A fact and its change event (`kind`), which has the fact's id: `field`
/// went from `before` to `value`.
#[allow(clippy::too_many_arguments)]
fn fact(
    conn: &Connection,
    kind: &str,
    product_id: &str,
    field: &str,
    before: Option<&str>,
    value: Option<&str>,
    source: &str,
    reference: Option<&str>,
    now: i64,
) -> rusqlite::Result<()> {
    let id = insert_fact(conn, product_id, field, value, source, reference, now)?;
    crate::events::publish(
        conn,
        &crate::events::Event::change_by_source(kind, "products", product_id, source)
            .with_id(&id)
            .before(serde_json::json!({ field: before }))
            .after(serde_json::json!({ field: value }))
            .data(serde_json::json!({ "reference": reference })),
        now,
    )?;
    Ok(())
}

/// The fact alone, with no event: for migrations from before the event log.
pub fn insert_fact(
    conn: &Connection,
    product_id: &str,
    field: &str,
    value: Option<&str>,
    source: &str,
    reference: Option<&str>,
    now: i64,
) -> rusqlite::Result<String> {
    let id = uuid::Uuid::now_v7().to_string();
    conn.execute(
        "INSERT INTO product_facts (id, product_id, field, value, source, reference, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, product_id, field, value, source, reference, now],
    )?;
    Ok(id)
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
    fact(
        conn,
        "product.created",
        &id,
        "name",
        None,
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
        // Nothing the store knows: the line stays without a product until the
        // user links or creates one.
        let Some(product) = (match kept {
            Some(p) => Some(p),
            None => find(conn, &store_id, item)?,
        }) else {
            conn.execute(
                "DELETE FROM product_sightings WHERE receipt_id = ?1 AND line = ?2",
                params![receipt_id, i as i64],
            )?;
            continue;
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
        let (package, _) = text::line_package(
            &item.name,
            item.package.as_deref(),
            item.quantity,
            item.unit.as_deref(),
            item.unit_price,
            item.price,
        );
        conn.execute(
            "INSERT INTO product_sightings (receipt_id, line, product_id, printed, quantity, unit, unit_price, price, currency, seen_at, created_at,
                                            package_amount, package_unit, package_count)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(receipt_id, line) DO UPDATE SET product_id = excluded.product_id, printed = excluded.printed,
                quantity = excluded.quantity, unit = excluded.unit, unit_price = excluded.unit_price, price = excluded.price,
                currency = excluded.currency, seen_at = excluded.seen_at, package_amount = excluded.package_amount,
                package_unit = excluded.package_unit, package_count = excluded.package_count",
            params![receipt_id, i as i64, product, item.name, item.quantity, item.unit, item.unit_price, item.price, currency, seen_at, now,
                    package.map(|p| p.amount), package.map(|p| p.unit), package.map(|p| p.count)],
        )?;
        if package.is_some() {
            fill_package(conn, &product, Some(receipt_id), now)?;
        }
    }
    conn.execute(
        "DELETE FROM product_sightings WHERE receipt_id = ?1 AND line >= ?2",
        params![receipt_id, reading.items.len() as i64],
    )?;
    prune(conn)
}

/// Gives product [id], when it has no package, the one its sightings agree
/// on: a `receipt` fact (and its event) naming [receipt_id]. Sightings that
/// disagree give none. Returns whether it gave one.
pub fn fill_package(
    conn: &Connection,
    id: &str,
    receipt_id: Option<&str>,
    now: i64,
) -> rusqlite::Result<bool> {
    if package_of(conn, id)?.is_some() {
        return Ok(false);
    }
    let seen: Vec<Package> = conn
        .prepare(
            "SELECT package_amount, package_unit, package_count FROM product_sightings
              WHERE product_id = ?1 AND package_unit IS NOT NULL",
        )?
        .query_map(params![id], |r| {
            Ok(stored_package(
                r.get(0)?,
                r.get::<_, Option<String>>(1)?.as_deref(),
                r.get(2)?,
            ))
        })?
        .filter_map(|p| p.transpose())
        .collect::<rusqlite::Result<_>>()?;
    let Some(first) = seen.first() else {
        return Ok(false);
    };
    if !seen.iter().all(|p| p.same(first)) {
        return Ok(false);
    }
    store_package(conn, id, Some(first), now)?;
    fact(
        conn,
        "product.changed",
        id,
        PACKAGE,
        None,
        Some(&first.to_string()),
        FROM_RECEIPT,
        receipt_id,
        now,
    )?;
    Ok(true)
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
        "SELECT s.line, p.id, p.name, p.category, p.ingredient_id, p.ignored_at IS NOT NULL, i.name
         FROM product_sightings s JOIN products p ON p.id = s.product_id
         LEFT JOIN ingredients i ON i.id = p.ingredient_id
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
                ingredient_name: r.get(6)?,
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
    /// The package as it reads ("160 g", "6 x 330 ml"), and its parts:
    /// the total in `g` or `ml` and how many units.
    pub package: Option<String>,
    pub package_amount: Option<f64>,
    pub package_unit: Option<String>,
    pub package_count: Option<u32>,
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

const ROW_SQL: &str = "SELECT p.id, p.store_id, s.name, p.name, p.brand, p.barcode, p.category, p.package_amount,
        p.ingredient_id, i.name, p.link_source, p.ignored_at IS NOT NULL, (OPEN),
        (SELECT count(*) FROM product_sightings x WHERE x.product_id = p.id),
        (SELECT max(seen_at) FROM product_sightings x WHERE x.product_id = p.id),
        (SELECT price FROM product_sightings x WHERE x.product_id = p.id ORDER BY seen_at DESC LIMIT 1),
        (SELECT currency FROM product_sightings x WHERE x.product_id = p.id ORDER BY seen_at DESC LIMIT 1),
        p.package_unit, p.package_count
     FROM products p JOIN stores s ON s.id = p.store_id AND s.deleted_at IS NULL
     LEFT JOIN ingredients i ON i.id = p.ingredient_id AND i.deleted_at IS NULL
     WHERE p.deleted_at IS NULL";

/// A stored package (`package_amount`, `package_unit`, `package_count`).
pub fn stored_package(
    amount: Option<f64>,
    unit: Option<&str>,
    count: Option<u32>,
) -> Option<Package> {
    let unit = match unit? {
        "g" => "g",
        "ml" => "ml",
        _ => return None,
    };
    Some(Package {
        amount: amount?,
        unit,
        count: count.unwrap_or(1).max(1),
    })
}

/// Product [id]'s package, if it has one.
pub fn package_of(conn: &Connection, id: &str) -> rusqlite::Result<Option<Package>> {
    Ok(conn
        .query_row(
            "SELECT package_amount, package_unit, package_count FROM products WHERE id = ?1",
            params![id],
            |r| {
                Ok(stored_package(
                    r.get(0)?,
                    r.get::<_, Option<String>>(1)?.as_deref(),
                    r.get(2)?,
                ))
            },
        )
        .optional()?
        .flatten())
}

/// Sets product [id]'s package, or clears it.
fn store_package(
    conn: &Connection,
    id: &str,
    p: Option<&Package>,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE products SET package_amount = ?1, package_unit = ?2, package_count = ?3, updated_at = ?4
          WHERE id = ?5",
        params![p.map(|p| p.amount), p.map(|p| p.unit), p.map(|p| p.count), now, id],
    )?;
    Ok(())
}

impl ProductRow {
    /// With [ProductRow::package] filled in from its parts.
    fn shown(mut self) -> Self {
        self.package = stored_package(
            self.package_amount,
            self.package_unit.as_deref(),
            self.package_count,
        )
        .map(|p| p.to_string());
        self
    }
}
fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ProductRow> {
    Ok(ProductRow {
        id: r.get(0)?,
        store_id: r.get(1)?,
        store_name: r.get(2)?,
        name: r.get(3)?,
        brand: r.get(4)?,
        barcode: r.get(5)?,
        category: r.get(6)?,
        package: None,
        package_amount: r.get(7)?,
        package_unit: r.get(17)?,
        package_count: r.get(18)?,
        ingredient_id: r.get(8)?,
        ingredient_name: r.get(9)?,
        link_source: r.get(10)?,
        ignored: r.get(11)?,
        open: r.get(12)?,
        seen: r.get(13)?,
        last_seen_at: r.get(14)?,
        last_price: r.get(15)?,
        currency: r.get(16)?,
    }
    .shown())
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

/// The fact field of a product's package; its value as [Package] shows it.
pub const PACKAGE: &str = "package";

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
    /// A package size as it is written: "500 g", "1 l", "6 x 330 ml".
    #[serde(default, deserialize_with = "some")]
    pub package: Option<Option<String>>,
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
    if let Some(package) = text(&fields.package) {
        let package = match package {
            Some(t) => Some(Package::parse(&t).ok_or_else(|| {
                Refused::Invalid(format!(
                    "“{t}” is not a package size: write it as 500 g, 1 l or 6 x 330 ml"
                ))
            })?),
            None => None,
        };
        changes.push((PACKAGE, package.map(|p| p.to_string())));
    }
    for (field, value) in changes {
        // Field names come from the list above, never from input.
        let current: Option<String> = if field == PACKAGE {
            package_of(conn, id)?.map(|p| p.to_string())
        } else {
            conn.query_row(
                &format!("SELECT CAST({field} AS TEXT) FROM products WHERE id = ?1"),
                params![id],
                |r| r.get(0),
            )?
        };
        if current == value {
            continue;
        }
        if field == PACKAGE {
            let package = value.as_deref().and_then(Package::parse);
            store_package(conn, id, package.as_ref(), now)?;
        } else {
            conn.execute(
                &format!("UPDATE products SET {field} = ?1, updated_at = ?2 WHERE id = ?3"),
                params![value, now, id],
            )?;
        }
        fact(
            conn,
            "product.changed",
            id,
            field,
            current.as_deref(),
            value.as_deref(),
            source,
            reference,
            now,
        )?;
    }
    Ok(())
}

/// Prices every sighting of the product as its ingredient, on any receipt,
/// confirmed or not, unless the line is already matched. Each price is an
/// effect of its receipt. Returns how many lines it priced.
fn price_sightings(conn: &Connection, id: &str, source: &str, now: i64) -> anyhow::Result<usize> {
    let Some((ingredient, grams)) = conn
        .query_row("SELECT ingredient_id, CASE WHEN package_unit = 'g' THEN package_amount END FROM products WHERE id = ?1 AND ingredient_id IS NOT NULL", params![id], |r| {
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
            take_off(conn, id, now)?;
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
        crate::events::publish(
            conn,
            &crate::events::Event::change_by_source("product.linked", "products", id, source)
                .before(serde_json::json!({ "ingredientId": before }))
                .after(serde_json::json!({ "ingredientId": ingredient_id })),
            now,
        )?;
    }
    price_sightings(conn, id, source, now).map_err(|e| Refused::Invalid(e.to_string()))
}

/// Takes the ingredient off the product, and the prices its lines recorded as
/// that ingredient with it, except a price edited since. The user's: its event
/// is `product.unlinked`.
pub fn unlink(conn: &Connection, id: &str, now: i64) -> Result<(), Refused> {
    if let Some(ingredient) = take_off(conn, id, now)? {
        crate::events::publish(
            conn,
            &crate::events::Event::change_by_source(
                "product.unlinked",
                "products",
                id,
                super::MANUAL,
            )
            .before(serde_json::json!({ "ingredientId": ingredient }))
            .after(serde_json::json!({ "ingredientId": null })),
            now,
        )?;
    }
    Ok(())
}

/// [`unlink`] with no event; the ingredient it took off.
fn take_off(conn: &Connection, id: &str, now: i64) -> Result<Option<String>, Refused> {
    exists(conn, id)?;
    let Some(ingredient): Option<String> = conn.query_row(
        "SELECT ingredient_id FROM products WHERE id = ?1",
        params![id],
        |r| r.get(0),
    )?
    else {
        return Ok(None);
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
    Ok(Some(ingredient))
}

/// Marks a product as not worth identifying, or takes the mark off.
pub fn ignore(conn: &Connection, id: &str, ignored: bool, now: i64) -> Result<(), Refused> {
    exists(conn, id)?;
    let was: bool = conn.query_row(
        "SELECT ignored_at IS NOT NULL FROM products WHERE id = ?1",
        params![id],
        |r| r.get(0),
    )?;
    conn.execute(
        "UPDATE products SET ignored_at = CASE WHEN ?1 THEN coalesce(ignored_at, ?2) END, updated_at = ?2 WHERE id = ?3",
        params![ignored, now, id],
    )?;
    if was != ignored {
        crate::events::publish(
            conn,
            &crate::events::Event::change_by_source(
                "product.changed",
                "products",
                id,
                super::MANUAL,
            )
            .before(serde_json::json!({ "ignored": was }))
            .after(serde_json::json!({ "ignored": ignored })),
            now,
        )?;
    }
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
            package_unit = CASE WHEN package_amount IS NULL THEN (SELECT package_unit FROM products WHERE id = ?1) ELSE package_unit END,
            package_count = CASE WHEN package_amount IS NULL THEN (SELECT package_count FROM products WHERE id = ?1) ELSE package_count END,
            package_amount = coalesce(package_amount, (SELECT package_amount FROM products WHERE id = ?1)),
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
    fact(
        conn,
        "product.merged",
        into,
        "merged",
        None,
        Some(from),
        FROM_USER,
        None,
        now,
    )?;
    conn.execute(
        "UPDATE products SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
        params![now, from],
    )?;
    price_sightings(conn, into, super::MANUAL, now).map_err(|e| Refused::Invalid(e.to_string()))
}

// ---- A receipt line's product, chosen by the user ----

/// A product of the shop a line may be, for the receipt page.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProductCandidate {
    pub id: String,
    pub name: String,
    pub brand: Option<String>,
    pub score: f64,
    /// How many lines it was seen on.
    pub seen: i64,
}

/// The store's products a line may be, best first: words of the name and
/// brand in common with the printed name, and a barcode equal to its code.
pub fn candidates(
    conn: &Connection,
    store_id: &str,
    item: &ParsedItem,
) -> rusqlite::Result<Vec<ProductCandidate>> {
    let printed = text::tokens(&item.name);
    let code = barcode_of(item);
    let mut stmt = conn.prepare_cached(
        "SELECT p.id, p.name, p.brand, p.barcode, (SELECT count(*) FROM product_sightings s WHERE s.product_id = p.id)
           FROM products p WHERE p.store_id = ?1 AND p.deleted_at IS NULL AND p.ignored_at IS NULL",
    )?;
    let rows = stmt.query_map(params![store_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, i64>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, brand, barcode, seen) = row?;
        let mut words = text::tokens(&name);
        words.extend(brand.as_deref().map(text::tokens).unwrap_or_default());
        let mut score = text::overlap(&printed, &words);
        if code.is_some() && barcode == code {
            score += 2.0;
        }
        if score > 0.0 {
            out.push(ProductCandidate {
                id,
                name,
                brand,
                score,
                seen,
            });
        }
    }
    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.seen.cmp(&a.seen))
    });
    out.truncate(5);
    Ok(out)
}

/// The product line `line` of the reading, and the receipt's store.
fn line_and_store<'a>(
    conn: &Connection,
    receipt_id: &str,
    reading: &'a ParsedReceipt,
    line: usize,
) -> Result<(&'a ParsedItem, String), Refused> {
    let item = reading
        .items
        .get(line)
        .ok_or_else(|| Refused::Invalid(format!("the receipt has no line {line}")))?;
    if item.kind() != "product" {
        return Err(Refused::Invalid("only a sold product has a product".into()));
    }
    let store = store_of(conn, receipt_id)?
        .ok_or_else(|| Refused::Invalid("choose the receipt's shop first".into()))?;
    Ok((item, store))
}

/// This line is that product of the shop: the line's printed name and code are
/// filed under it, so every line printed so, here and on later receipts, is
/// it too. A product the line was on before keeps its other lines.
pub fn link_line(
    conn: &Connection,
    receipt_id: &str,
    reading: &ParsedReceipt,
    line: usize,
    product_id: &str,
    now: i64,
) -> Result<(), Refused> {
    let (item, store_id) = line_and_store(conn, receipt_id, reading, line)?;
    let of_store: Option<String> = conn
        .query_row(
            "SELECT store_id FROM products WHERE id = ?1 AND deleted_at IS NULL",
            params![product_id],
            |r| r.get(0),
        )
        .optional()?;
    match of_store {
        None => return Err(Refused::NotFound),
        Some(s) if s != store_id => {
            return Err(Refused::Invalid("that product is another shop's".into()));
        }
        Some(_) => {}
    }
    for key in keys_of(item) {
        conn.execute(
            "INSERT INTO product_keys (store_id, key, product_id, receipt_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(store_id, key) DO UPDATE SET product_id = excluded.product_id, receipt_id = excluded.receipt_id, created_at = excluded.created_at",
            params![store_id, key, product_id, receipt_id, now],
        )?;
    }
    // Every line printed so at this shop follows, not only this one.
    conn.execute(
        "UPDATE product_sightings SET product_id = ?1
          WHERE printed = ?2 AND product_id IN (SELECT id FROM products WHERE store_id = ?3)",
        params![product_id, item.name, store_id],
    )?;
    conn.execute(
        "DELETE FROM product_sightings WHERE receipt_id = ?1 AND line = ?2",
        params![receipt_id, line as i64],
    )?;
    sight(conn, receipt_id, reading, now)?;
    line_event(
        conn,
        "product.line_linked",
        product_id,
        receipt_id,
        line,
        &item.name,
        now,
    )?;
    Ok(())
}

/// A new product of the shop for this line, named and of the category the user
/// gave; its barcode is the line's code when that is one.
pub fn create_for_line(
    conn: &Connection,
    receipt_id: &str,
    reading: &ParsedReceipt,
    line: usize,
    name: &str,
    category: &str,
    now: i64,
) -> Result<String, Refused> {
    let (item, store_id) = line_and_store(conn, receipt_id, reading, line)?;
    let name = name.trim();
    if name.is_empty() {
        return Err(Refused::Invalid("a product needs a name".into()));
    }
    if !CATEGORIES.contains(&category) {
        return Err(Refused::Invalid(format!("no category {category}")));
    }
    let id = uuid::Uuid::now_v7().to_string();
    let barcode = barcode_of(item);
    conn.execute(
        "INSERT INTO products (id, store_id, name, barcode, category, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![id, store_id, name, barcode, category, now],
    )?;
    fact(
        conn,
        "product.created",
        &id,
        "name",
        None,
        Some(name),
        FROM_USER,
        None,
        now,
    )?;
    add_fact(conn, &id, "category", Some(category), FROM_USER, None, now)?;
    if let Some(code) = &barcode {
        add_fact(
            conn,
            &id,
            "barcode",
            Some(code),
            FROM_RECEIPT,
            Some(receipt_id),
            now,
        )?;
    }
    link_line(conn, receipt_id, reading, line, &id, now)?;
    Ok(id)
}

/// The line is not that product: its printed name and code leave the product,
/// and every line printed so at the shop is without a product again.
pub fn unlink_line(
    conn: &Connection,
    receipt_id: &str,
    reading: &ParsedReceipt,
    line: usize,
    now: i64,
) -> Result<(), Refused> {
    let (item, store_id) = line_and_store(conn, receipt_id, reading, line)?;
    let product: Option<String> = conn
        .query_row(
            "SELECT product_id FROM product_sightings WHERE receipt_id = ?1 AND line = ?2",
            params![receipt_id, line as i64],
            |r| r.get(0),
        )
        .optional()?;
    let Some(product) = product else {
        return Err(Refused::Invalid("the line has no product".into()));
    };
    for key in keys_of(item) {
        conn.execute(
            "DELETE FROM product_keys WHERE store_id = ?1 AND key = ?2 AND product_id = ?3",
            params![store_id, key, product],
        )?;
    }
    conn.execute(
        "DELETE FROM product_sightings WHERE product_id = ?1 AND printed = ?2",
        params![product, item.name],
    )?;
    sight(conn, receipt_id, reading, now)?;
    line_event(
        conn,
        "product.line_unlinked",
        &product,
        receipt_id,
        line,
        &item.name,
        now,
    )?;
    Ok(())
}

/// The user put a receipt line on a product, or took it off.
fn line_event(
    conn: &Connection,
    kind: &str,
    product_id: &str,
    receipt_id: &str,
    line: usize,
    printed: &str,
    now: i64,
) -> rusqlite::Result<i64> {
    crate::events::publish(
        conn,
        &crate::events::Event::change_by_source(kind, "products", product_id, super::MANUAL)
            .data(serde_json::json!({ "receiptId": receipt_id, "line": line, "printed": printed })),
        now,
    )
}

/// How many sold lines of the reading have no product.
pub fn lines_without_product(
    conn: &Connection,
    receipt_id: &str,
    reading: &ParsedReceipt,
) -> rusqlite::Result<usize> {
    let seen: i64 = conn.query_row(
        "SELECT count(*) FROM product_sightings s JOIN products p ON p.id = s.product_id
          WHERE s.receipt_id = ?1 AND p.deleted_at IS NULL",
        params![receipt_id],
        |r| r.get(0),
    )?;
    let sold = reading
        .items
        .iter()
        .filter(|i| i.kind() == "product")
        .count();
    Ok(sold.saturating_sub(seen as usize))
}

/// What a confirmed receipt still leaves open: no transaction (unless the
/// reading says it was paid in cash), and how many of its sold lines have no
/// product.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StillOpen {
    pub transaction: bool,
    pub lines: i64,
}

/// [`StillOpen`] for every confirmed receipt that leaves something open.
pub fn still_open(conn: &Connection) -> rusqlite::Result<Vec<(String, StillOpen)>> {
    let mut stmt = conn.prepare(
        "SELECT * FROM (
            SELECT r.id,
                   r.transaction_id IS NULL AND coalesce(json_extract(r.parsed_json, '$.payment_method'), '') <> 'cash' AS no_transaction,
                   (SELECT count(*) FROM json_each(r.parsed_json, '$.items') j
                     WHERE coalesce(json_extract(j.value, '$.kind'), 'product') NOT IN ('deposit', 'bag', 'fee', 'other')
                       AND NOT EXISTS (SELECT 1 FROM product_sightings x JOIN products p ON p.id = x.product_id
                                        WHERE x.receipt_id = r.id AND x.line = j.key AND p.deleted_at IS NULL)) AS lines
              FROM receipts r
             WHERE r.deleted_at IS NULL AND r.confirmed_at IS NOT NULL AND r.parsed = 1 AND r.parsed_json IS NOT NULL)
         WHERE no_transaction OR lines > 0",
    )?;
    stmt.query_map([], |r| {
        Ok((
            r.get(0)?,
            StillOpen {
                transaction: r.get(1)?,
                lines: r.get(2)?,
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
    fn a_line_the_store_does_not_know_has_no_product_until_one_is_made() {
        let conn = conn();
        let r = reading(vec![
            item("MLIJEKO 1L", Some("3850108020151"), None),
            item("DOMESTOS 750ML", None, None),
            item("POVRATNA NAKNADA", None, Some("deposit")),
        ]);
        sight(&conn, "r1", &r, 5).unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM product_sightings"), 0);
        assert_eq!(count(&conn, "SELECT count(*) FROM products"), 0);
        assert_eq!(lines_without_product(&conn, "r1", &r).unwrap(), 2);

        let milk = create_for_line(&conn, "r1", &r, 0, "Milk 1L", "food", 6).unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM product_sightings"), 1);
        assert_eq!(lines_without_product(&conn, "r1", &r).unwrap(), 1);
        let row = get(&conn, &milk).unwrap().unwrap();
        assert_eq!(
            (
                row.name.as_str(),
                row.category.as_deref(),
                row.barcode.as_deref()
            ),
            ("Milk 1L", Some("food"), Some("3850108020151"))
        );
        let said: Vec<(String, String)> = facts(&conn, &milk)
            .unwrap()
            .into_iter()
            .map(|f| (f.field, f.source))
            .collect();
        assert!(said.contains(&("name".into(), "manual".into())));
        assert!(said.contains(&("barcode".into(), "receipt".into())));
        // Again: nothing new; a deposit has no product.
        sight(&conn, "r1", &r, 7).unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM products"), 1);
        assert!(create_for_line(&conn, "r1", &r, 2, "Deposit", "other", 8).is_err());
        assert!(create_for_line(&conn, "r1", &r, 1, "Domestos", "cheese", 8).is_err());
    }

    #[test]
    fn the_same_printing_at_the_same_store_is_one_product_and_another_store_none() {
        let conn = conn();
        let r = reading(vec![item("MLIJEKO 1L", None, None)]);
        create_for_line(&conn, "r1", &r, 0, "Milk", "food", 5).unwrap();
        sight(&conn, "r2", &r, 5).unwrap();
        sight(&conn, "r3", &r, 5).unwrap();
        assert_eq!(
            count(
                &conn,
                "SELECT count(DISTINCT product_id) FROM product_sightings WHERE receipt_id IN ('r1','r2')"
            ),
            1
        );
        assert_eq!(
            count(
                &conn,
                "SELECT count(*) FROM product_sightings WHERE receipt_id = 'r3'"
            ),
            0
        );
        assert_eq!(count(&conn, "SELECT count(*) FROM products"), 1);
    }

    #[test]
    fn a_code_finds_the_product_printed_another_way_and_learns_that_name() {
        let conn = conn();
        let first = reading(vec![item("MLIJEKO 1L", Some("12345"), None)]);
        create_for_line(&conn, "r1", &first, 0, "Milk", "food", 5).unwrap();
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
    fn linking_a_line_teaches_the_shop_and_unlinking_forgets_it() {
        let conn = conn();
        let first = reading(vec![item("MLIJEKO 1L", None, None)]);
        let milk = create_for_line(&conn, "r1", &first, 0, "Milk 1L", "food", 5).unwrap();
        // Printed another way on another receipt: suggested, then linked.
        let other = reading(vec![item("MLIJEKO SVJEZE 1L", None, None)]);
        sight(&conn, "r2", &other, 6).unwrap();
        let likely = candidates(&conn, "lidl", &other.items[0]).unwrap();
        assert_eq!(likely.first().map(|c| c.id.as_str()), Some(milk.as_str()));
        link_line(&conn, "r2", &other, 0, &milk, 7).unwrap();
        assert_eq!(lines_without_product(&conn, "r2", &other).unwrap(), 0);
        // A later receipt printed so is that product by itself.
        conn.execute("INSERT INTO receipts (id, local_path, parsed, store_id, created_at, updated_at) VALUES ('r4', '', 1, 'lidl', 1, 1)", []).unwrap();
        sight(&conn, "r4", &other, 8).unwrap();
        assert_eq!(lines_without_product(&conn, "r4", &other).unwrap(), 0);
        // Another shop's product is refused.
        let konzum = create_for_line(&conn, "r3", &first, 0, "Milk", "food", 9).unwrap();
        assert!(link_line(&conn, "r2", &other, 0, &konzum, 10).is_err());

        unlink_line(&conn, "r2", &other, 0, 11).unwrap();
        assert_eq!(lines_without_product(&conn, "r2", &other).unwrap(), 1);
        assert_eq!(
            lines_without_product(&conn, "r4", &other).unwrap(),
            1,
            "every line printed so"
        );
        assert_eq!(
            lines_without_product(&conn, "r1", &first).unwrap(),
            0,
            "the first printing stays"
        );
        sight(&conn, "r4", &other, 12).unwrap();
        assert_eq!(
            lines_without_product(&conn, "r4", &other).unwrap(),
            1,
            "the shop forgot it"
        );
    }

    #[test]
    fn a_renamed_line_loses_its_product_and_the_product_stays() {
        let conn = conn();
        let r = reading(vec![item("MLIEKO", None, None)]);
        create_for_line(&conn, "r1", &r, 0, "Milk", "food", 5).unwrap();
        let renamed = reading(vec![item("MLIJEKO", None, None)]);
        sight(&conn, "r1", &renamed, 6).unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM product_sightings"), 0);
        assert_eq!(
            count(&conn, "SELECT count(*) FROM products"),
            1,
            "the user made it"
        );
    }

    #[test]
    fn a_receipt_without_a_store_has_no_sightings() {
        let conn = conn();
        let r = reading(vec![item("MLIJEKO", None, None)]);
        create_for_line(&conn, "r1", &r, 0, "Milk", "food", 5).unwrap();
        conn.execute("UPDATE receipts SET store_id = NULL WHERE id = 'r1'", [])
            .unwrap();
        sight(&conn, "r1", &r, 6).unwrap();
        assert_eq!(count(&conn, "SELECT count(*) FROM product_sightings"), 0);
        assert!(
            create_for_line(&conn, "r1", &r, 0, "Milk", "food", 7).is_err(),
            "no shop"
        );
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
        // Products the shop knows, still without a category.
        for i in &r.items {
            create(conn, "lidl", i, Some("r1"), 4).unwrap();
        }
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
        let line = &of_lines(&conn, "r2").unwrap()[0].1;
        assert_eq!(
            line.ingredient_name.as_deref(),
            Some("Milk"),
            "the receipt page names the ingredient"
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
            Fields {
                package: Some(Some("a big one".into())),
                ..Default::default()
            },
            Fields {
                package: Some(Some("3 pcs".into())),
                ..Default::default()
            },
        ] {
            assert!(matches!(
                set_fields(&conn, &cleaner, &bad, FROM_USER, None, 12),
                Err(Refused::Invalid(_))
            ));
        }
        // A package as it is written is kept as it reads; the same size
        // written otherwise is no change, clearing it is one.
        let package = |p: Option<&str>| Fields {
            package: Some(p.map(Into::into)),
            ..Default::default()
        };
        set_fields(
            &conn,
            &cleaner,
            &package(Some("6x0,75L")),
            FROM_USER,
            None,
            12,
        )
        .unwrap();
        let row = get(&conn, &cleaner).unwrap().unwrap();
        assert_eq!(
            (
                row.package.as_deref(),
                row.package_amount,
                row.package_unit.as_deref(),
                row.package_count
            ),
            (Some("6 x 750 ml"), Some(4500.0), Some("ml"), Some(6))
        );
        set_fields(
            &conn,
            &cleaner,
            &package(Some("6 x 750 ml")),
            FROM_USER,
            None,
            13,
        )
        .unwrap();
        set_fields(&conn, &cleaner, &package(None), FROM_USER, None, 14).unwrap();
        assert_eq!(get(&conn, &cleaner).unwrap().unwrap().package, None);
        let said: Vec<Option<String>> = conn
            .prepare("SELECT value FROM product_facts WHERE field = 'package' AND product_id = ?1 ORDER BY created_at")
            .unwrap()
            .query_map([&cleaner], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(said, [Some("6 x 750 ml".into()), None]);
        ignore(&conn, &cleaner, true, 13).unwrap();
        assert!(get(&conn, &cleaner).unwrap().unwrap().ignored);
    }

    #[test]
    fn merging_moves_the_lines_and_prices_them_as_the_product_kept() {
        let conn = conn();
        let milk = with_milk(&conn);
        link(&conn, &milk, "milk", "manual", 10).unwrap();
        create(&conn, "lidl", &item("MLIJ. 1L", None, None), Some("r1"), 10).unwrap();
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

    /// `(kind, actor_kind, undone)` of every event about `subject`, in order.
    fn events_of(conn: &Connection, subject: &str) -> Vec<(String, String, bool)> {
        conn.prepare(
            "SELECT kind, actor_kind, undone_at IS NOT NULL FROM events WHERE subject_id = ?1 ORDER BY seq",
        )
        .unwrap()
        .query_map([subject], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
    }

    fn event(kind: &str, actor: &str) -> (String, String, bool) {
        (kind.into(), actor.into(), false)
    }

    #[test]
    fn every_change_to_a_product_is_an_event_in_its_transaction() {
        let conn = conn();
        let milk = with_milk(&conn);
        assert_eq!(
            events_of(&conn, &milk),
            [
                event("product.created", "rule"),
                event("product.changed", "rule")
            ],
            "made, then its package from the receipt (MLIJEKO 1L)"
        );
        assert_eq!(
            package_of(&conn, &milk)
                .unwrap()
                .map(|p| p.to_string())
                .as_deref(),
            Some("1 l")
        );

        link(&conn, &milk, "milk", "manual", 10).unwrap();
        link(&conn, &milk, "milk", "manual", 11).unwrap();
        assert_eq!(
            events_of(&conn, &milk)[2..],
            [
                event("product.changed", "user"),
                event("product.linked", "user")
            ],
            "the category it took, then the link; linking again is nothing"
        );
        let (before, after): (String, String) = conn
            .query_row(
                "SELECT before_json, after_json FROM events WHERE kind = 'product.changed' AND actor_kind = 'user'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            (before.as_str(), after.as_str()),
            (r#"{"category":null}"#, r#"{"category":"food"}"#)
        );
        // Each price is an effect of its receipt, and an event with its id.
        let prices = "SELECT count(*) FROM events v JOIN receipt_effects e USING (id)
                       WHERE v.kind = 'receipt.effect' AND e.kind = 'price_recorded'";
        assert_eq!(count(&conn, prices), 2);

        unlink(&conn, &milk, 12).unwrap();
        assert_eq!(
            events_of(&conn, &milk).last().unwrap(),
            &event("product.unlinked", "user")
        );
        assert_eq!(
            count(&conn, &format!("{prices} AND v.undone_at = 12")),
            2,
            "the prices it took back are undone in the log too"
        );

        // A change that is rolled back leaves no event.
        let before = count(&conn, "SELECT count(*) FROM events");
        let tx = conn.unchecked_transaction().unwrap();
        let fields = Fields {
            brand: Some(Some("Dukat".into())),
            ..Default::default()
        };
        set_fields(&tx, &milk, &fields, FROM_USER, None, 13).unwrap();
        drop(tx);
        assert_eq!(count(&conn, "SELECT count(*) FROM events"), before);

        let other = create(&conn, "lidl", &item("MLIJ. 1L", None, None), None, 14).unwrap();
        merge(&conn, &other, &milk, 15).unwrap();
        ignore(&conn, &milk, true, 16).unwrap();
        ignore(&conn, &milk, true, 17).unwrap();
        assert_eq!(
            events_of(&conn, &milk)[5..],
            [
                event("product.merged", "user"),
                event("product.changed", "user")
            ]
        );
    }

    #[test]
    fn a_line_put_on_a_product_or_taken_off_is_an_event_of_the_product() {
        let conn = conn();
        let r = reading(vec![item("MLIJEKO 1L", None, None)]);
        read(&conn, "r1", &r);
        let milk = create_for_line(&conn, "r1", &r, 0, "Milk", "food", 6).unwrap();
        unlink_line(&conn, "r1", &r, 0, 7).unwrap();
        link_line(&conn, "r1", &r, 0, &milk, 8).unwrap();
        assert_eq!(
            events_of(&conn, &milk),
            [
                event("product.created", "user"),
                event("product.changed", "user"),
                event("product.changed", "rule"),
                event("product.line_linked", "user"),
                event("product.line_unlinked", "user"),
                event("product.line_linked", "user"),
            ]
        );
    }

    #[test]
    fn a_confirmed_receipt_lists_what_it_leaves_open_until_it_is_filled_in() {
        let conn = conn();
        with_milk(&conn);
        // r2 is confirmed, without a transaction; a third line the shop does not know.
        let mut r: ParsedReceipt = conn
            .query_row(
                "SELECT parsed_json FROM receipts WHERE id = 'r2'",
                [],
                |r| r.get::<_, String>(0),
            )
            .map(|t| serde_json::from_str(&t).unwrap())
            .unwrap();
        r.items.push(item("KRUH", None, None));
        r.items
            .push(item("POVRATNA NAKNADA", None, Some("deposit")));
        read(&conn, "r2", &r);
        let open = |lines| {
            [(
                "r2".to_string(),
                StillOpen {
                    transaction: true,
                    lines,
                },
            )]
        };
        assert_eq!(still_open(&conn).unwrap(), open(1));
        // A product without a category or an ingredient settles the line.
        create_for_line(&conn, "r2", &r, 2, "Bread", "food", 10).unwrap();
        assert_eq!(still_open(&conn).unwrap(), open(0));
        // Paid in cash: no transaction to wait for.
        conn.execute("UPDATE receipts SET parsed_json = json_set(parsed_json, '$.payment_method', 'cash') WHERE id = 'r2'", []).unwrap();
        assert!(still_open(&conn).unwrap().is_empty());
    }
}
