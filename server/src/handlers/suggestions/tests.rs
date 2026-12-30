use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use rusqlite::{Connection, params};
use serde_json::json;

use super::*;
use crate::matching::catalog;
use crate::receipt_ocr::{ParsedItem, ParsedReceipt};
use crate::suggestions::{New, suggest};
use maia_read::config::Config;

/// Lidl's receipt r1 with MLIJEKO 1L and DOMESTOS, both products the shop
/// knows (no category, no ingredient), the ingredient Milk and an expense
/// t1 with no receipt.
fn state() -> AppState {
    let state = AppState::new(Config::default(), db::init_memory().unwrap());
    let conn = state.db.get().unwrap();
    conn.execute_batch(
        "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('lidl', 'Lidl', 1, 1);
         INSERT INTO receipts (id, local_path, parsed, store_id, created_at, updated_at) VALUES ('r1', '', 1, 'lidl', 1, 1);
         INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at)
             VALUES ('milk', 'Milk', 1, 1, 1, 1, 1, 1);
         INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, date, note, is_draft, created_at, updated_at)
             VALUES ('t1', 'expense', 2.0, 'EUR', 2.0, 1.0, 1788220800000, 'LIDL', 0, 1, 1);",
    )
    .unwrap();
    let item = |name: &str| ParsedItem {
        name: name.into(),
        price: 1.0,
        currency: "EUR".into(),
        ..Default::default()
    };
    let r = ParsedReceipt {
        merchant: "Lidl".into(),
        date: "2026-09-01".into(),
        total: 2.0,
        currency: "EUR".into(),
        items: vec![item("MLIJEKO 1L"), item("DOMESTOS")],
        ..Default::default()
    };
    for i in &r.items {
        catalog::create(&conn, "lidl", i, Some("r1"), 4).unwrap();
    }
    conn.execute(
        "UPDATE receipts SET parsed_json = ?1 WHERE id = 'r1'",
        params![serde_json::to_string(&r).unwrap()],
    )
    .unwrap();
    catalog::sight(&conn, "r1", &r, 5).unwrap();
    drop(conn);
    state
}

fn product(conn: &Connection, name: &str) -> String {
    conn.query_row("SELECT id FROM products WHERE name = ?1", [name], |r| {
        r.get(0)
    })
    .unwrap()
}

fn one<T: rusqlite::types::FromSql>(conn: &Connection, sql: &str) -> T {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// Writes a suggestion and returns its id.
fn propose(
    state: &AppState,
    kind: &str,
    target: &str,
    value: &str,
    origin: &str,
) -> Option<String> {
    let conn = state.db.get().unwrap();
    suggest(
        &conn,
        &New {
            kind,
            target_id: target,
            value,
            origin,
            model: (origin == "model").then_some("m1"),
            reason: Some("because"),
            confidence: Some(0.8),
            ..Default::default()
        },
        10,
    )
    .unwrap()
}

fn status(e: ApiError) -> (StatusCode, String) {
    (e.0, e.1.0.message)
}

#[tokio::test]
async fn accepting_does_what_the_manual_route_does_for_each_kind() {
    let state = state();
    let conn = state.db.get().unwrap();
    let milk = product(&conn, "MLIJEKO 1L");
    let cleaner = product(&conn, "DOMESTOS");
    drop(conn);

    // A model's ingredient: linked as `ai`, every line priced, food.
    let id = propose(&state, "product.ingredient", &milk, "milk", "model").unwrap();
    let Json(body) = accept(State(state.clone()), Path(id.clone()), None)
        .await
        .unwrap();
    assert_eq!(body["priced"], 1);
    assert_eq!(body["suggestion"]["state"], "accepted");
    assert_eq!(body["suggestion"]["valueLabel"], "Milk");
    let conn = state.db.get().unwrap();
    let linked: (String, String, String) = conn
        .query_row(
            "SELECT ingredient_id, link_source, category FROM products WHERE id = ?1",
            [&milk],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(linked, ("milk".into(), "ai".into(), "food".into()));
    assert_eq!(
        one::<i64>(
            &conn,
            "SELECT count(*) FROM receipt_effects WHERE kind = 'price_recorded' AND source = 'ai'"
        ),
        1
    );
    let made: Vec<(String, String, Option<String>)> = conn
        .prepare("SELECT kind, actor_kind, actor FROM events WHERE suggestion_id = ?1 ORDER BY seq")
        .unwrap()
        .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let kinds: Vec<&str> = made.iter().map(|(k, _, _)| k.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "product.changed",
            "product.linked",
            "receipt.effect",
            "suggestion.accepted"
        ],
        "the category, the link, the line's price, then the decision"
    );
    assert!(
        made[..3]
            .iter()
            .all(|(_, a, m)| a == "model" && m.as_deref() == Some("m1")),
        "{made:?}"
    );
    assert_eq!(made[3].1, "user");
    drop(conn);

    // A rule's category and Open Food Facts' package: `auto` facts.
    let category = propose(&state, "product.category", &cleaner, "household", "rule").unwrap();
    let package = propose(
        &state,
        "product.package",
        &cleaner,
        "750ml",
        "openfoodfacts",
    )
    .unwrap();
    let _ = accept(State(state.clone()), Path(category), None)
        .await
        .unwrap();
    let Json(body) = accept(State(state.clone()), Path(package), None)
        .await
        .unwrap();
    assert!(body.get("priced").is_none());
    let conn = state.db.get().unwrap();
    let row = catalog::get(&conn, &cleaner).unwrap().unwrap();
    assert_eq!(
        (row.category.as_deref(), row.package.as_deref()),
        (Some("household"), Some("750 ml"))
    );
    let facts: Vec<(String, String)> = catalog::facts(&conn, &cleaner)
        .unwrap()
        .into_iter()
        .filter(|f| f.field != "name")
        .map(|f| (f.field, f.source))
        .collect();
    assert_eq!(facts.len(), 2, "{facts:?}");
    assert!(facts.iter().all(|(_, s)| s == "auto"), "{facts:?}");
    drop(conn);

    // A likeness's transaction: linked at both ends, an effect of the receipt.
    let id = propose(&state, "receipt.transaction", "r1", "t1", "likeness").unwrap();
    let Json(body) = accept(State(state.clone()), Path(id.clone()), None)
        .await
        .unwrap();
    assert_eq!(body["suggestion"]["targetLabel"], "Lidl");
    let conn = state.db.get().unwrap();
    assert_eq!(
        one::<String>(&conn, "SELECT transaction_id FROM receipts WHERE id = 'r1'"),
        "t1"
    );
    assert_eq!(
        one::<String>(&conn, "SELECT receipt_id FROM transactions WHERE id = 't1'"),
        "r1"
    );
    let effect: i64 = conn
        .query_row(
            "SELECT count(*) FROM events WHERE suggestion_id = ?1 AND kind = 'receipt.effect' AND actor_kind = 'rule'",
            [&id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(effect, 1);
}

#[tokio::test]
async fn a_rejected_one_is_kept_and_never_written_again() {
    let state = state();
    let conn = state.db.get().unwrap();
    let cleaner = product(&conn, "DOMESTOS");
    drop(conn);
    let id = propose(&state, "product.brand", &cleaner, "Unilever", "model").unwrap();
    assert_eq!(
        propose(&state, "product.brand", &cleaner, "Unilever", "rule"),
        None,
        "the same one is open"
    );
    let Json(body) = reject(State(state.clone()), Path(id.clone()))
        .await
        .unwrap();
    assert_eq!(body["suggestion"]["state"], "rejected");
    assert_eq!(
        propose(&state, "product.brand", &cleaner, " Unilever ", "model"),
        None,
        "rejected: not again"
    );
    assert!(propose(&state, "product.brand", &cleaner, "Domestos", "model").is_some());
    let conn = state.db.get().unwrap();
    assert_eq!(
        one::<Option<String>>(&conn, "SELECT brand FROM products WHERE name = 'DOMESTOS'"),
        None
    );
    assert_eq!(
        one::<String>(
            &conn,
            "SELECT actor_kind FROM events WHERE kind = 'suggestion.rejected'"
        ),
        "user"
    );
    drop(conn);
    for again in [
        reject(State(state.clone()), Path(id.clone())).await,
        accept(State(state.clone()), Path(id.clone()), None).await,
    ] {
        assert_eq!(status(again.unwrap_err()).0, StatusCode::CONFLICT);
    }
    assert_eq!(
        status(
            accept(State(state.clone()), Path("nope".into()), None)
                .await
                .unwrap_err()
        )
        .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn one_whose_target_is_done_or_gone_is_stale_and_cannot_be_accepted() {
    let state = state();
    let conn = state.db.get().unwrap();
    let milk = product(&conn, "MLIJEKO 1L");
    let cleaner = product(&conn, "DOMESTOS");
    drop(conn);
    let ingredient = propose(&state, "product.ingredient", &milk, "milk", "likeness").unwrap();
    let category = propose(&state, "product.category", &cleaner, "household", "model").unwrap();
    let gone = propose(&state, "product.brand", &cleaner, "Unilever", "model").unwrap();
    let conn = state.db.get().unwrap();
    // The user did it by hand meanwhile; the product went in a merge.
    catalog::link(&conn, &milk, "milk", "manual", 11).unwrap();
    catalog::set_fields(
        &conn,
        &cleaner,
        &catalog::Fields {
            category: Some(Some("hygiene".into())),
            ..Default::default()
        },
        "manual",
        None,
        11,
    )
    .unwrap();
    drop(conn);

    let (code, why) = status(
        accept(State(state.clone()), Path(ingredient.clone()), None)
            .await
            .unwrap_err(),
    );
    assert_eq!(
        (code, why.as_str()),
        (
            StatusCode::CONFLICT,
            "the suggestion is stale: the product has an ingredient"
        )
    );
    let conn = state.db.get().unwrap();
    assert_eq!(
        one::<String>(
            &conn,
            &format!("SELECT state FROM suggestions WHERE id = '{ingredient}'")
        ),
        "stale",
        "kept, though the accept was refused"
    );
    assert_eq!(
        one::<i64>(
            &conn,
            "SELECT count(*) FROM events WHERE suggestion_id IS NOT NULL"
        ),
        0
    );
    // Nor is one written for what is done.
    drop(conn);
    assert_eq!(
        propose(&state, "product.category", &cleaner, "food", "model"),
        None
    );

    // The list marks them first.
    state
        .db
        .get()
        .unwrap()
        .execute(
            "UPDATE products SET deleted_at = 12 WHERE id = ?1",
            [&cleaner],
        )
        .unwrap();
    let Json(page) = list(State(state.clone()), Query(Filter::default()))
        .await
        .unwrap();
    assert_eq!(page.total, 0, "nothing open");
    let Json(page) = list(
        State(state.clone()),
        Query(Filter {
            state: Some("stale".into()),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    let mut stale: Vec<String> = page.rows.into_iter().map(|s| s.id).collect();
    stale.sort();
    let mut expected = vec![ingredient, category, gone];
    expected.sort();
    assert_eq!(stale, expected);
}

#[tokio::test]
async fn a_value_the_manual_route_refuses_is_refused_and_stays_open() {
    let state = state();
    let conn = state.db.get().unwrap();
    let cleaner = product(&conn, "DOMESTOS");
    drop(conn);
    let id = propose(&state, "product.package", &cleaner, "a big one", "model").unwrap();
    let (code, _) = status(
        accept(State(state.clone()), Path(id.clone()), None)
            .await
            .unwrap_err(),
    );
    assert_eq!(code, StatusCode::BAD_REQUEST);
    // A new ingredient needs its nutrition: made with its form, not here.
    let new = propose(
        &state,
        "product.new_ingredient",
        &cleaner,
        "Bleach",
        "model",
    )
    .unwrap();
    let (code, why) = status(
        accept(State(state.clone()), Path(new), None)
            .await
            .unwrap_err(),
    );
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert!(why.contains("ingredient form"), "{why}");
    let conn = state.db.get().unwrap();
    assert_eq!(
        one::<i64>(
            &conn,
            "SELECT count(*) FROM suggestions WHERE state <> 'open'"
        ),
        0
    );
    assert_eq!(
        one::<i64>(
            &conn,
            "SELECT count(*) FROM events WHERE suggestion_id IS NOT NULL"
        ),
        0
    );
}

#[tokio::test]
async fn many_are_decided_each_on_its_own() {
    let state = state();
    let conn = state.db.get().unwrap();
    let milk = product(&conn, "MLIJEKO 1L");
    let cleaner = product(&conn, "DOMESTOS");
    drop(conn);
    let a = propose(&state, "product.ingredient", &milk, "milk", "model").unwrap();
    let b = propose(&state, "product.category", &cleaner, "household", "rule").unwrap();
    let c = propose(&state, "product.brand", &cleaner, "Unilever", "model").unwrap();
    let d = propose(&state, "product.barcode", &cleaner, "12AB", "openfoodfacts").unwrap();
    let _ = reject(State(state.clone()), Path(c.clone())).await.unwrap();

    let Json(out) = decide_many(
        State(state.clone()),
        Json(Decisions {
            accept: vec![a.clone(), c.clone(), d.clone()],
            reject: vec![b.clone(), "nope".into()],
        }),
    )
    .await
    .unwrap();
    assert_eq!(out["accepted"], json!([a]));
    assert_eq!(out["rejected"], json!([b]));
    assert_eq!(out["priced"], 1);
    let refused: Vec<(String, u64)> = out["refused"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["id"].as_str().unwrap().to_string(),
                r["status"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        refused,
        [(c, 409), (d, 400), ("nope".into(), 404)],
        "already rejected; not a barcode; no such one"
    );
}

#[tokio::test]
async fn the_list_filters_and_pages() {
    let state = state();
    let conn = state.db.get().unwrap();
    let milk = product(&conn, "MLIJEKO 1L");
    let cleaner = product(&conn, "DOMESTOS");
    drop(conn);
    propose(&state, "product.ingredient", &milk, "milk", "model").unwrap();
    propose(&state, "product.category", &cleaner, "household", "rule").unwrap();
    propose(&state, "product.brand", &cleaner, "Unilever", "model").unwrap();
    let page = |f: Filter| {
        let state = state.clone();
        async move { list(State(state), Query(f)).await.unwrap().0 }
    };
    let all = page(Filter::default()).await;
    assert_eq!(all.total, 3);
    assert_eq!(all.open["product.brand"], 1);
    assert!(all.kinds.contains(&"receipt.transaction".to_string()));
    let models = page(Filter {
        origin: Some("model".into()),
        ..Default::default()
    })
    .await;
    assert_eq!(models.total, 2);
    let brands = page(Filter {
        kind: Some("product.brand".into()),
        ..Default::default()
    })
    .await;
    assert_eq!(brands.rows[0].value, json!({ "value": "Unilever" }));
    assert_eq!(
        brands.rows[0].target_label.as_deref(),
        Some("DOMESTOS · Lidl")
    );
    assert_eq!(
        (brands.rows[0].model.as_deref(), brands.rows[0].confidence),
        (Some("m1"), Some(0.8))
    );
    let second = page(Filter {
        page: Some(2),
        per_page: Some(2),
        ..Default::default()
    })
    .await;
    assert_eq!((second.total, second.rows.len()), (3, 1));
}

/// Open Food Facts lookups are on until turned off, and stay as set.
#[tokio::test]
async fn the_open_food_facts_lookup_is_turned_off_and_on() {
    let state = state();
    let Json(now) = super::settings(State(state.clone())).await.unwrap();
    assert!(now.open_food_facts);
    super::set_settings(
        State(state.clone()),
        Json(super::Settings {
            open_food_facts: false,
        }),
    )
    .await
    .unwrap();
    let Json(now) = super::settings(State(state.clone())).await.unwrap();
    assert!(!now.open_food_facts);
}

/// The ingredient form makes the ingredient, then accepts the suggestion
/// with it: the product is linked (its line priced) under the suggestion.
#[tokio::test]
async fn a_new_ingredient_is_accepted_with_the_one_the_form_made() {
    let state = state();
    let conn = state.db.get().unwrap();
    let milk_product = product(&conn, "MLIJEKO 1L");
    conn.execute(
        "INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at)
         VALUES ('fresh-milk', 'Fresh milk', 64, 3.3, 4.7, 3.6, 1, 1)",
        [],
    )
    .unwrap();
    drop(conn);
    let id = propose(
        &state,
        "product.new_ingredient",
        &milk_product,
        "Fresh milk",
        "model",
    )
    .unwrap();
    let Json(body) = accept(
        State(state.clone()),
        Path(id.clone()),
        Some(Json(super::Made {
            ingredient_id: Some("fresh-milk".into()),
        })),
    )
    .await
    .unwrap();
    assert_eq!(body["priced"], 1, "{body}");
    let conn = state.db.get().unwrap();
    assert_eq!(
        one::<String>(
            &conn,
            &format!("SELECT ingredient_id FROM products WHERE id = '{milk_product}'")
        ),
        "fresh-milk"
    );
    assert_eq!(
        one::<String>(
            &conn,
            &format!("SELECT state FROM suggestions WHERE id = '{id}'")
        ),
        "accepted"
    );
    assert!(
        one::<i64>(
            &conn,
            &format!(
                "SELECT count(*) FROM events WHERE suggestion_id = '{id}' AND kind = 'product.linked'"
            )
        ) == 1
    );
}
