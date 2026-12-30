use rusqlite::{Connection, params};

use super::*;

/// Lidl and Konzum; ingredients Milk (barcode 3850108020151), Chicken
/// breast and Chicken thigh, Fish filet and Turkey filet.
fn conn() -> r2d2::PooledConnection<r2d2_sqlite::SqliteConnectionManager> {
    let conn = crate::db::init_memory().unwrap().get().unwrap();
    conn.execute_batch(
        "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('lidl', 'Lidl', 1, 1), ('konzum', 'Konzum', 1, 1);
         INSERT INTO ingredients (id, name, brand, barcode, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at) VALUES
            ('milk', 'Mlijeko', 'Dukat', '3850108020151', 1, 1, 1, 1, 1, 1),
            ('oat', 'Zobeni napitak', NULL, NULL, 1, 1, 1, 1, 1, 1),
            ('breast', 'Pileća prsa', NULL, NULL, 1, 1, 1, 1, 1, 1),
            ('thigh', 'Pileći batak', NULL, NULL, 1, 1, 1, 1, 1, 1),
            ('fish', 'Fish filet', NULL, NULL, 1, 1, 1, 1, 1, 1),
            ('turkey', 'Pureći filet', NULL, NULL, 1, 1, 1, 1, 1, 1),
            ('burrata', 'Burrata', NULL, NULL, 1, 1, 1, 1, 1, 1);",
    )
    .unwrap();
    conn
}

/// A product: (id, store, name, brand, barcode, category, ingredient).
fn product(
    conn: &Connection,
    id: &str,
    store: &str,
    name: &str,
    brand: Option<&str>,
    barcode: Option<&str>,
    category: Option<&str>,
    ingredient: Option<&str>,
) {
    conn.execute(
        "INSERT INTO products (id, store_id, name, brand, barcode, category, ingredient_id, link_source, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, CASE WHEN ?7 IS NULL THEN NULL ELSE 'manual' END, 1, 1)",
        params![id, store, name, brand, barcode, category, ingredient],
    )
    .unwrap();
}

fn ingredient_of(conn: &Connection, id: &str) -> (Option<String>, Option<String>, Option<String>) {
    conn.query_row(
        "SELECT ingredient_id, link_source, category FROM products WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .unwrap()
}

/// The open suggestions: (kind, target, value, origin, reason).
fn suggested(conn: &Connection) -> Vec<(String, String, String, String, String)> {
    conn.prepare(
        "SELECT kind, target_id, value_json, origin, coalesce(reason, '') FROM suggestions
          WHERE state = 'open' ORDER BY target_id, created_at",
    )
    .unwrap()
    .query_map([], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
    })
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

#[test]
fn the_same_barcode_at_another_store_links_with_its_category() {
    let conn = conn();
    product(
        &conn,
        "k-milk",
        "konzum",
        "DUKAT MLIJEKO 2.8%",
        Some("Dukat"),
        Some("3850108020151"),
        Some("drink"),
        Some("milk"),
    );
    product(
        &conn,
        "l-milk",
        "lidl",
        "MLIJEKO 1L",
        None,
        Some("3850108020151"),
        None,
        None,
    );
    product(
        &conn,
        "l-milk2",
        "lidl",
        "MLIJ. TR.",
        None,
        Some("3850108020151"),
        None,
        None,
    );
    // A non-food product is never this sweep's.
    product(
        &conn,
        "l-soap",
        "lidl",
        "SAPUN",
        None,
        Some("3850108020151"),
        Some("hygiene"),
        None,
    );

    let out = other_stores(&conn, Some("run"), 10).unwrap();
    assert_eq!((out.linked, out.suggested, out.conflicting), (2, 0, 0));
    assert_eq!(
        ingredient_of(&conn, "l-milk"),
        (
            Some("milk".into()),
            Some("auto".into()),
            Some("drink".into())
        ),
        "drink, as at Konzum, not food"
    );
    assert_eq!(
        ingredient_of(&conn, "l-soap"),
        (None, None, Some("hygiene".into()))
    );
    let fact: (String, String) = conn
        .query_row(
            "SELECT source, reference FROM product_facts WHERE product_id = 'l-milk' AND field = 'category'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(fact, ("auto".into(), "product k-milk".into()));
    assert!(suggested(&conn).is_empty());
}

#[test]
fn the_same_brand_and_name_is_suggested_and_different_ingredients_give_nothing() {
    let conn = conn();
    product(
        &conn,
        "k-batak",
        "konzum",
        "PILEĆI BATAK",
        Some("Pipo"),
        None,
        Some("food"),
        Some("thigh"),
    );
    product(
        &conn,
        "l-batak",
        "lidl",
        "Pileći  batak",
        Some("PIPO "),
        None,
        None,
        None,
    );
    // The same barcode as two different ingredients: nothing.
    product(
        &conn,
        "k-a",
        "konzum",
        "A",
        None,
        Some("400"),
        None,
        Some("breast"),
    );
    product(
        &conn,
        "k-b",
        "konzum",
        "B",
        None,
        Some("400"),
        None,
        Some("thigh"),
    );
    product(&conn, "l-ab", "lidl", "AB", None, Some("400"), None, None);
    // The same brand and name as two different ingredients: nothing.
    product(
        &conn,
        "k-c",
        "konzum",
        "PILETINA",
        Some("Pipo"),
        None,
        None,
        Some("breast"),
    );
    product(
        &conn,
        "lidl-c",
        "lidl",
        "PILETINA",
        Some("Pipo"),
        None,
        None,
        Some("thigh"),
    );
    conn.execute(
        "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('spar', 'Spar', 1, 1)",
        [],
    )
    .unwrap();
    product(
        &conn,
        "spar-c",
        "spar",
        "PILETINA",
        Some("Pipo"),
        None,
        None,
        None,
    );

    let out = other_stores(&conn, Some("run"), 10).unwrap();
    assert_eq!((out.linked, out.suggested), (0, 1));
    assert_eq!(out.conflicting, 2, "the barcode, and Spar's PILETINA");
    assert_eq!(
        suggested(&conn),
        [(
            "product.ingredient".into(),
            "l-batak".into(),
            r#"{"ingredientId":"thigh"}"#.into(),
            "rule".into(),
            "the same brand and name at Konzum (PILEĆI BATAK)".into()
        )]
    );
    assert_eq!(ingredient_of(&conn, "l-ab").0, None);
    assert_eq!(ingredient_of(&conn, "l-batak").0, None, "only suggested");
    let run: String = conn
        .query_row("SELECT run_id FROM suggestions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(run, "run");
    // Again: nothing new.
    assert_eq!(other_stores(&conn, None, 11).unwrap().suggested, 0);
}

#[test]
fn likeness_suggests_the_best_at_half_the_printed_words_or_more() {
    let conn = conn();
    product(&conn, "prsa", "lidl", "PILEĆA PRSA", None, None, None, None);
    // One shared word of three: below the threshold.
    product(
        &conn,
        "filet",
        "lidl",
        "SVINJSKI FILET XXL",
        None,
        None,
        Some("food"),
        None,
    );
    // "FILET" is half of it, and in two ingredients' names: tied.
    product(&conn, "mix", "lidl", "FILET MIX", None, None, None, None);
    // Half of it, but one word: the receipt page offers it, the sweep not.
    product(
        &conn,
        "batak",
        "lidl",
        "SVJEŽI BATAK",
        None,
        None,
        None,
        None,
    );
    // One word, and it is the ingredient's.
    product(&conn, "burrata", "lidl", "BURRATA", None, None, None, None);
    // A barcode is worth more than words.
    product(
        &conn,
        "code",
        "lidl",
        "UHT 2.8",
        None,
        Some("3850108020151"),
        None,
        None,
    );
    // Not food: never.
    product(
        &conn,
        "sapun",
        "lidl",
        "PILEĆA PRSA SAPUN",
        None,
        None,
        Some("hygiene"),
        None,
    );

    let out = likeness(&conn, Some("run"), 10).unwrap();
    assert_eq!((out.suggested, out.tied, out.one_word), (3, 1, 1));
    let got: Vec<(String, String, String)> = suggested(&conn)
        .into_iter()
        .map(|(_, target, value, origin, reason)| (target, value, format!("{origin}: {reason}")))
        .collect();
    assert_eq!(
        got,
        [
            (
                "burrata".into(),
                r#"{"ingredientId":"burrata"}"#.into(),
                "likeness: 1 of 1 printed words in Burrata".into()
            ),
            (
                "code".into(),
                r#"{"ingredientId":"milk"}"#.into(),
                "likeness: the same barcode as Mlijeko".into()
            ),
            (
                "prsa".into(),
                r#"{"ingredientId":"breast"}"#.into(),
                "likeness: 2 of 2 printed words in Pileća prsa".into()
            ),
        ]
    );
    let confidence: f64 = conn
        .query_row(
            "SELECT confidence FROM suggestions WHERE target_id = 'prsa'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(confidence, 1.0);
}

/// Receipt [id] of [total] [currency] on 2026-09-01, paid by card, unless
/// [cash].
fn receipt(conn: &Connection, id: &str, total: f64, currency: &str, cash: bool) {
    let reading = serde_json::json!({
        "merchant": "Lidl", "date": "2026-09-01", "total": total, "currency": currency,
        "payment_method": if cash { "cash" } else { "card" }, "items": [],
    });
    conn.execute(
        "INSERT INTO receipts (id, local_path, parsed, parsed_json, created_at, updated_at) VALUES (?1, '', 1, ?2, 1788220800000, 1)",
        params![id, reading.to_string()],
    )
    .unwrap();
}

/// An expense of [amount] [currency] posted at [date] (ms), noted [note].
fn expense(conn: &Connection, id: &str, amount: f64, currency: &str, date: i64, note: &str) {
    conn.execute(
        "INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, date, note, is_draft, created_at, updated_at)
         VALUES (?1, 'expense', ?2, ?3, ?2, 1.0, ?4, ?5, 0, 1, 1)",
        params![id, -amount, currency, date, note],
    )
    .unwrap();
}

const SEP_1: i64 = 1_788_220_800_000;
const DAY: i64 = 86_400_000;

fn missed_of(conn: &Connection, id: &str) -> Option<transactions::Missed> {
    let reading = crate::matching::reading(conn, id).unwrap().unwrap();
    transactions::missed(conn, id, &reading).unwrap()
}

fn miss(transaction: Option<&str>, reason: &str) -> Option<transactions::Missed> {
    Some(transactions::Missed {
        transaction_id: transaction.map(Into::into),
        reason: reason.into(),
    })
}

#[test]
fn a_missed_payment_says_which_test_it_failed() {
    let conn = conn();
    // Off by the amount: 40 cents more, the same day.
    receipt(&conn, "off", 12.50, "EUR", false);
    expense(
        &conn,
        "t-off",
        12.90,
        "EUR",
        SEP_1 + 10 * 3_600_000,
        "MESNICA",
    );
    assert_eq!(
        missed_of(&conn, "off"),
        miss(
            Some("t-off"),
            "2026-09-01 · MESNICA: 0.40 EUR more than the receipt"
        )
    );
    conn.execute("DELETE FROM transactions", []).unwrap();

    // Posted late: 8 days after.
    expense(&conn, "t-late", 12.50, "EUR", SEP_1 + 8 * DAY, "LIDL");
    assert_eq!(
        missed_of(&conn, "off"),
        miss(Some("t-late"), "2026-09-09 · LIDL: posted 8 days after")
    );
    conn.execute("DELETE FROM transactions", []).unwrap();

    // In another currency, at the day's rate.
    receipt(&conn, "usd", 10.00, "USD", false);
    conn.execute(
        "INSERT INTO fx_rates (code, base_code, rate_date, rate_to_base, updated_at) VALUES ('USD', 'EUR', '2026-08-31', 0.92, 1)",
        [],
    )
    .unwrap();
    expense(&conn, "t-eur", 9.20, "EUR", SEP_1 + DAY, "CARD 1234");
    assert_eq!(
        missed_of(&conn, "usd"),
        miss(Some("t-eur"), "2026-09-02 · CARD 1234: in EUR (9.20 EUR)")
    );

    // Paid in cash: not looked at.
    receipt(&conn, "cash", 9.20, "EUR", true);
    assert_eq!(missed_of(&conn, "cash"), None);
}

#[test]
fn no_missed_payment_is_suggested_when_none_is_clearly_nearest() {
    let conn = conn();
    receipt(&conn, "r", 20.00, "EUR", false);
    assert_eq!(
        missed_of(&conn, "r"),
        miss(None, "nothing near 20.00 EUR within ±30 days")
    );

    // Far off in amount, or further than 30 days: still nothing.
    expense(&conn, "t-far", 30.00, "EUR", SEP_1, "LIDL");
    expense(&conn, "t-old", 20.00, "EUR", SEP_1 - 31 * DAY, "LIDL");
    // Off in amount and late; the exact amount late, but another shop.
    expense(&conn, "t-both", 19.50, "EUR", SEP_1 + 10 * DAY, "LIDL");
    expense(&conn, "t-amazon", 20.00, "EUR", SEP_1 + 10 * DAY, "AMAZON");
    assert_eq!(missed_of(&conn, "r").unwrap().transaction_id, None);

    // The one that fits holds another receipt.
    receipt(&conn, "other", 20.00, "EUR", false);
    expense(&conn, "t-held", 20.00, "EUR", SEP_1 + 7 * DAY, "LIDL");
    conn.execute_batch(
        "UPDATE transactions SET receipt_id = 'other' WHERE id = 't-held';
         UPDATE receipts SET transaction_id = 't-held' WHERE id = 'other';",
    )
    .unwrap();
    assert_eq!(
        missed_of(&conn, "r"),
        miss(None, "the nearest, 2026-09-08 · LIDL, has another receipt")
    );

    // Two as near: 8 days either side.
    expense(&conn, "t-a", 20.00, "EUR", SEP_1 + 8 * DAY, "LIDL A");
    expense(&conn, "t-b", 20.00, "EUR", SEP_1 - 8 * DAY, "LIDL B");
    assert_eq!(
        missed_of(&conn, "r"),
        miss(
            None,
            "2026-08-24 · LIDL B and 2026-09-09 · LIDL A are as near"
        )
    );
}

#[test]
fn payments_suggests_the_nearest_and_keeps_why_for_the_rest() {
    let conn = conn();
    receipt(&conn, "late", 12.50, "EUR", false);
    expense(&conn, "t-late", 12.50, "EUR", SEP_1 + 8 * DAY, "LIDL");
    receipt(&conn, "none", 99.00, "EUR", false);
    receipt(&conn, "cash", 5.00, "EUR", true);
    let out = payments(&conn, Some("run"), 10).unwrap();
    assert_eq!((out.receipts, out.suggested), (2, 1));
    assert_eq!(
        out.unpaid,
        [Unpaid {
            receipt_id: "none".into(),
            reason: "nothing near 99.00 EUR within ±30 days".into()
        }]
    );
    assert_eq!(
        suggested(&conn),
        [(
            "receipt.transaction".into(),
            "late".into(),
            r#"{"transactionId":"t-late"}"#.into(),
            "rule".into(),
            "2026-09-09 · LIDL: posted 8 days after".into()
        )]
    );
}
