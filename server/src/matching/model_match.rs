//! `match_model`: a model's suggestions for products the rules left open,
//! a store at a time, in batches (`workflows::matching::MatchModel`).
//!
//! A product is open when it is live, not ignored and lacks a category, a
//! brand, a package size, or (food, drink or not yet known) an ingredient.
//! Each one asked about gets a `product.asked` signal with a fingerprint of
//! its values, so it is not asked again until they change (or the signal is
//! pruned). **Nothing is applied:** each answer is a suggestion, checked as
//! the manual routes check a value; an id the model made up is dropped and
//! counted. See `context/receipts/suggestions.md`.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::catalog::{self, CATEGORIES};
use super::text::Package;
use crate::events::{self, Event};
use crate::suggestions::{self, New, PRODUCT_INGREDIENT, PRODUCT_NEW_INGREDIENT};

pub const SYSTEM: &str = "You tidy a shop's product list for a personal finance and nutrition database. \
You get one shop's products as its receipts print them (names are cut short and in the shop's language), \
the categories a product can have, and the known ingredients. \
For each product give only what it lacks (listed in needs) and only what you are sure of: \
a category from the list; a clean, readable name (brand left out, words written out, the shop's language kept); \
the brand; the package size as printed or known, e.g. 500 g, 1 l, 6 x 330 ml; \
and, for food and drink only, the id of the known ingredient it is, or else a short English name for a new ingredient. \
Only use ids from the lists given. Give a confidence from 0 to 1 and a one-sentence reason for each product. Leave out what you do not know.";

/// The signal that a model was asked about a product.
pub const ASKED: &str = "product.asked";

/// A product a model may be asked about.
#[derive(Debug, Clone)]
pub struct Open {
    pub id: String,
    pub store_id: String,
    pub store_name: String,
    pub name: String,
    pub brand: Option<String>,
    pub barcode: Option<String>,
    pub category: Option<String>,
    pub package: Option<String>,
    pub has_ingredient: bool,
    /// Other printings of it at the shop.
    pub printed: Vec<String>,
    pub fingerprint: String,
}

impl Open {
    fn food(&self) -> bool {
        matches!(
            self.category.as_deref(),
            None | Some("food") | Some("drink")
        )
    }

    /// What it lacks, by the names the answer uses.
    fn needs(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.category.is_none() {
            out.push("category");
        }
        if self.brand.is_none() {
            out.push("brand");
        }
        if self.package.is_none() {
            out.push("package");
        }
        if !self.has_ingredient && self.food() {
            out.push("ingredient");
        }
        out
    }
}

/// What makes a product the same question: its values now.
fn fingerprint(p: &Open) -> String {
    let values = json!([
        p.name,
        p.brand,
        p.barcode,
        p.category,
        p.package,
        p.has_ingredient
    ]);
    let hash = Sha256::digest(values.to_string().as_bytes());
    hash.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Every open product not yet asked about as it is now, a store's together,
/// oldest first.
pub fn waiting(conn: &Connection) -> rusqlite::Result<Vec<Open>> {
    let rows: Vec<Open> = conn
        .prepare(
            "SELECT p.id, p.store_id, s.name, p.name, p.brand, p.barcode, p.category,
                    p.package_amount, p.package_unit, p.package_count, p.ingredient_id IS NOT NULL
               FROM products p JOIN stores s ON s.id = p.store_id AND s.deleted_at IS NULL
              WHERE p.deleted_at IS NULL AND p.ignored_at IS NULL
                AND (p.category IS NULL OR p.brand IS NULL OR p.package_amount IS NULL
                     OR (p.ingredient_id IS NULL AND (p.category IS NULL OR p.category IN ('food', 'drink'))))
              ORDER BY s.name, p.store_id, p.created_at, p.id",
        )?
        .query_map([], |r| {
            let package = catalog::stored_package(
                r.get(7)?,
                r.get::<_, Option<String>>(8)?.as_deref(),
                r.get(9)?,
            );
            Ok(Open {
                id: r.get(0)?,
                store_id: r.get(1)?,
                store_name: r.get(2)?,
                name: r.get(3)?,
                brand: r.get(4)?,
                barcode: r.get(5)?,
                category: r.get(6)?,
                package: package.map(|p| p.to_string()),
                has_ingredient: r.get(10)?,
                printed: Vec::new(),
                fingerprint: String::new(),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for mut p in rows {
        p.fingerprint = fingerprint(&p);
        let asked: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM events
              WHERE subject_table = 'products' AND subject_id = ?1 AND kind = ?2
                AND json_extract(data_json, '$.fingerprint') = ?3)",
            params![p.id, ASKED, p.fingerprint],
            |r| r.get(0),
        )?;
        if !asked {
            out.push(p);
        }
    }
    Ok(out)
}

/// The first [size] of [waiting] that share its first one's store.
pub fn next_batch(waiting: &[Open], size: usize) -> Vec<Open> {
    let Some(store) = waiting.first().map(|p| p.store_id.clone()) else {
        return Vec::new();
    };
    waiting
        .iter()
        .filter(|p| p.store_id == store)
        .take(size)
        .cloned()
        .collect()
}

/// The response schema, in Gemini's `responseSchema` dialect.
pub fn schema() -> Value {
    let nullable = |t: &str, d: &str| json!({ "type": t, "nullable": true, "description": d });
    json!({
        "type": "object",
        "properties": {
            "products": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "description": "The product's id, as given" },
                        "category": nullable("string", "One of the categories given"),
                        "name": nullable("string", "A clean, readable name"),
                        "brand": nullable("string", "The brand"),
                        "package": nullable("string", "The package size: 500 g, 1 l, 6 x 330 ml"),
                        "ingredient_id": nullable("string", "An id from the known ingredients, food and drink only"),
                        "new_ingredient": nullable("string", "A short English name when no known ingredient fits, food and drink only"),
                        "confidence": { "type": "number", "description": "0 to 1" },
                        "reason": { "type": "string", "description": "One sentence" },
                    },
                    "required": ["id", "confidence", "reason"],
                    "propertyOrdering": ["id", "category", "name", "brand", "package", "ingredient_id", "new_ingredient", "confidence", "reason"],
                },
            },
        },
        "required": ["products"],
        "propertyOrdering": ["products"],
    })
}

/// The prompt for [batch], and the ingredient ids an answer may name.
pub fn prompt(conn: &Connection, batch: &[Open]) -> anyhow::Result<(String, HashSet<String>)> {
    let mut known = HashSet::new();
    let ingredients: Vec<Value> = conn
        .prepare(
            "SELECT id, name, brand FROM ingredients WHERE deleted_at IS NULL AND is_archived = 0
              ORDER BY name LIMIT 400",
        )?
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?
        .map(|row| {
            row.map(|(id, name, brand)| {
                known.insert(id.clone());
                json!({ "id": id, "name": name, "brand": brand })
            })
        })
        .collect::<rusqlite::Result<_>>()?;
    let mut products = Vec::new();
    for p in batch {
        let printed: Vec<String> = conn
            .prepare(
                "SELECT DISTINCT printed FROM product_sightings WHERE product_id = ?1 AND printed <> ?2
                  ORDER BY seen_at DESC LIMIT 5",
            )?
            .query_map(params![p.id, p.name], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        products.push(json!({
            "id": p.id, "name": p.name, "also_printed": printed, "brand": p.brand, "barcode": p.barcode,
            "category": p.category, "package": p.package, "needs": p.needs(),
        }));
    }
    let prompt = json!({
        "shop": batch.first().map(|p| p.store_name.clone()),
        "categories": CATEGORIES,
        "products": products,
        "known_ingredients": ingredients,
    });
    Ok((serde_json::to_string_pretty(&prompt)?, known))
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("null"))
        .map(str::to_string)
}

/// What one answer came to.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Written {
    pub suggested: usize,
    /// Values left out: an id not in the lists, a category not in the list,
    /// a package that is no size, an ingredient for what is not food.
    pub dropped: usize,
}

/// Writes the model's answer about [batch] as suggestions, and marks every
/// product of it asked (with its fingerprint), in the caller's transaction.
pub fn record(
    conn: &Connection,
    batch: &[Open],
    known: &HashSet<String>,
    answer: &Value,
    model: &str,
    run_id: Option<&str>,
    now: i64,
) -> anyhow::Result<Written> {
    let by_id: HashMap<&str, &Open> = batch.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut out = Written::default();
    let items = answer
        .get("products")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for item in &items {
        let Some(p) = text(item, "id").and_then(|id| by_id.get(id.as_str()).copied()) else {
            out.dropped += 1;
            continue;
        };
        let confidence = item
            .get("confidence")
            .and_then(Value::as_f64)
            .map(|c| c.clamp(0.0, 1.0));
        let reason = text(item, "reason");
        let mut proposed: Vec<(&str, String)> = Vec::new();
        let mut category = p.category.clone();
        if let Some(c) = text(item, "category").map(|c| c.to_lowercase()) {
            if !CATEGORIES.contains(&c.as_str()) {
                out.dropped += 1;
            } else if p.category.is_none() {
                category = Some(c.clone());
                proposed.push(("product.category", c));
            }
        }
        if let Some(name) = text(item, "name").filter(|n| *n != p.name) {
            proposed.push(("product.name", name));
        }
        if let Some(brand) = text(item, "brand").filter(|_| p.brand.is_none()) {
            proposed.push(("product.brand", brand));
        }
        if let Some(package) = text(item, "package").filter(|_| p.package.is_none()) {
            match Package::parse(&package) {
                Some(size) => proposed.push(("product.package", size.to_string())),
                None => out.dropped += 1,
            }
        }
        let food = matches!(category.as_deref(), Some("food") | Some("drink"));
        let ingredient = text(item, "ingredient_id");
        let new_ingredient = text(item, "new_ingredient");
        if !p.has_ingredient {
            match (ingredient, new_ingredient) {
                (Some(_), _) | (None, Some(_)) if !food => out.dropped += 1,
                (Some(id), _) if known.contains(&id) => proposed.push((PRODUCT_INGREDIENT, id)),
                (Some(_), _) => out.dropped += 1,
                (None, Some(name)) => proposed.push((PRODUCT_NEW_INGREDIENT, name)),
                (None, None) => {}
            }
        }
        for (kind, value) in proposed {
            if suggestions::suggest(
                conn,
                &New {
                    kind,
                    target_id: &p.id,
                    value: &value,
                    confidence,
                    reason: reason.as_deref(),
                    origin: "model",
                    model: Some(model),
                    fingerprint: Some(&p.fingerprint),
                    run_id,
                },
                now,
            )?
            .is_some()
            {
                out.suggested += 1;
            }
        }
    }
    for p in batch {
        let mut asked = Event::signal(ASKED)
            .about("products", &p.id)
            .by(model)
            .data(json!({ "fingerprint": p.fingerprint, "model": model }));
        if let Some(run) = run_id {
            asked = asked.run(run);
        }
        events::publish(conn, &asked, now)?;
    }
    Ok(out)
}
