//! What matching has left and what was made of its suggestions: the counts
//! the Products page, the Overview, the Suggestions page and each matching
//! run's summary show. The suggestions themselves are listed and decided
//! through the server (`/suggestions`); see the server's
//! `context/receipts/suggestions.md`.

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;

/// Open suggestions, by what they are about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Open {
    pub total: i64,
    /// About products.
    pub products: i64,
    /// About receipts (a transaction to link).
    pub receipts: i64,
}

fn has_table(conn: &Connection, table: &str) -> rusqlite::Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// The open suggestions; none on a database from before them (v46).
pub fn open(conn: &Connection) -> rusqlite::Result<Open> {
    if !has_table(conn, "suggestions")? {
        return Ok(Open::default());
    }
    conn.query_row(
        "SELECT count(*),
                count(*) FILTER (WHERE target_table = 'products'),
                count(*) FILTER (WHERE target_table = 'receipts')
           FROM suggestions WHERE state = 'open'",
        [],
        |r| {
            Ok(Open {
                total: r.get(0)?,
                products: r.get(1)?,
                receipts: r.get(2)?,
            })
        },
    )
}

/// How far matching has got. Products are the live ones not ignored; the
/// ones that may have an ingredient are food, drink or not yet known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    pub products: i64,
    /// Food, drink or not yet known.
    pub food_products: i64,
    /// Of those, linked to an ingredient.
    pub linked: i64,
    pub with_category: i64,
    pub with_package: i64,
    /// Receipt lines of food, drink or not-yet-known products.
    pub food_lines: i64,
    /// Of those, priced: their product has an ingredient.
    pub food_lines_priced: i64,
    /// Read receipts, not deleted.
    pub receipts: i64,
    /// Of those, without a transaction (cash ones included).
    pub receipts_without_transaction: i64,
}

/// [part] of [whole] as a whole percent; 0 of 0 is 100.
pub fn percent(part: i64, whole: i64) -> i64 {
    if whole <= 0 {
        100
    } else {
        (part * 100 + whole / 2) / whole
    }
}

pub fn coverage(conn: &Connection) -> rusqlite::Result<Coverage> {
    let food = "(p.category IS NULL OR p.category IN ('food', 'drink'))";
    let (products, food_products, linked, with_category, with_package) = conn.query_row(
        &format!(
            "SELECT count(*), count(*) FILTER (WHERE {food}),
                    count(*) FILTER (WHERE {food} AND p.ingredient_id IS NOT NULL),
                    count(*) FILTER (WHERE p.category IS NOT NULL),
                    count(*) FILTER (WHERE p.package_amount IS NOT NULL)
               FROM products p WHERE p.deleted_at IS NULL AND p.ignored_at IS NULL"
        ),
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;
    let (food_lines, food_lines_priced) = conn.query_row(
        &format!(
            "SELECT count(*), count(*) FILTER (WHERE p.ingredient_id IS NOT NULL)
               FROM product_sightings s
               JOIN products p ON p.id = s.product_id
               JOIN receipts r ON r.id = s.receipt_id AND r.deleted_at IS NULL
              WHERE p.deleted_at IS NULL AND p.ignored_at IS NULL AND {food}"
        ),
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let (receipts, receipts_without_transaction) = conn.query_row(
        "SELECT count(*), count(*) FILTER (WHERE transaction_id IS NULL)
           FROM receipts WHERE deleted_at IS NULL AND parsed = 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(Coverage {
        products,
        food_products,
        linked,
        with_category,
        with_package,
        food_lines,
        food_lines_priced,
        receipts,
        receipts_without_transaction,
    })
}

/// Decided suggestions of one kind, origin and model.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decided {
    pub kind: String,
    pub origin: String,
    pub model: Option<String>,
    pub accepted: i64,
    pub rejected: i64,
}

/// What was made of suggestions, by kind, origin and model; most decided
/// first.
pub fn decided(conn: &Connection) -> rusqlite::Result<Vec<Decided>> {
    if !has_table(conn, "suggestions")? {
        return Ok(Vec::new());
    }
    conn.prepare(
        "SELECT kind, origin, model,
                count(*) FILTER (WHERE state = 'accepted'), count(*) FILTER (WHERE state = 'rejected')
           FROM suggestions WHERE state IN ('accepted', 'rejected')
          GROUP BY kind, origin, model
          ORDER BY count(*) DESC, kind, origin, model",
    )?
    .query_map([], |r| {
        Ok(Decided {
            kind: r.get(0)?,
            origin: r.get(1)?,
            model: r.get(2)?,
            accepted: r.get(3)?,
            rejected: r.get(4)?,
        })
    })?
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> maia::db::DbConnection {
        let pool = maia::db::init_memory().unwrap();
        pool.get().unwrap()
    }

    /// Products, lines and receipts: what is linked, categorised, sized and
    /// priced, and the receipts without a transaction. Deleted and ignored
    /// ones do not count; household goods are no food.
    #[test]
    fn coverage_counts_what_matching_has_done() {
        let conn = conn();
        conn.execute_batch(
            "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('s', 'Shop', 1, 1);
             INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at)
                 VALUES ('milk', 'Milk', 1, 1, 1, 1, 1, 1);
             INSERT INTO transactions (id, type, amount, amount_base, rate_used, currency_code, date, created_at, updated_at)
                 VALUES ('t', 'expense', 5, 5, 1, 'EUR', 1, 1, 1);
             INSERT INTO receipts (id, local_path, parsed, transaction_id, created_at, updated_at) VALUES
                 ('paid', '', 1, 't', 1, 1), ('unpaid', '', 1, NULL, 1, 1), ('unread', '', 0, NULL, 1, 1);
             INSERT INTO receipts (id, local_path, parsed, deleted_at, created_at, updated_at) VALUES ('gone', '', 1, 5, 1, 1);
             INSERT INTO products (id, store_id, name, ingredient_id, category, package_amount, package_unit, created_at, updated_at) VALUES
                 ('milk', 's', 'MLIJEKO', 'milk', 'drink', 1000, 'ml', 1, 1),
                 ('bread', 's', 'KRUH', NULL, 'food', NULL, NULL, 1, 1),
                 ('mystery', 's', 'XYZ', NULL, NULL, NULL, NULL, 1, 1),
                 ('soap', 's', 'SAPUN', NULL, 'hygiene', 100, 'g', 1, 1);
             INSERT INTO products (id, store_id, name, ignored_at, created_at, updated_at) VALUES ('bag', 's', 'VREĆICA', 5, 1, 1);
             INSERT INTO product_sightings (receipt_id, line, product_id, printed, price, currency, seen_at, created_at) VALUES
                 ('paid', 0, 'milk', 'MLIJEKO', 1, 'EUR', 1, 1), ('paid', 1, 'bread', 'KRUH', 1, 'EUR', 1, 1),
                 ('unpaid', 0, 'milk', 'MLIJEKO', 1, 'EUR', 1, 1), ('unpaid', 1, 'soap', 'SAPUN', 1, 'EUR', 1, 1),
                 ('unpaid', 2, 'bag', 'VREĆICA', 1, 'EUR', 1, 1), ('gone', 0, 'milk', 'MLIJEKO', 1, 'EUR', 1, 1);",
        )
        .unwrap();
        let c = coverage(&conn).unwrap();
        assert_eq!(
            c,
            Coverage {
                products: 4,
                food_products: 3,
                linked: 1,
                with_category: 3,
                with_package: 2,
                food_lines: 3,
                food_lines_priced: 2,
                receipts: 2,
                receipts_without_transaction: 1,
            }
        );
        assert_eq!(percent(c.linked, c.food_products), 33);
        assert_eq!(percent(c.food_lines_priced, c.food_lines), 67);
        assert_eq!(percent(0, 0), 100);
    }

    /// Open ones by what they are about; decided ones by kind, origin and
    /// model; stale ones in neither.
    #[test]
    fn open_and_decided_suggestions_are_counted() {
        let conn = conn();
        assert_eq!(open(&conn).unwrap(), Open::default());
        conn.execute_batch(
            "INSERT INTO suggestions (id, kind, target_table, target_id, value_json, origin, model, state, created_at) VALUES
                 ('1', 'product.ingredient', 'products', 'p1', '{}', 'likeness', NULL, 'open', 1),
                 ('2', 'product.brand', 'products', 'p1', '{}', 'model', 'gemma', 'open', 1),
                 ('3', 'receipt.transaction', 'receipts', 'r1', '{}', 'rule', NULL, 'open', 1),
                 ('4', 'product.brand', 'products', 'p2', '{}', 'model', 'gemma', 'accepted', 1),
                 ('5', 'product.brand', 'products', 'p3', '{}', 'model', 'gemma', 'accepted', 1),
                 ('6', 'product.brand', 'products', 'p4', '{}', 'model', 'gemma', 'rejected', 1),
                 ('7', 'product.ingredient', 'products', 'p5', '{}', 'likeness', NULL, 'rejected', 1),
                 ('8', 'product.ingredient', 'products', 'p6', '{}', 'likeness', NULL, 'stale', 1);",
        )
        .unwrap();
        assert_eq!(
            open(&conn).unwrap(),
            Open {
                total: 3,
                products: 2,
                receipts: 1
            }
        );
        assert_eq!(
            decided(&conn).unwrap(),
            [
                Decided {
                    kind: "product.brand".into(),
                    origin: "model".into(),
                    model: Some("gemma".into()),
                    accepted: 2,
                    rejected: 1
                },
                Decided {
                    kind: "product.ingredient".into(),
                    origin: "likeness".into(),
                    model: None,
                    accepted: 0,
                    rejected: 1
                },
            ]
        );
    }
}
