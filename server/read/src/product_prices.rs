//! What products without an ingredient cost, from the receipt lines they were
//! seen on: the Ingredients page's "Products without an ingredient" and the
//! count on the Prices page. A line is priced per 100 g when it was weighed
//! in g or kg or its package is in g, per litre when weighed in ml or l or its
//! package is in ml, and otherwise per item, which no other product can be
//! compared with.

use rusqlite::{Connection, params};
use serde::Serialize;

/// Products that may have an ingredient: food, drink or not yet known.
const FOOD: &str = "(p.category IS NULL OR p.category IN ('food', 'drink'))";

/// What one price is a price of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Basis {
    /// 100 g.
    Per100g,
    /// A litre.
    PerLitre,
    /// One item, of a size not known.
    PerItem,
}

/// One receipt line, as a price.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinePrice {
    pub receipt_id: String,
    pub seen_at: i64,
    pub store_id: String,
    pub currency: String,
    pub basis: Basis,
    pub value: f64,
}

/// A product without an ingredient and its line prices, oldest first.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductPrices {
    pub id: String,
    pub name: String,
    pub brand: Option<String>,
    pub category: Option<String>,
    pub store_id: String,
    pub store_name: String,
    pub prices: Vec<LinePrice>,
}

/// A package: its total in g or ml.
struct Package {
    amount: f64,
    unit: String,
}

/// The smallest weight or volume in g or ml that is taken as weighed; below
/// it, "1 g" is a count the reading put in the package's unit.
const LEAST_WEIGHED: f64 = 10.0;

/// The price of one line. A line with a package of its own is that many
/// packages; otherwise a weighed line is what was weighed; otherwise it is
/// that many of the product's package; otherwise it is per item.
fn price(
    price: f64,
    quantity: Option<f64>,
    unit: Option<&str>,
    line_package: Option<&Package>,
    product_package: Option<&Package>,
) -> Option<(Basis, f64)> {
    if !price.is_finite() || price <= 0.0 {
        return None;
    }
    let quantity = quantity.filter(|q| *q > 0.0);
    let count = quantity.unwrap_or(1.0);
    let packed = |p: &Package| match p.unit.as_str() {
        "g" if p.amount > 0.0 => Some((Basis::Per100g, count * p.amount)),
        "ml" if p.amount > 0.0 => Some((Basis::PerLitre, count * p.amount)),
        _ => None,
    };
    let weighed = quantity.and_then(|q| match unit? {
        "kg" => Some((Basis::Per100g, q * 1000.0)),
        "l" => Some((Basis::PerLitre, q * 1000.0)),
        "g" if q >= LEAST_WEIGHED => Some((Basis::Per100g, q)),
        "ml" if q >= LEAST_WEIGHED => Some((Basis::PerLitre, q)),
        _ => None,
    });
    let found = line_package
        .and_then(packed)
        .or(weighed)
        .or_else(|| product_package.and_then(packed));
    Some(match found {
        Some((Basis::Per100g, amount)) => (Basis::Per100g, price / amount * 100.0),
        Some((basis, amount)) => (basis, price / amount * 1000.0),
        None => (Basis::PerItem, price / count),
    })
}

/// Every food, drink or not-yet-known product without an ingredient that was
/// seen on a receipt, with what each of its lines cost. Ignored and deleted
/// products, deleted receipts and lines in no plain currency are left out.
pub fn without_ingredient(conn: &Connection) -> rusqlite::Result<Vec<ProductPrices>> {
    let mut products: Vec<ProductPrices> = Vec::new();
    let mut stmt = conn.prepare(&format!(
        "SELECT p.id, p.name, p.brand, p.category, p.store_id, COALESCE(st.name, ''),
                s.receipt_id, s.seen_at, s.currency, s.price, s.quantity, s.unit,
                s.package_amount, s.package_unit, p.package_amount, p.package_unit
           FROM products p
           JOIN product_sightings s ON s.product_id = p.id
           JOIN receipts r ON r.id = s.receipt_id AND r.deleted_at IS NULL
           LEFT JOIN stores st ON st.id = p.store_id
          WHERE p.deleted_at IS NULL AND p.ignored_at IS NULL AND p.ingredient_id IS NULL AND {FOOD}
          ORDER BY p.id, s.seen_at, s.receipt_id, s.line"
    ))?;
    let mut rows = stmt.query(params![])?;
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        if products.last().map(|p| p.id != id).unwrap_or(true) {
            products.push(ProductPrices {
                id: id.clone(),
                name: r.get(1)?,
                brand: r.get(2)?,
                category: r.get(3)?,
                store_id: r.get(4)?,
                store_name: r.get(5)?,
                prices: Vec::new(),
            });
        }
        let currency: String = r.get(8)?;
        if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_uppercase()) {
            continue;
        }
        let package = |at: usize| -> rusqlite::Result<Option<Package>> {
            Ok(
                match (
                    r.get::<_, Option<f64>>(at)?,
                    r.get::<_, Option<String>>(at + 1)?,
                ) {
                    (Some(amount), Some(unit)) => Some(Package { amount, unit }),
                    _ => None,
                },
            )
        };
        let (line_package, product_package) = (package(12)?, package(14)?);
        let unit: Option<String> = r.get(11)?;
        let Some((basis, value)) = price(
            r.get(9)?,
            r.get(10)?,
            unit.as_deref(),
            line_package.as_ref(),
            product_package.as_ref(),
        ) else {
            continue;
        };
        let product = products.last_mut().expect("pushed above");
        product.prices.push(LinePrice {
            receipt_id: r.get(6)?,
            seen_at: r.get(7)?,
            store_id: product.store_id.clone(),
            currency,
            basis,
            value,
        });
    }
    products.retain(|p| !p.prices.is_empty());
    Ok(products)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> maia::db::DbConnection {
        let pool = maia::db::init_memory().unwrap();
        pool.get().unwrap()
    }

    fn setup(conn: &Connection) {
        conn.execute_batch(
            "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('s', 'Shop', 1, 1);
             INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at)
                 VALUES ('milk', 'Milk', 1, 1, 1, 1, 1, 1);
             INSERT INTO receipts (id, local_path, parsed, created_at, updated_at) VALUES ('r1', '', 1, 1, 1), ('r2', '', 1, 1, 1);
             INSERT INTO receipts (id, local_path, parsed, deleted_at, created_at, updated_at) VALUES ('gone', '', 1, 5, 1, 1);",
        )
        .unwrap();
    }

    fn one(conn: &Connection, id: &str) -> Vec<(Basis, f64)> {
        let all = without_ingredient(conn).unwrap();
        let p = all
            .iter()
            .find(|p| p.id == id)
            .unwrap_or_else(|| panic!("{id} missing"));
        p.prices
            .iter()
            .map(|l| (l.basis, (l.value * 1000.0).round() / 1000.0))
            .collect()
    }

    /// Weighed in kg or g, or sold in a package in g (the line's, else the
    /// product's), it is priced per 100 g.
    #[test]
    fn weighed_or_packed_in_grams_is_per_100_g() {
        let conn = conn();
        setup(&conn);
        conn.execute_batch(
            "INSERT INTO products (id, store_id, name, category, package_amount, package_unit, created_at, updated_at) VALUES
                 ('chicken', 's', 'PRSA PILEĆA', 'food', NULL, NULL, 1, 1),
                 ('doritos', 's', 'DORITOS PAPRIKA', 'food', 160, 'g', 1, 1);
             INSERT INTO product_sightings (receipt_id, line, product_id, printed, quantity, unit, price, currency, seen_at, created_at,
                                            package_amount, package_unit, package_count) VALUES
                 ('r1', 0, 'chicken', 'PRSA PILEĆA', 0.709, 'kg', 7.09, 'EUR', 10, 1, NULL, NULL, NULL),
                 ('r1', 1, 'chicken', 'PRSA PILEĆA', 500, 'g', 4.5, 'EUR', 11, 1, NULL, NULL, NULL),
                 ('r1', 2, 'doritos', 'DORITOS PAPRIKA 160G', 2, 'pcs', 3.2, 'EUR', 10, 1, NULL, NULL, NULL),
                 ('r2', 0, 'doritos', 'DORITOS PAPRIKA 200G', 1, NULL, 2.0, 'EUR', 20, 1, 200, 'g', 1);",
        )
        .unwrap();
        assert_eq!(
            one(&conn, "chicken"),
            vec![(Basis::Per100g, 1.0), (Basis::Per100g, 0.9)]
        );
        assert_eq!(
            one(&conn, "doritos"),
            vec![(Basis::Per100g, 1.0), (Basis::Per100g, 1.0)]
        );
    }

    /// Weighed in l or ml, or in a package in ml (a multipack by its total),
    /// it is priced per litre.
    #[test]
    fn liquids_are_per_litre() {
        let conn = conn();
        setup(&conn);
        conn.execute_batch(
            "INSERT INTO products (id, store_id, name, category, package_amount, package_unit, created_at, updated_at) VALUES
                 ('cola', 's', 'COLA 6x0,33L', 'drink', 1980, 'ml', 1, 1),
                 ('juice', 's', 'SOK', 'drink', NULL, NULL, 1, 1);
             INSERT INTO product_sightings (receipt_id, line, product_id, printed, quantity, unit, price, currency, seen_at, created_at) VALUES
                 ('r1', 0, 'cola', 'COLA 6x0,33L', 1, 'pcs', 3.96, 'EUR', 10, 1),
                 ('r1', 1, 'juice', 'SOK', 1.5, 'l', 3.0, 'EUR', 10, 1),
                 ('r2', 0, 'juice', 'SOK', 250, 'ml', 0.75, 'EUR', 20, 1);",
        )
        .unwrap();
        assert_eq!(one(&conn, "cola"), vec![(Basis::PerLitre, 2.0)]);
        assert_eq!(
            one(&conn, "juice"),
            vec![(Basis::PerLitre, 2.0), (Basis::PerLitre, 3.0)]
        );
    }

    /// Without a weight or a package it is priced per item, the price over how
    /// many were bought.
    #[test]
    fn without_a_size_it_is_per_item() {
        let conn = conn();
        setup(&conn);
        conn.execute_batch(
            "INSERT INTO products (id, store_id, name, category, created_at, updated_at) VALUES
                 ('lemonade', 's', 'LOOK LIMONADE ZERO 1', NULL, 1, 1);
             INSERT INTO product_sightings (receipt_id, line, product_id, printed, quantity, unit, price, currency, seen_at, created_at) VALUES
                 ('r1', 0, 'lemonade', 'LOOK LIMONADE ZERO 1', 3, 'pcs', 4.5, 'EUR', 10, 1),
                 ('r2', 0, 'lemonade', 'LOOK LIMONADE ZERO 1', NULL, NULL, 1.4, 'EUR', 20, 1);",
        )
        .unwrap();
        assert_eq!(
            one(&conn, "lemonade"),
            vec![(Basis::PerItem, 1.5), (Basis::PerItem, 1.4)]
        );
    }

    /// A reading that puts the count in the package's unit ("1 g" of a 200 g
    /// pudding) is priced by the line's package, or per item without one.
    #[test]
    fn a_count_read_as_grams_is_no_weight() {
        let conn = conn();
        setup(&conn);
        conn.execute_batch(
            "INSERT INTO products (id, store_id, name, category, created_at, updated_at) VALUES
                 ('pudding', 's', 'PUD.PROT.ČOKO.SPAR 200 g', 'food', 1, 1),
                 ('sauce', 's', 'UM.BBQ SPICY POD.345 g', 'food', 1, 1);
             INSERT INTO product_sightings (receipt_id, line, product_id, printed, quantity, unit, price, currency, seen_at, created_at,
                                            package_amount, package_unit, package_count) VALUES
                 ('r1', 0, 'pudding', 'PUD.PROT.ČOKO.SPAR 200 g', 2, 'g', 1.98, 'EUR', 10, 1, 200, 'g', 1),
                 ('r1', 1, 'sauce', 'UM.BBQ SPICY POD.345 g', 1, 'g', 3.19, 'EUR', 10, 1, NULL, NULL, NULL);",
        )
        .unwrap();
        assert_eq!(one(&conn, "pudding"), vec![(Basis::Per100g, 0.495)]);
        assert_eq!(one(&conn, "sauce"), vec![(Basis::PerItem, 3.19)]);
    }

    /// Linked, ignored, deleted and non-food products are left out, and so are
    /// lines on deleted receipts, in no plain currency or without a price.
    #[test]
    fn only_open_food_on_live_receipts_counts() {
        let conn = conn();
        setup(&conn);
        conn.execute_batch(
            "INSERT INTO products (id, store_id, name, category, ingredient_id, ignored_at, deleted_at, created_at, updated_at) VALUES
                 ('linked', 's', 'MLIJEKO', 'drink', 'milk', NULL, NULL, 1, 1),
                 ('bag', 's', 'VREĆICA', NULL, NULL, 5, NULL, 1, 1),
                 ('old', 's', 'STARO', 'food', NULL, NULL, 5, 1, 1),
                 ('soap', 's', 'SAPUN', 'hygiene', NULL, NULL, NULL, 1, 1),
                 ('bread', 's', 'KRUH', 'food', NULL, NULL, NULL, 1, 1),
                 ('never', 's', 'NIKAD', 'food', NULL, NULL, NULL, 1, 1);
             INSERT INTO product_sightings (receipt_id, line, product_id, printed, price, currency, seen_at, created_at) VALUES
                 ('r1', 0, 'linked', 'MLIJEKO', 1, 'EUR', 10, 1), ('r1', 1, 'bag', 'VREĆICA', 1, 'EUR', 10, 1),
                 ('r1', 2, 'old', 'STARO', 1, 'EUR', 10, 1), ('r1', 3, 'soap', 'SAPUN', 1, 'EUR', 10, 1),
                 ('r1', 4, 'bread', 'KRUH', 1.2, 'EUR', 10, 1), ('gone', 0, 'bread', 'KRUH', 9, 'EUR', 5, 1),
                 ('r2', 0, 'bread', 'KRUH', 9, 'EUR/kg', 20, 1), ('r2', 1, 'bread', 'KRUH', 0, 'EUR', 20, 1),
                 ('r2', 2, 'never', 'NIKAD', 1, 'C', 20, 1);",
        )
        .unwrap();
        let all = without_ingredient(&conn).unwrap();
        assert_eq!(
            all.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec!["bread"]
        );
        assert_eq!(all[0].store_name, "Shop");
        assert_eq!(
            all[0].prices,
            vec![LinePrice {
                receipt_id: "r1".into(),
                seen_at: 10,
                store_id: "s".into(),
                currency: "EUR".into(),
                basis: Basis::PerItem,
                value: 1.2,
            }]
        );
    }
}
