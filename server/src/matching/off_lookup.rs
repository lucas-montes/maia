//! `lookup_openfoodfacts`: Open Food Facts searched by a product's brand and
//! name (`workflows::matching::LookupOpenFoodFacts`).
//!
//! Only a product with a brand, or a name a model cleaned (an open
//! `product.name` suggestion of origin `model`), is searched: receipts cut
//! names short. One close hit gives suggestions (origin `openfoodfacts`) for
//! what the product lacks: a barcode, a brand, a package size; its nutrition
//! goes on the product's open "new ingredient" suggestion as a draft. More
//! than one close hit gives nothing. See `context/receipts/suggestions.md`.

use rusqlite::{Connection, params};
use serde_json::json;

use super::text::Package;
use crate::openfoodfacts::{self as off, Hit};
use crate::suggestions::{self, New, PRODUCT_NEW_INGREDIENT};

/// How sure a single close hit is.
pub const CONFIDENCE: f64 = 0.8;

/// A product to search for.
#[derive(Debug, Clone)]
pub struct Wanted {
    pub id: String,
    pub brand: Option<String>,
    pub name: String,
    pub has_brand: bool,
    pub has_barcode: bool,
    pub has_package: bool,
    pub query: String,
}

/// Food, drink or not yet known products, live and not ignored, lacking a
/// barcode, a brand, a package or an ingredient, with a brand or a
/// model-cleaned name. Their own brand and name come first, then what is
/// suggested.
pub fn wanted(conn: &Connection) -> rusqlite::Result<Vec<Wanted>> {
    let open = |kind: &str, origin: &str| {
        format!(
            "(SELECT json_extract(s.value_json, '$.value') FROM suggestions s
               WHERE s.kind = '{kind}' AND s.target_id = p.id AND s.state = 'open' {origin}
               ORDER BY s.created_at DESC LIMIT 1)"
        )
    };
    let sql = format!(
        "SELECT p.id, p.name, p.brand, {}, {}, p.barcode IS NOT NULL, p.package_amount IS NOT NULL
           FROM products p
          WHERE p.deleted_at IS NULL AND p.ignored_at IS NULL
            AND (p.category IS NULL OR p.category IN ('food', 'drink'))
            AND (p.barcode IS NULL OR p.brand IS NULL OR p.package_amount IS NULL OR p.ingredient_id IS NULL)
          ORDER BY p.created_at, p.id",
        open("product.name", "AND s.origin = 'model'"),
        open("product.brand", ""),
    );
    let rows = conn
        .prepare(&sql)?
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, bool>(5)?,
                r.get::<_, bool>(6)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows
        .into_iter()
        .filter_map(
            |(id, name, own_brand, clean, suggested_brand, has_barcode, has_package)| {
                if own_brand.is_none() && clean.is_none() {
                    return None;
                }
                let has_brand = own_brand.is_some();
                let brand = own_brand.or(suggested_brand);
                let name = clean.unwrap_or(name);
                let query = off::query(brand.as_deref(), &name);
                (!query.is_empty()).then_some(Wanted {
                    id,
                    brand,
                    name,
                    has_brand,
                    has_barcode,
                    has_package,
                    query,
                })
            },
        )
        .collect())
}

/// What one search came to for a product.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Found {
    pub suggested: usize,
    pub drafts: usize,
    /// No close hit.
    pub none: bool,
    /// More than one close hit: nothing suggested.
    pub ambiguous: bool,
}

/// Writes what the search answer [body] says about [w].
pub fn record(
    conn: &Connection,
    w: &Wanted,
    body: &serde_json::Value,
    run_id: Option<&str>,
    now: i64,
) -> anyhow::Result<Found> {
    let hits = off::hits(body);
    let close = off::close(&hits, w.brand.as_deref(), &w.name);
    let hit: &Hit = match close.as_slice() {
        [] => {
            return Ok(Found {
                none: true,
                ..Found::default()
            });
        }
        [one] => one,
        _ => {
            return Ok(Found {
                ambiguous: true,
                ..Found::default()
            });
        }
    };
    let mut out = Found::default();
    let reason = format!(
        "Open Food Facts: {}{}{} ({})",
        hit.name,
        hit.brand
            .as_deref()
            .map(|b| format!(", {b}"))
            .unwrap_or_default(),
        hit.quantity
            .as_deref()
            .map(|q| format!(", {q}"))
            .unwrap_or_default(),
        hit.barcode,
    );
    let mut proposed: Vec<(&str, String)> = Vec::new();
    if !w.has_barcode {
        proposed.push(("product.barcode", hit.barcode.clone()));
    }
    if let Some(brand) = hit.brand.clone().filter(|_| !w.has_brand) {
        proposed.push(("product.brand", brand));
    }
    if let Some(size) = hit
        .quantity
        .as_deref()
        .and_then(Package::parse)
        .filter(|_| !w.has_package)
    {
        proposed.push(("product.package", size.to_string()));
    }
    for (kind, value) in proposed {
        if suggestions::suggest(
            conn,
            &New {
                kind,
                target_id: &w.id,
                value: &value,
                confidence: Some(CONFIDENCE),
                reason: Some(&reason),
                origin: "openfoodfacts",
                model: None,
                fingerprint: None,
                run_id,
            },
            now,
        )?
        .is_some()
        {
            out.suggested += 1;
        }
    }
    if let Some(draft) = &hit.draft {
        out.drafts = conn.execute(
            "UPDATE suggestions SET value_json = json_set(value_json, '$.draft', json(?1))
              WHERE kind = ?2 AND target_id = ?3 AND state = 'open'
                AND json_extract(value_json, '$.draft') IS NULL",
            params![json!(draft).to_string(), PRODUCT_NEW_INGREDIENT, w.id],
        )?;
    }
    Ok(out)
}
