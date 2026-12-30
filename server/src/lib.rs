pub mod ai_setup;
pub mod auth;
pub mod cloud_budget;
/// Re-exported so the desktop app builds models with the same crate version.
pub use ai;
pub use maia_read::config;
pub mod db;
pub mod error;
pub mod events;
pub mod finance_scenarios;
pub mod fx;
pub mod handlers;
pub mod instruments;
pub mod logs;
pub mod mail_accounts;
pub mod matching;
pub mod met;
pub mod model_errors;
pub mod model_health;
pub mod notes_mirror;
pub mod notifier;
pub mod openapi;
pub mod openfoodfacts;
pub mod phone_backups;
pub use maia_read::pricing;
pub mod reading_queue;
pub mod reads;
pub mod receipt_checks;
pub mod receipt_completeness;
pub mod receipt_issues;
pub mod receipt_links;
pub mod receipt_merge;
pub mod receipt_normalize;
pub mod receipt_ocr;
pub mod receipt_readings;
pub mod scheduled_reading;
pub mod seed;
pub mod server;
pub mod statement_readings;
pub mod statements;
pub mod suggestions;
pub mod trades;
pub mod workflows;

pub use config::Config;
pub use server::{AppState, create_router, start_server};

/// A test's scratch folder, `maia-test-<tag>-…` under the temp dir, removed
/// when it is dropped: also when the test fails.
#[cfg(test)]
pub(crate) struct Scratch(tempfile::TempDir);

#[cfg(test)]
impl Scratch {
    pub(crate) fn new(tag: &str) -> Self {
        Self(
            tempfile::Builder::new()
                .prefix(&format!("maia-test-{tag}-"))
                .tempdir()
                .unwrap(),
        )
    }
}

#[cfg(test)]
impl std::ops::Deref for Scratch {
    type Target = std::path::Path;
    fn deref(&self) -> &std::path::Path {
        self.0.path()
    }
}

#[cfg(test)]
impl AsRef<std::path::Path> for Scratch {
    fn as_ref(&self) -> &std::path::Path {
        self.0.path()
    }
}

#[cfg(test)]
mod tests {
    use super::server::start_test_server;

    #[tokio::test]
    async fn health_returns_ok() {
        let (port, handle) = start_test_server().await;
        let url = format!("http://127.0.0.1:{port}/health");
        let resp = reqwest::get(&url).await.expect("health request");
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.expect("json");
        assert_eq!(body["status"], "ok");
        handle.abort();
    }

    #[tokio::test]
    async fn auth_bearer_rejected_and_accepted() {
        let (port, handle) = start_test_server().await;
        let base = format!("http://127.0.0.1:{port}");
        let client = reqwest::Client::new();

        let resp = client
            .get(format!("{base}/protected"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 401);
        let body: serde_json::Value = resp.json().await.unwrap();
        assert!(body["message"].as_str().unwrap().contains("Missing"));

        let resp = client
            .get(format!("{base}/protected"))
            .header("Authorization", "Bearer wrong-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 401);

        let resp = client
            .get(format!("{base}/protected"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);

        let resp = client.get(format!("{base}/health")).send().await.unwrap();
        assert_eq!(resp.status(), 200);

        handle.abort();
    }

    #[tokio::test]
    async fn agenda_is_authed_and_reports_overdue_tasks() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            let now = crate::db::server_time_ms();
            conn.execute(
                "INSERT INTO tasks (id, date, title, done, carry_over, sort_order, due_date, due_time_minutes, created_at) \
                 VALUES ('a1', ?1, 'Overdue thing', 0, 1, 0, ?1, 0, 0)",
                [now - 24 * 60 * 60 * 1000],
            )
            .unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool).await;
        let base = format!("http://127.0.0.1:{port}");
        let client = reqwest::Client::new();

        // Same Bearer auth as every other route -- no key, no access.
        let resp = client.get(format!("{base}/agenda")).send().await.unwrap();
        assert_eq!(resp.status(), 401);

        let resp = client
            .get(format!("{base}/agenda"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(body["overdue"].as_array().unwrap().len(), 1);
        assert_eq!(body["overdue"][0]["id"], "a1");
        assert!(body["dueToday"].as_array().unwrap().is_empty());
        assert!(body["events"].as_array().unwrap().is_empty());
        assert!(body["nextEvent"].is_null());
        assert_eq!(
            body["waiting"],
            serde_json::json!({"receiptsToCheck": 0, "receiptsFailed": 0, "statements": 0, "suggestions": 0})
        );

        handle.abort();
    }

    #[tokio::test]
    async fn cors_headers_present() {
        let (port, handle) = start_test_server().await;
        let url = format!("http://127.0.0.1:{port}/health");
        let client = reqwest::Client::new();
        let resp = client
            .get(&url)
            .header("Origin", "http://tauri.localhost")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        handle.abort();
    }

    #[tokio::test]
    async fn pull_exercises_since_filtering() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at) VALUES ('e1','Squat','weightlifting',1000,1000)", []).unwrap();
            conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at) VALUES ('e2','Bench','weightlifting',2000,2000)", []).unwrap();
            conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at, deleted_at) VALUES ('e3','Dead','weightlifting',3000,3000,3500)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool).await;
        let client = reqwest::Client::new();
        let base = format!("http://127.0.0.1:{port}");

        let resp = client
            .get(format!("{base}/exercises?since=0"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.unwrap();
        assert!(body["server_time"].is_number());
        assert_eq!(body["items"].as_array().unwrap().len(), 2);
        assert_eq!(body["deleted"].as_array().unwrap().len(), 1);
        assert!(
            body["deleted"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "e3")
        );

        let resp = client
            .get(format!("{base}/exercises?since=5000"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(body["items"].as_array().unwrap().len(), 0);
        assert_eq!(body["deleted"].as_array().unwrap().len(), 0);

        let resp = client
            .get(format!("{base}/exercises"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 401);

        handle.abort();
    }

    #[tokio::test]
    async fn pull_ingredients_nested() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO stores (id, name, created_at, updated_at) VALUES ('s1','Carrefour',1000,1000)", []).unwrap();
            conn.execute("INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at) VALUES ('i1','Oats',100,10,20,5,1000,1000)", []).unwrap();
            conn.execute("INSERT INTO ingredient_pictures (id, ingredient_id, image_path, sort_order, created_at, updated_at) VALUES ('p1','i1','/tmp/a.jpg',0,1000,1000)", []).unwrap();
            conn.execute("INSERT INTO ingredient_prices (id, ingredient_id, store_id, price, currency_code, recorded_at, created_at, updated_at) VALUES ('pr1','i1','s1',2.4,'EUR',1000,1000,1000)", []).unwrap();
            conn.execute("INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at) VALUES ('i2','Oats raw',400,13,60,7,1000,1000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool).await;
        let client = reqwest::Client::new();
        let resp = client
            .get(format!("http://127.0.0.1:{port}/ingredients?since=0"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(body["items"].as_array().unwrap().len(), 2);
        assert_eq!(body["stores"].as_array().unwrap().len(), 1);
        let ing = &body["items"][0];
        assert_eq!(ing["pictures"].as_array().unwrap().len(), 1);
        assert_eq!(ing["prices"].as_array().unwrap().len(), 1);
        assert_eq!(ing["pictures"][0]["imagePath"], "/tmp/a.jpg");
        // An ingredient is a leaf again: it carries its own nutrition and no
        // recipe. Composition lives on foods.
        assert!(ing.get("components").is_none());
        handle.abort();
    }

    #[tokio::test]
    async fn a_line_gets_its_product_through_the_receipt_routes() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute_batch(
                r#"INSERT INTO stores (id, name, created_at, updated_at) VALUES ('lidl', 'Lidl', 1, 1);
                INSERT INTO receipts (id, local_path, parsed, store_id, confirmed_at, created_at, updated_at, parsed_json)
                VALUES ('r1', '', 1, 'lidl', 5, 1, 1, '{"merchant":"Lidl","date":"2026-12-10","total":3,"currency":"EUR","items":[
                  {"name":"JOGURT 150G","price":1,"currency":"EUR"},{"name":"KRUH","price":2,"currency":"EUR"}]}');"#,
            )
            .unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool).await;
        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{port}/receipt-pictures/r1/lines");
        let auth = ("Authorization", "Bearer test-key");
        let line = |page: &serde_json::Value, i: usize| page["lines"][i].clone();

        // Created on a confirmed receipt: products are not locked by confirming.
        let resp = client
            .post(format!("{url}/0/product"))
            .header(auth.0, auth.1)
            .json(&serde_json::json!({ "name": "Yogurt 150g", "category": "food" }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let page: serde_json::Value = resp.json().await.unwrap();
        let yogurt = line(&page, 0)["product"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(line(&page, 0)["product"]["name"], "Yogurt 150g");
        assert!(line(&page, 1)["product"].is_null());

        let resp = client
            .put(format!("{url}/1/product"))
            .header(auth.0, auth.1)
            .json(&serde_json::json!({ "productId": yogurt }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let page: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(line(&page, 1)["product"]["id"], yogurt.as_str());

        let resp = client
            .delete(format!("{url}/1/product"))
            .header(auth.0, auth.1)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let page: serde_json::Value = resp.json().await.unwrap();
        assert!(line(&page, 1)["product"].is_null());
        assert_eq!(
            line(&page, 1)["productCandidates"].as_array().map(Vec::len),
            Some(0),
            "no word in common"
        );

        let resp = client
            .post(format!("{url}/1/product"))
            .header(auth.0, auth.1)
            .json(&serde_json::json!({ "name": " ", "category": "food" }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 400);
        handle.abort();
    }

    #[tokio::test]
    async fn catalog_and_item_routes() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at) VALUES ('e1','Squat','weightlifting',1000,1000)", []).unwrap();
            conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at, deleted_at) VALUES ('e9','Gone','weightlifting',1000,1000,2000)", []).unwrap();
            conn.execute("INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, barcode, created_at, updated_at) VALUES ('i1','Oats',100,10,20,5,'123',1000,1000)", []).unwrap();
            conn.execute("INSERT INTO stores (id, name, created_at, updated_at) VALUES ('s1','Carrefour',1000,1000)", []).unwrap();
            conn.execute("INSERT INTO ingredient_pictures (id, ingredient_id, image_path, sort_order, created_at, updated_at) VALUES ('p1','i1','/tmp/a.jpg',0,1000,1000)", []).unwrap();
            conn.execute("INSERT INTO ingredient_prices (id, ingredient_id, store_id, price, currency_code, recorded_at, created_at, updated_at) VALUES ('pr1','i1','s1',2.4,'EUR',1000,1000,1000)", []).unwrap();
            conn.execute("INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at) VALUES ('i2','Oats raw',400,13,60,7,1000,1000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool).await;
        let client = reqwest::Client::new();
        let base = format!("http://127.0.0.1:{port}");
        let auth = ("Authorization", "Bearer test-key");

        let resp = client
            .get(format!("{base}/exercises/catalog"))
            .header(auth.0, auth.1)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.unwrap();
        let items = body["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], "e1");
        assert_eq!(items[0]["name"], "Squat");
        assert!(items[0].get("exerciseType").is_none());
        assert_eq!(
            items[0].get("has_image").and_then(|v| v.as_bool()),
            Some(false)
        );

        let resp = client
            .get(format!("{base}/ingredients/catalog"))
            .header(auth.0, auth.1)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.unwrap();
        let items = body["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["barcode"], "123");
        assert!(items[0].get("pictures").is_none());
        assert!(items[0].get("prices").is_none());

        let resp = client
            .get(format!("{base}/exercises/item/e1"))
            .header(auth.0, auth.1)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(body["name"], "Squat");
        assert!(body.get("hasImage").is_some());

        let resp = client
            .get(format!("{base}/exercises/item/e9"))
            .header(auth.0, auth.1)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 404);
        let resp = client
            .get(format!("{base}/exercises/item/missing"))
            .header(auth.0, auth.1)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 404);

        let resp = client
            .get(format!("{base}/ingredients/item/i1"))
            .header(auth.0, auth.1)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(body["barcode"], "123");
        assert_eq!(body["pictures"].as_array().unwrap().len(), 1);
        assert!(body.get("prices").is_none());
        assert!(body.get("stores").is_none());
        // Selective import carries nutrition only. Composition belongs to foods,
        // so it is not part of an ingredient payload at all.
        assert!(body.get("components").is_none());

        let resp = client
            .get(format!("{base}/ingredients/item/missing"))
            .header(auth.0, auth.1)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 404);

        let resp = client
            .get(format!("{base}/exercises/catalog"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 401);

        handle.abort();
    }

    #[tokio::test]
    async fn pull_fx_rates_filtered() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO fx_rates (code, base_code, rate_date, rate_to_base, updated_at) VALUES ('EUR','USD','2026-09-08',0.92,1000)", []).unwrap();
            conn.execute("INSERT INTO fx_rates (code, base_code, rate_date, rate_to_base, updated_at) VALUES ('GBP','USD','2026-09-08',0.78,2000)", []).unwrap();
            conn.execute("INSERT INTO fx_rates (code, base_code, rate_date, rate_to_base, updated_at) VALUES ('EUR','USD','2026-09-09',0.93,3000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool).await;
        let client = reqwest::Client::new();
        let resp = client
            .get(format!(
                "http://127.0.0.1:{port}/fx-rates?base=USD&date=2026-09-08&since=0"
            ))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(body["items"].as_array().unwrap().len(), 2);

        let resp = client
            .get(format!(
                "http://127.0.0.1:{port}/fx-rates?base=USD&date=2026-09-08&since=1500"
            ))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(body["items"].as_array().unwrap().len(), 1);
        assert_eq!(body["items"][0]["code"], "GBP");
        handle.abort();
    }

    #[tokio::test]
    async fn lookup_local_hit_and_invalid() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, barcode, created_at, updated_at) VALUES ('i1','Oats',100,10,20,5,'3017620422003',1000,1000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool).await;
        let client = reqwest::Client::new();
        let base = format!("http://127.0.0.1:{port}");

        let resp = client
            .get(format!("{base}/ingredients/lookup?barcode=3017620422003"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(body["source"], "local");
        assert_eq!(body["ingredient"]["barcode"], "3017620422003");
        assert_eq!(
            body["openfoodUrl"],
            "https://world.openfoodfacts.org/product/3017620422003"
        );

        let resp = client
            .get(format!("{base}/ingredients/lookup?barcode=abc"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 400);

        let resp = client
            .get(format!("{base}/ingredients/lookup?barcode=3017620422003"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 401);

        handle.abort();
    }

    #[tokio::test]
    async fn push_ingredient_idempotent() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO stores (id, name, created_at, updated_at) VALUES ('s1','Carrefour',1000,1000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{port}/ingredients");
        let payload = serde_json::json!({
            "id": "i1",
            "name": "Oats",
            "caloriesPer100g": 100.0,
            "proteinPer100g": 10.0,
            "carbsPer100g": 20.0,
            "fatPer100g": 5.0,
            "isArchived": false,
            "createdAt": 1000,
            "pictures": [{"id":"p1","ingredientId":"i1","imagePath":"/tmp/a.jpg","sortOrder":0,"createdAt":1000}],
            "prices": [{"id":"pr1","ingredientId":"i1","storeId":"s1","price":2.4,"currencyCode":"EUR","recordedAt":1000}]
        });
        let resp = client
            .post(&url)
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let resp2 = client
            .post(&url)
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp2.status(), 200);
        {
            let conn = pool.get().unwrap();
            let count: i64 = conn
                .query_row("SELECT count(*) FROM ingredients WHERE id='i1'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(count, 1);
            let count_p: i64 = conn
                .query_row(
                    "SELECT count(*) FROM ingredient_pictures WHERE id='p1'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(count_p, 1);
            // The same ingredient again changes nothing, so it is one event.
            let events: Vec<(String, String)> = conn
                .prepare("SELECT kind, actor_kind || ' ' || json_extract(data_json, '$.from') FROM events WHERE subject_id = 'i1'")
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            assert_eq!(events, [("ingredient.created".into(), "user phone".into())]);
        }
        let mut renamed = payload.clone();
        renamed["name"] = "Rolled oats".into();
        renamed["deleted"] = serde_json::json!(["i1"]);
        let resp = client
            .post(&url)
            .header("Authorization", "Bearer test-key")
            .json(&renamed)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        {
            let conn = pool.get().unwrap();
            let events: Vec<(String, Option<String>)> = conn
                .prepare(
                    "SELECT kind, json_extract(after_json, '$.name') FROM events
                      WHERE subject_id = 'i1' ORDER BY seq",
                )
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            assert_eq!(
                events,
                [
                    ("ingredient.created".into(), Some("Oats".into())),
                    ("ingredient.changed".into(), Some("Rolled oats".into())),
                    ("ingredient.deleted".into(), Some("Rolled oats".into())),
                ]
            );
        }
        handle.abort();
    }

    #[tokio::test]
    async fn push_ingredient_keeps_deleted_and_receipt_prices() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute_batch(
                "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('s1','Lidl',1,1);
                 INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at) VALUES ('i1','Oats',1,1,1,1,1,1);
                 INSERT INTO ingredient_prices (id, ingredient_id, store_id, price, currency_code, recorded_at, created_at, updated_at, deleted_at) VALUES ('gone','i1','s1',1.0,'EUR',1,1,1,5);
                 INSERT INTO ingredient_prices (id, ingredient_id, store_id, price, currency_code, recorded_at, created_at, updated_at) VALUES ('rcpt','i1','s1',2.0,'EUR',2,2,2);
                 INSERT INTO receipts (id, local_path, created_at, updated_at) VALUES ('r1','',1,1);
                 INSERT INTO receipt_line_matches (receipt_id, line, printed, ingredient_id, ingredient_price_id, source, created_at) VALUES ('r1',0,'oats','i1','rcpt','manual',1);",
            )
            .unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let price = |id: &str, p: f64, at: i64| serde_json::json!({"id": id, "ingredientId": "i1", "storeId": "s1", "price": p, "currencyCode": "EUR", "recordedAt": at});
        let payload = serde_json::json!({
            "id": "i1", "name": "Oats", "caloriesPer100g": 1.0, "proteinPer100g": 1.0, "carbsPer100g": 1.0, "fatPer100g": 1.0,
            "isArchived": false, "createdAt": 1, "pictures": [],
            "prices": [price("gone", 9.0, 1), price("rcpt", 9.0, 2), price("new", 3.0, 3), price("clash", 9.0, 2)]
        });
        let resp = reqwest::Client::new()
            .post(format!("http://127.0.0.1:{port}/ingredients"))
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let conn = pool.get().unwrap();
        let row = |id: &str| -> (f64, Option<i64>) {
            conn.query_row(
                "SELECT price, deleted_at FROM ingredient_prices WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!(row("gone"), (1.0, Some(5)), "a deleted price stays deleted");
        assert_eq!(
            row("rcpt"),
            (2.0, None),
            "a receipt's price is not overwritten"
        );
        assert_eq!(row("new"), (3.0, None), "a new price is added");
        let clash: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM ingredient_prices WHERE id = 'clash'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            clash, 0,
            "a second price at the same store and moment is skipped"
        );
        handle.abort();
    }

    #[tokio::test]
    async fn match_receipt_item_creates_a_price_and_upserts_the_store_by_name() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at) VALUES ('i1','Oats',100,10,20,5,1000,1000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{port}/ingredient-prices/match");

        let payload = serde_json::json!({
            "ingredientId": "i1",
            "merchant": "Carrefour",
            "price": 2.4,
            "currencyCode": "EUR",
            "packageGrams": 500.0,
            "recordedAt": 1_700_000_000_000i64,
            "sourceUrl": "https://example.com/oats",
        });
        let resp = client
            .post(&url)
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);

        let conn = pool.get().unwrap();
        let (store_id, store_name): (String, String) = conn
            .query_row(
                "SELECT id, name FROM stores WHERE name = 'Carrefour'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            store_name, "Carrefour",
            "the store must be named after the merchant, not its id"
        );

        let (price, package_grams, source_url): (f64, Option<f64>, Option<String>) = conn
            .query_row(
                "SELECT price, package_grams, source_url FROM ingredient_prices WHERE ingredient_id='i1' AND store_id=?1",
                rusqlite::params![store_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(price, 2.4);
        assert_eq!(package_grams, Some(500.0));
        assert_eq!(source_url, Some("https://example.com/oats".to_string()));
        handle.abort();
    }

    #[tokio::test]
    async fn match_receipt_item_on_the_same_day_overwrites_not_duplicates() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at) VALUES ('i1','Oats',100,10,20,5,1000,1000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{port}/ingredient-prices/match");

        let first = serde_json::json!({
            "ingredientId": "i1", "merchant": "Carrefour", "price": 2.4,
            "currencyCode": "EUR", "recordedAt": 1_700_000_000_000i64,
        });
        client
            .post(&url)
            .header("Authorization", "Bearer test-key")
            .json(&first)
            .send()
            .await
            .unwrap();

        // Same ingredient, same merchant (different case), same day: overwrites.
        let second = serde_json::json!({
            "ingredientId": "i1", "merchant": "CARREFOUR", "price": 3.1,
            "currencyCode": "EUR", "recordedAt": 1_700_000_000_000i64,
        });
        let resp = client
            .post(&url)
            .header("Authorization", "Bearer test-key")
            .json(&second)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);

        let conn = pool.get().unwrap();
        let store_count: i64 = conn
            .query_row("SELECT count(*) FROM stores", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            store_count, 1,
            "a case-only difference must match the existing store, not create a second one"
        );
        let price_count: i64 = conn
            .query_row("SELECT count(*) FROM ingredient_prices", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            price_count, 1,
            "re-matching the same day must overwrite, not duplicate"
        );
        let price: f64 = conn
            .query_row("SELECT price FROM ingredient_prices", [], |r| r.get(0))
            .unwrap();
        assert_eq!(price, 3.1);
        handle.abort();
    }

    #[tokio::test]
    async fn match_receipt_item_rejects_an_unknown_ingredient() {
        let pool = crate::db::init_memory().unwrap();
        let (port, handle) = crate::server::start_test_server_with_db(pool).await;
        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{port}/ingredient-prices/match");
        let payload = serde_json::json!({
            "ingredientId": "nope", "merchant": "Carrefour", "price": 2.4,
            "currencyCode": "EUR", "recordedAt": 1_700_000_000_000i64,
        });
        let resp = client
            .post(&url)
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 404);
        handle.abort();
    }

    #[tokio::test]
    async fn push_foods_idempotent_and_replaces_composition() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            // Composition parts must already exist: food_ingredients has a real
            // FK and push unwraps, so an unknown part is skipped rather than
            // aborting the whole request.
            conn.execute("INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at) VALUES ('i2','Oats raw',400,13,60,7,1000,1000)", []).unwrap();
            conn.execute("INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at) VALUES ('i3','Honey',300,0,80,0,1000,1000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{port}/foods");
        let payload = serde_json::json!({
            "items": [{
                "id": "f1",
                "name": "Granola",
                "createdAt": 1000,
                "archivedAt": serde_json::Value::Null,
                "cookedWeight": 75.0,
                "components": [
                    {"ingredientId": "i2", "amount": 80.0},
                    {"ingredientId": "i3", "amount": 20.0}
                ]
            }]
        });
        let resp = client
            .post(&url)
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        // Re-pushing must not duplicate the food or its composition.
        let resp2 = client
            .post(&url)
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp2.status(), 200);
        {
            let conn = pool.get().unwrap();
            let count: i64 = conn
                .query_row("SELECT count(*) FROM foods WHERE id='f1'", [], |r| r.get(0))
                .unwrap();
            assert_eq!(count, 1);
            let count_c: i64 = conn
                .query_row(
                    "SELECT count(*) FROM food_ingredients WHERE food_id='f1'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(count_c, 2);
            let cooked: Option<f64> = conn
                .query_row("SELECT cooked_weight FROM foods WHERE id='f1'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(cooked, Some(75.0));
            // The same ingredient twice in one food is impossible by schema,
            // not merely rejected by the server.
            let dup: i64 = conn.query_row("SELECT count(*) FROM (SELECT ingredient_id FROM food_ingredients WHERE food_id='f1' GROUP BY ingredient_id HAVING count(*)>1)", [], |r| r.get(0)).unwrap();
            assert_eq!(dup, 0);
        }

        // Replace semantics: pushing a shorter composition drops the missing
        // part instead of accumulating a union of both versions. This push
        // omits cookedWeight (as an older client would), so the stored value
        // must survive instead of being cleared.
        let trimmed = serde_json::json!({
            "items": [{
                "id": "f1", "name": "Granola", "createdAt": 1000,
                "components": [{"ingredientId": "i2", "amount": 150.0}]
            }]
        });
        let resp = client
            .post(&url)
            .header("Authorization", "Bearer test-key")
            .json(&trimmed)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        {
            let conn = pool.get().unwrap();
            let rows: Vec<(String, f64)> = conn
                .prepare("SELECT ingredient_id, amount FROM food_ingredients WHERE food_id='f1' AND deleted_at IS NULL")
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            assert_eq!(rows, vec![("i2".to_string(), 150.0)]);
            let cooked: Option<f64> = conn
                .query_row("SELECT cooked_weight FROM foods WHERE id='f1'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(
                cooked,
                Some(75.0),
                "an omitted cookedWeight must not clear it"
            );
        }

        // A part whose ingredient this server has never seen is skipped without
        // failing the whole push — and it leaves the food with no composition
        // rather than a partial one.
        let unknown = serde_json::json!({
            "items": [{
                "id": "f1", "name": "Granola", "createdAt": 1000,
                "components": [{"ingredientId": "never-pushed", "amount": 10.0}]
            }]
        });
        let resp = client
            .post(&url)
            .header("Authorization", "Bearer test-key")
            .json(&unknown)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        {
            let conn = pool.get().unwrap();
            let count_c: i64 = conn.query_row("SELECT count(*) FROM food_ingredients WHERE food_id='f1' AND deleted_at IS NULL", [], |r| r.get(0)).unwrap();
            assert_eq!(count_c, 0);
        }
        handle.abort();
    }

    #[tokio::test]
    async fn pull_foods_nests_composition_without_nutrition() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at) VALUES ('i2','Oats raw',400,13,60,7,1000,1000)", []).unwrap();
            conn.execute("INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at) VALUES ('i3','Honey',300,0,80,0,1000,1000)", []).unwrap();
            conn.execute("INSERT INTO foods (id, name, created_at, updated_at, cooked_weight) VALUES ('f1','Granola',1000,1000,75.0)", []).unwrap();
            conn.execute("INSERT INTO food_ingredients (food_id, ingredient_id, amount, updated_at) VALUES ('f1','i3',20,1000)", []).unwrap();
            conn.execute("INSERT INTO food_ingredients (food_id, ingredient_id, amount, updated_at) VALUES ('f1','i2',80,1000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool).await;
        let client = reqwest::Client::new();
        let resp = client
            .get(format!("http://127.0.0.1:{port}/foods?since=0"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.unwrap();
        let items = body["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["name"], "Granola");
        assert_eq!(items[0]["cookedWeight"], 75.0);
        // Components come back nested, ordered by ingredient name.
        let components = items[0]["components"].as_array().unwrap();
        assert_eq!(components.len(), 2);
        assert_eq!(components[0]["ingredientId"], "i3"); // Honey
        assert_eq!(components[0]["amount"], 20.0);
        assert_eq!(components[1]["ingredientId"], "i2"); // Oats raw
        assert_eq!(components[1]["amount"], 80.0);
        // A food carries no nutrition of its own: it is always resolved from the
        // ingredient rows, so the server must not store or send a stale copy.
        assert!(items[0].get("caloriesPer100g").is_none());
        handle.abort();
    }

    #[tokio::test]
    async fn push_urls_upserts_and_tombstones() {
        let pool = crate::db::init_memory().unwrap();
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{port}/urls");

        let payload = serde_json::json!({
            "urls": [{
                "id": "u1", "title": "Example", "url": "https://example.com",
                "source": "rss", "tags": "[\"a\"]", "isNew": true, "createdAt": 1000
            }]
        });
        let resp = client
            .post(&url)
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);

        // Re-posting the same id must update, not duplicate.
        let update = serde_json::json!({
            "urls": [{
                "id": "u1", "title": "Renamed", "url": "https://example.com",
                "source": "rss", "tags": "[]", "isNew": false, "createdAt": 1000
            }]
        });
        assert_eq!(
            client
                .post(&url)
                .header("Authorization", "Bearer test-key")
                .json(&update)
                .send()
                .await
                .unwrap()
                .status(),
            200
        );

        {
            let conn = pool.get().unwrap();
            let (count, title, is_new): (i64, String, i64) = conn
                .query_row(
                    "SELECT count(*), title, is_new FROM urls WHERE id='u1'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            assert_eq!(count, 1, "re-pushing must not duplicate the row");
            assert_eq!(title, "Renamed", "the second push should win");
            assert_eq!(
                is_new, 0,
                "isNew must be updatable, since the app marks read"
            );
        }

        // A delete is a tombstone, not a hard delete: other clients filter on
        // deleted_at, so removing the row outright would strand them.
        let del = serde_json::json!({ "urls": [], "deleted": ["u1"] });
        assert_eq!(
            client
                .post(&url)
                .header("Authorization", "Bearer test-key")
                .json(&del)
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
        {
            let conn = pool.get().unwrap();
            let (rows, tombstoned): (i64, i64) = conn
                .query_row(
                    "SELECT count(*), count(deleted_at) FROM urls WHERE id='u1'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(rows, 1, "the row must survive as a tombstone");
            assert_eq!(tombstoned, 1);
        }
        handle.abort();
    }

    #[tokio::test]
    async fn push_urls_requires_auth() {
        let pool = crate::db::init_memory().unwrap();
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let resp = client
            .post(format!("http://127.0.0.1:{port}/urls"))
            .json(&serde_json::json!({ "urls": [] }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 401);
        handle.abort();
    }

    #[tokio::test]
    async fn push_stores_keeps_the_human_name() {
        let pool = crate::db::init_memory().unwrap();
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{port}/stores");

        let payload = serde_json::json!({
            "stores": [{ "id": "s1", "name": "Carrefour", "createdAt": 1000 }]
        });
        assert_eq!(
            client
                .post(&url)
                .header("Authorization", "Bearer test-key")
                .json(&payload)
                .send()
                .await
                .unwrap()
                .status(),
            200
        );

        let conn = pool.get().unwrap();
        // An ingredient price referencing this store must not be able to
        // rename it to its own id, which is what the auto-create path does.
        conn.execute("UPDATE stores SET name = id WHERE id='s1'", [])
            .unwrap();
        drop(conn);

        let again = serde_json::json!({ "stores": [{ "id": "s1", "name": "Carrefour", "createdAt": 1000 }] });
        assert_eq!(
            client
                .post(&url)
                .header("Authorization", "Bearer test-key")
                .json(&again)
                .send()
                .await
                .unwrap()
                .status(),
            200
        );

        let conn = pool.get().unwrap();
        let name: String = conn
            .query_row("SELECT name FROM stores WHERE id='s1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(name, "Carrefour", "pushing must restore the real name");
        handle.abort();
    }

    /// The receipt's page over HTTP: a read receipt is matched to its store and
    /// its card payment, the page lists both as effects, and an undo of the
    /// link from the page sticks across another matching run.
    #[tokio::test]
    async fn a_receipt_is_matched_shown_and_undone_over_http() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute(
                "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('lidl','lidl',1,1)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, date, note, is_draft, created_at, updated_at)
                 VALUES ('t1','expense',23.69,'EUR',23.69,1.0,1785888000000,'Paiement par carte X6510 LIDL HRVATSKA 0196 Z 01/08 - Lidl',0,1,1)",
                [],
            )
            .unwrap();
            let reading = serde_json::json!({
                "merchant": "LIDL HRVATSKA d.o.o. k.d.", "brand": "Lidl", "tax_id": "66089976432", "country": "HR",
                "date": "2026-08-01T18:02:00", "total": 23.69, "currency": "EUR", "card_last4": "6510",
                "payment_method": "card", "items": [{"name": "BANANE", "price": 1.59, "currency": "EUR"}]
            });
            conn.execute(
                "INSERT INTO receipts (id, local_path, parsed, parsed_json, created_at, updated_at) VALUES ('r1','',1,?1,1,1)",
                [reading.to_string()],
            )
            .unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let base = format!("http://127.0.0.1:{port}");
        let auth = |b: reqwest::RequestBuilder| b.header("Authorization", "Bearer test-key");

        let page: serde_json::Value =
            auth(client.post(format!("{base}/receipt-pictures/r1/match")))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
        assert_eq!(page["store"]["id"], "lidl");
        assert_eq!(page["storeSource"], "auto");
        assert_eq!(page["transactionId"], "t1");
        assert_eq!(page["linkSource"], "auto");
        assert_eq!(page["recommendations"][0]["kind"], "rename");
        assert_eq!(page["recommendations"][0]["proposed"], "Lidl Hrvatska");
        let link = page["effects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == "transaction_linked")
            .unwrap()
            .clone();
        assert_eq!(link["targetLive"], true);

        let undone = auth(client.post(format!(
            "{base}/receipt-pictures/r1/effects/{}/undo",
            link["id"].as_str().unwrap()
        )))
        .send()
        .await
        .unwrap();
        assert_eq!(undone.status(), 200);
        let page: serde_json::Value = auth(client.post(format!("{base}/receipt-pictures/match")))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            page["receipts"][0]["transactionId"],
            serde_json::Value::Null,
            "the undo sticks"
        );

        // A rename from the page, with the receipt, is one of its effects.
        let renamed = auth(client.put(format!("{base}/stores/lidl/name")))
            .json(&serde_json::json!({ "name": "Lidl Hrvatska", "receiptId": "r1" }))
            .send()
            .await
            .unwrap();
        assert_eq!(renamed.status(), 200);
        let page: serde_json::Value =
            auth(client.get(format!("{base}/receipt-pictures/r1/matching")))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
        assert!(
            page["effects"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["kind"] == "store_renamed")
        );
        assert_eq!(page["recommendations"].as_array().unwrap().len(), 0);
        handle.abort();
    }

    /// A store renamed on the server (from a receipt's page) keeps its name
    /// and stays deleted when a phone pushes its old copy.
    #[tokio::test]
    async fn push_stores_never_undoes_the_servers_rename_or_delete() {
        let pool = crate::db::init_memory().unwrap();
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{port}/stores");
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO stores (id, name, created_at, updated_at) VALUES ('s1','Lidl Hrvatska',1,1)", []).unwrap();
            conn.execute("INSERT INTO stores (id, name, created_at, updated_at, deleted_at) VALUES ('s2','Oops',1,2,2)", []).unwrap();
        }
        let payload = serde_json::json!({ "stores": [
            { "id": "s1", "name": "lidl", "createdAt": 1 },
            { "id": "s2", "name": "Oops", "createdAt": 1 },
        ]});
        assert_eq!(
            client
                .post(&url)
                .header("Authorization", "Bearer test-key")
                .json(&payload)
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
        let conn = pool.get().unwrap();
        let name: String = conn
            .query_row("SELECT name FROM stores WHERE id='s1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(name, "Lidl Hrvatska");
        let deleted: Option<i64> = conn
            .query_row("SELECT deleted_at FROM stores WHERE id='s2'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(deleted, Some(2));
        handle.abort();
    }

    #[tokio::test]
    async fn pull_stores_returns_items_and_tombstones() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO stores (id, name, created_at, updated_at) VALUES ('s1','Carrefour',1000,1000)", []).unwrap();
            conn.execute("INSERT INTO stores (id, name, created_at, updated_at, deleted_at) VALUES ('s2','Aldi',1000,2000,2000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool).await;
        let client = reqwest::Client::new();
        let body: serde_json::Value = client
            .get(format!("http://127.0.0.1:{port}/stores?since=0"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(body["items"].as_array().unwrap().len(), 1);
        assert_eq!(body["items"][0]["name"], "Carrefour");
        assert_eq!(body["items"][0]["createdAt"], 1000);
        assert_eq!(body["deleted"], serde_json::json!(["s2"]));
        handle.abort();
    }

    #[tokio::test]
    async fn push_tags_upserts_real_names_over_uuid_fallback() {
        let pool = crate::db::init_memory().unwrap();
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{port}/tags");

        // What the note/task/goal link-pushes do when the tag row is missing:
        // name = id (a uuid).
        let conn = pool.get().unwrap();
        conn.execute(
            "INSERT INTO tags (id, name, created_at, updated_at) VALUES ('t-uuid', 't-uuid', 1000, 1000)",
            [],
        )
        .unwrap();
        drop(conn);

        let payload = serde_json::json!({
            "tags": [{ "id": "t-uuid", "name": "Health", "color": 4282902608i64, "sortOrder": 0, "createdAt": 2000 }]
        });
        assert_eq!(
            client
                .post(&url)
                .header("Authorization", "Bearer test-key")
                .json(&payload)
                .send()
                .await
                .unwrap()
                .status(),
            200
        );

        {
            let conn = pool.get().unwrap();
            let (name, color): (String, Option<i64>) = conn
                .query_row("SELECT name, color FROM tags WHERE id='t-uuid'", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .unwrap();
            assert_eq!(
                name, "Health",
                "pushing must replace the uuid name with the real one"
            );
            assert_eq!(color, Some(4282902608i64));
        }

        // Deleted[] tombstones.
        let tomb = serde_json::json!({ "deleted": ["t-uuid"] });
        assert_eq!(
            client
                .post(&url)
                .header("Authorization", "Bearer test-key")
                .json(&tomb)
                .send()
                .await
                .unwrap()
                .status(),
            200
        );

        let conn = pool.get().unwrap();
        let deleted: Option<i64> = conn
            .query_row("SELECT deleted_at FROM tags WHERE id='t-uuid'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(deleted.is_some(), "tombstoned tag must be soft-deleted");
        drop(conn);
        handle.abort();
    }

    /// Rates come from the server's own puller (`crate::fx`) and nowhere
    /// else, so the sync surface for them is pull-only.
    #[tokio::test]
    async fn fx_rates_cannot_be_pushed() {
        let (port, handle) = crate::server::start_test_server().await;
        let payload = serde_json::json!({
            "rates": [{ "code": "EUR", "baseCode": "USD", "rateDate": "2024-01-02", "rateToBase": 1.09 }]
        });
        let status = reqwest::Client::new()
            .post(format!("http://127.0.0.1:{port}/fx-rates"))
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(status, 405);
        handle.abort();
    }

    /// Sets up a real directory with a parsed receipt, since archiving moves
    /// files on disk. Plain `fn` rather than `async fn` so it adds no frame to
    /// the caller's future.
    fn archive_fixture(tag: &str) -> (crate::Scratch, crate::db::DbPool, crate::Config) {
        let dir = crate::Scratch::new(tag);
        let db_path = dir.join("maia.db");
        let pool = crate::db::init_db(&db_path).unwrap();

        // A parsed receipt with its image beside the database, which is where the
        // upload handlers put them.
        let picture_dir = dir.join("receipt_pictures");
        std::fs::create_dir_all(&picture_dir).unwrap();
        std::fs::write(picture_dir.join("r1.jpg"), b"pretend-pixels").unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute(
                "INSERT INTO receipts (id, local_path, remote_path, upload_status, parsed, parsed_json, created_at, updated_at)
                 VALUES ('r1', '/tmp/r1.jpg', 'receipt_pictures/r1.jpg', 2, 1, '{\"total\":12.5}', 1000, 1000)",
                [],
            ).unwrap();
        }

        let config = crate::Config {
            db_path,
            archive_dir: dir.join("receipts_archive"),
            ..crate::Config::default()
        };
        (dir, pool, config)
    }

    #[tokio::test]
    async fn the_history_routes_list_the_log_and_one_items_part_of_it() {
        use crate::events::{ActorKind, Event, publish};
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            publish(
                &conn,
                &Event::change("product.created", "products", "p", ActorKind::Rule),
                1,
            )
            .unwrap();
            publish(
                &conn,
                &Event::change("receipt.effect", "receipts", "r", ActorKind::User)
                    .data(serde_json::json!({"targetTable": "stores", "targetId": "s"})),
                2,
            )
            .unwrap();
            publish(
                &conn,
                &Event::signal("receipt.read").about("receipts", "r"),
                3,
            )
            .unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool).await;
        let client = reqwest::Client::new();
        let get = |path: &str| {
            client
                .get(format!("http://127.0.0.1:{port}{path}"))
                .header("Authorization", "Bearer test-key")
                .send()
        };
        let kinds = |body: &serde_json::Value| -> Vec<String> {
            body["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["kind"].as_str().unwrap().to_string())
                .collect()
        };

        let resp = get("/history?perPage=1&page=2").await.unwrap();
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(
            (body["total"].as_i64(), kinds(&body)),
            (Some(2), vec!["product.created".to_string()])
        );
        let body: serde_json::Value = get("/history?kind=receipt.&class=all")
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(kinds(&body), ["receipt.read", "receipt.effect"]);
        let body: serde_json::Value = get("/history/stores/s")
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(kinds(&body), ["receipt.effect"]);
        assert_eq!(get("/history/secrets/s").await.unwrap().status(), 400);
        assert_eq!(get("/history?colour=red").await.unwrap().status(), 400);
        handle.abort();
    }

    #[tokio::test]
    async fn confirm_then_reopen_round_trips_the_image() {
        let (dir, pool, config) = archive_fixture("archive");
        let (port, handle) =
            crate::server::start_test_server_with_config(config, pool.clone()).await;
        let client = reqwest::Client::new();
        let folder = dir.join("receipts_archive/r1");

        let resp = client
            .post(format!(
                "http://127.0.0.1:{port}/receipt-pictures/r1/confirm"
            ))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);

        assert!(
            folder.join("receipt.jpg").exists(),
            "the image should have moved into the archive"
        );
        assert!(
            !dir.join("receipt_pictures/r1.jpg").exists(),
            "the image should no longer be live"
        );
        assert!(
            folder.join("receipt.json").exists(),
            "a manifest should sit beside it"
        );

        // Archiving moved the image, it is still the receipt's image.
        let resp = client
            .get(format!(
                "http://127.0.0.1:{port}/receipt-pictures/r1/picture"
            ))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(resp.bytes().await.unwrap().as_ref(), b"pretend-pixels");

        // The manifest has to be readable without the database, since the folder
        // is meant to outlive it.
        let manifest: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(folder.join("receipt.json")).unwrap())
                .unwrap();
        assert_eq!(manifest["id"], "r1");
        assert_eq!(manifest["parsedJson"]["total"], 12.5);

        let resp = client
            .post(format!(
                "http://127.0.0.1:{port}/receipt-pictures/r1/reopen"
            ))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);

        assert!(
            dir.join("receipt_pictures/r1.jpg").exists(),
            "the image should be back"
        );
        assert!(!folder.join("receipt.jpg").exists());
        assert!(!folder.exists(), "the archive folder should be cleaned up");
        let kinds: Vec<String> = pool
            .get()
            .unwrap()
            .prepare("SELECT kind FROM events WHERE subject_id = 'r1' AND actor_kind = 'user' ORDER BY seq")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(kinds, ["receipt.confirmed", "receipt.reopened"]);
        handle.abort();
    }

    #[tokio::test]
    async fn confirming_twice_is_a_conflict_not_a_second_move() {
        let (_dir, pool, config) = archive_fixture("archive-twice");
        let (port, handle) =
            crate::server::start_test_server_with_config(config, pool.clone()).await;
        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{port}/receipt-pictures/r1/confirm");

        assert_eq!(
            client
                .post(&url)
                .header("Authorization", "Bearer test-key")
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
        let resp = client
            .post(&url)
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 409, "a second confirm should be refused");
        let confirmed: i64 = pool
            .get()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM events WHERE kind = 'receipt.confirmed'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(confirmed, 1);
        handle.abort();
    }

    /// Two copies of one receipt; the first made a store and a price, taught
    /// both names and holds the transaction.
    async fn delete_fixture(
        tag: &str,
    ) -> (
        crate::Scratch,
        crate::db::DbPool,
        u16,
        tokio::task::JoinHandle<()>,
    ) {
        let (dir, pool, config) = archive_fixture(tag);
        let reading = serde_json::json!({
            "merchant": "LIDL HRVATSKA d.o.o.", "brand": "Lidl", "country": "HR",
            "date": "2026-11-01T10:00:00", "total": 1.99, "currency": "EUR",
            "items": [{"name": "BANANE", "price": 1.99, "currency": "EUR"}]
        })
        .to_string();
        {
            let conn = pool.get().unwrap();
            conn.execute(
                "UPDATE receipts SET parsed_json = ?1, upload_status = 2 WHERE id = 'r1'",
                [&reading],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO receipts (id, local_path, upload_status, parsed, parsed_json, created_at, updated_at)
                 VALUES ('r2', '', 2, 1, ?1, 2000, 2000)", [&reading]).unwrap();
            conn.execute(
                "INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at)
                 VALUES ('banana', 'Banana', 89, 1, 23, 0, 1, 1)", []).unwrap();
            let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 2)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp_millis();
            conn.execute(
                "INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, date, note, is_draft, created_at, updated_at)
                 VALUES ('t1', 'expense', 1.99, 'EUR', 1.99, 1.0, ?1, 'LIDL HRVATSKA', 0, 1, 1)", [day]).unwrap();
        }
        let (port, handle) =
            crate::server::start_test_server_with_config(config, pool.clone()).await;
        for (method, path, body) in [
            (
                "POST",
                "store",
                serde_json::json!({"name": "Lidl Hrvatska"}),
            ),
            (
                "PUT",
                "lines/0",
                serde_json::json!({"ingredientId": "banana"}),
            ),
            (
                "PUT",
                "transaction",
                serde_json::json!({"transactionId": "t1"}),
            ),
        ] {
            let resp = reqwest::Client::new()
                .request(
                    method.parse().unwrap(),
                    format!("http://127.0.0.1:{port}/receipt-pictures/r1/{path}"),
                )
                .header("Authorization", "Bearer test-key")
                .json(&body)
                .send()
                .await
                .unwrap();
            assert_eq!(resp.status(), 200, "{path}: {}", resp.text().await.unwrap());
        }
        (dir, pool, port, handle)
    }

    fn effect_id(pool: &crate::db::DbPool, kind: &str) -> String {
        pool.get()
            .unwrap()
            .query_row(
                "SELECT id FROM receipt_effects WHERE receipt_id = 'r1' AND kind = ?1",
                [kind],
                |r| r.get(0),
            )
            .unwrap_or_else(|e| panic!("{kind}: {e}"))
    }

    async fn delete_r1(port: u16, undo: &[String]) -> (u16, serde_json::Value) {
        let resp = reqwest::Client::new()
            .post(format!(
                "http://127.0.0.1:{port}/receipt-pictures/r1/delete"
            ))
            .header("Authorization", "Bearer test-key")
            .json(&serde_json::json!({ "undo": undo }))
            .send()
            .await
            .unwrap();
        (resp.status().as_u16(), resp.json().await.unwrap())
    }

    #[tokio::test]
    async fn deleting_a_receipt_undoes_only_what_was_chosen() {
        let (dir, pool, port, handle) = delete_fixture("delete").await;
        let count = |sql: &str| -> i64 {
            pool.get()
                .unwrap()
                .query_row(sql, [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(
            count("SELECT count(*) FROM ingredient_prices WHERE deleted_at IS NULL"),
            1
        );

        let (status, body) = delete_r1(port, &[effect_id(&pool, "price_recorded")]).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["pictureRemoved"], true);
        assert!(!dir.join("receipt_pictures/r1.jpg").exists());
        assert_eq!(
            count("SELECT count(*) FROM receipts WHERE id = 'r1' AND deleted_at IS NULL"),
            0
        );
        assert_eq!(
            count(
                "SELECT count(*) FROM stores WHERE name = 'Lidl Hrvatska' AND deleted_at IS NULL"
            ),
            1,
            "the store stays"
        );
        assert!(
            count("SELECT count(*) FROM products WHERE ingredient_id IS NOT NULL") > 0,
            "so does the learned name"
        );
        assert_eq!(
            count("SELECT count(*) FROM transactions WHERE id = 't1' AND deleted_at IS NULL"),
            1
        );
        // The other copy takes the transaction the first one held.
        assert_eq!(
            count("SELECT count(*) FROM transactions WHERE id = 't1' AND receipt_id = 'r2'"),
            1
        );
        assert_eq!(delete_r1(port, &[]).await.0, 404, "it is gone");
        assert_eq!(
            count(
                "SELECT count(*) FROM events WHERE kind = 'receipt.deleted' AND subject_id = 'r1'"
            ),
            1
        );
        assert_eq!(
            count(
                "SELECT count(*) FROM events v JOIN receipt_effects e USING (id)
                  WHERE e.kind = 'price_recorded' AND v.undone_at IS NOT NULL"
            ),
            1,
            "the price it undid is undone in the log"
        );
        handle.abort();
    }

    #[tokio::test]
    async fn a_delete_that_cannot_undo_something_changes_nothing() {
        let (dir, pool, port, handle) = delete_fixture("delete-conflict").await;
        // The store goes, but its price is kept: the price still needs it.
        let store = effect_id(&pool, "store_created");
        let (status, body) = delete_r1(
            port,
            &[effect_id(&pool, "product_alias_learned"), store.clone()],
        )
        .await;
        assert_eq!(status, 409, "{body}");
        assert!(
            body["message"].as_str().unwrap().contains("Lidl Hrvatska"),
            "{body}"
        );
        assert!(dir.join("receipt_pictures/r1.jpg").exists());
        {
            let conn = pool.get().unwrap();
            let kept: i64 = conn.query_row(
                "SELECT (SELECT count(*) FROM receipts WHERE id = 'r1' AND deleted_at IS NULL AND transaction_id = 't1')
                      + (SELECT count(*) > 0 FROM products WHERE ingredient_id IS NOT NULL)", [], |r| r.get(0)).unwrap();
            assert_eq!(
                kept, 2,
                "the receipt, its link and the name are as they were"
            );
            let logged: i64 = conn
                .query_row(
                    "SELECT count(*) FROM events WHERE kind = 'receipt.deleted' OR undone_at IS NOT NULL",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(logged, 0, "and so is the log");
        }
        // With the price, in any order, the store can go.
        let (status, body) = delete_r1(port, &[store, effect_id(&pool, "price_recorded")]).await;
        assert_eq!(status, 200, "{body}");
        handle.abort();
    }

    /// A confirmed receipt keeps its reading, store, lines and link, whatever
    /// asks; reopening unlocks it.
    #[tokio::test]
    async fn a_confirmed_receipt_is_locked_until_reopened() {
        let (_dir, pool, port, handle) = delete_fixture("confirm-lock").await;
        let call = async |method: &str, path: &str, body: serde_json::Value| -> u16 {
            reqwest::Client::new()
                .request(
                    method.parse().unwrap(),
                    format!("http://127.0.0.1:{port}/receipt-pictures{path}"),
                )
                .header("Authorization", "Bearer test-key")
                .json(&body)
                .send()
                .await
                .unwrap()
                .status()
                .as_u16()
        };
        let none = serde_json::json!({});
        let undo = format!("/r1/effects/{}/undo", effect_id(&pool, "price_recorded"));
        let snapshot = || -> String {
            pool.get().unwrap().query_row(
                "SELECT parsed_json || store_id || transaction_id || (SELECT count(*) FROM receipt_line_matches)
                   FROM receipts WHERE id = 'r1' AND deleted_at IS NULL", [], |r| r.get(0)).unwrap()
        };
        let before = snapshot();
        assert_eq!(call("POST", "/r1/confirm", none.clone()).await, 200);
        for (method, path, body) in [
            ("POST", "/r1/store", serde_json::json!({"name": "Other"})),
            ("DELETE", "/r1/lines/0", none.clone()),
            ("DELETE", "/r1/transaction", none.clone()),
            (
                "PUT",
                "/r1/transaction",
                serde_json::json!({"transactionId": "t1"}),
            ),
            ("POST", undo.as_str(), none.clone()),
        ] {
            assert_eq!(call(method, path, body).await, 409, "{method} {path}");
        }
        // An old client's push is accepted and changes nothing.
        let push = serde_json::json!({
            "receipts": [{"id": "r1", "localPath": "", "uploadStatus": 2, "parsed": false, "createdAt": 1}],
            "deleted": ["r1"]
        });
        assert_eq!(call("POST", "", push).await, 200);
        assert_eq!(snapshot(), before);

        assert_eq!(call("POST", "/r1/reopen", none.clone()).await, 200);
        assert_eq!(call("POST", &undo, none).await, 200);
        handle.abort();
    }

    /// A new store from a receipt takes the identifiers the user checked in
    /// place of the read ones; one left empty stays empty.
    #[tokio::test]
    async fn a_new_store_takes_the_details_the_user_checked() {
        let (_dir, pool, port, handle) = delete_fixture("new-store-details").await;
        pool.get()
            .unwrap()
            .execute_batch(
                "UPDATE receipts SET store_id = NULL, store_source = NULL WHERE id = 'r2';",
            )
            .unwrap();
        let resp = reqwest::Client::new()
            .post(format!("http://127.0.0.1:{port}/receipt-pictures/r2/store"))
            .header("Authorization", "Bearer test-key")
            .json(&serde_json::json!({
                "name": "Corner Shop Zagreb",
                "details": { "address": "Ilica 1", "website": "corner.hr", "taxId": "", "city": null, "country": "hr" }
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200, "{}", resp.text().await.unwrap());
        let conn = pool.get().unwrap();
        let row: (String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>) = conn
            .query_row(
                "SELECT s.name, s.address, s.website, s.tax_id, s.city, s.country FROM receipts r JOIN stores s ON s.id = r.store_id WHERE r.id = 'r2'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .unwrap();
        assert_eq!(
            row,
            (
                "Corner Shop Zagreb".into(),
                Some("Ilica 1".into()),
                Some("corner.hr".into()),
                None,
                None,
                Some("HR".into())
            )
        );
        // A column a store does not have is refused, and nothing is created.
        let resp = reqwest::Client::new()
            .post(format!("http://127.0.0.1:{port}/receipt-pictures/r1/store"))
            .header("Authorization", "Bearer test-key")
            .json(&serde_json::json!({ "name": "X", "details": { "colour": "red" } }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 400);
        let named: i64 = conn
            .query_row("SELECT count(*) FROM stores WHERE name = 'X'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(named, 0);
        // A tax number another store has is a conflict, said plainly.
        conn.execute("UPDATE stores SET tax_id = '99887766' WHERE id = (SELECT store_id FROM receipts WHERE id = 'r2')", []).unwrap();
        conn.execute(
            "UPDATE receipts SET store_id = NULL, store_source = NULL WHERE id = 'r1'",
            [],
        )
        .unwrap();
        let resp = reqwest::Client::new()
            .post(format!("http://127.0.0.1:{port}/receipt-pictures/r1/store"))
            .header("Authorization", "Bearer test-key")
            .json(&serde_json::json!({ "name": "Twin", "details": { "taxId": "99887766" } }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 409);
        assert!(
            resp.text()
                .await
                .unwrap()
                .contains("already has that tax number")
        );
        handle.abort();
    }

    /// The statement often comes after the receipt was checked: the rules may
    /// still link its transaction, and touch nothing else.
    #[tokio::test]
    async fn a_confirmed_receipt_still_gets_a_late_transaction() {
        let (_dir, pool, port, handle) = delete_fixture("confirm-late").await;
        {
            let conn = pool.get().unwrap();
            // r2 alone, with the transaction not there yet and no store.
            conn.execute_batch(
                "UPDATE receipts SET deleted_at = 1 WHERE id = 'r1';
                 UPDATE transactions SET receipt_id = NULL, deleted_at = 1 WHERE id = 't1';
                 UPDATE receipts SET store_id = NULL WHERE id = 'r2';",
            )
            .unwrap();
        }
        let resp = reqwest::Client::new()
            .post(format!(
                "http://127.0.0.1:{port}/receipt-pictures/r2/confirm"
            ))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            200,
            "a receipt without a picture can be confirmed"
        );
        let conn = pool.get().unwrap();
        conn.execute(
            "UPDATE transactions SET deleted_at = NULL WHERE id = 't1'",
            [],
        )
        .unwrap();
        crate::matching::run_all(&conn, 9).unwrap();
        let row: (Option<String>, Option<String>, bool) = conn.query_row(
            "SELECT transaction_id, store_id, confirmed_at IS NOT NULL FROM receipts WHERE id = 'r2'", [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!(row, (Some("t1".into()), None, true));
        handle.abort();
    }

    #[tokio::test]
    async fn confirming_only_moves_a_picture() {
        let (dir, pool, config) = archive_fixture("confirm-path");
        pool.get()
            .unwrap()
            .execute(
                "UPDATE receipts SET remote_path = 'maia.db' WHERE id = 'r1'",
                [],
            )
            .unwrap();
        let (port, handle) = crate::server::start_test_server_with_config(config, pool).await;
        let resp = reqwest::Client::new()
            .post(format!(
                "http://127.0.0.1:{port}/receipt-pictures/r1/confirm"
            ))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        assert!(dir.join("maia.db").exists());
        handle.abort();
    }

    /// `remote_path` can come from a phone: a delete must not follow it to
    /// another file beside the database.
    #[tokio::test]
    async fn deleting_a_receipt_only_removes_a_picture() {
        let (dir, pool, config) = archive_fixture("delete-path");
        pool.get()
            .unwrap()
            .execute(
                "UPDATE receipts SET remote_path = 'maia.db' WHERE id = 'r1'",
                [],
            )
            .unwrap();
        let (port, handle) = crate::server::start_test_server_with_config(config, pool).await;
        let (status, body) = delete_r1(port, &[]).await;
        assert_eq!(
            (status, &body["pictureRemoved"]),
            (200, &serde_json::json!(false))
        );
        assert!(dir.join("maia.db").exists());
        handle.abort();
    }

    #[tokio::test]
    async fn deleting_an_archived_receipt_clears_its_folder() {
        let (dir, pool, config) = archive_fixture("delete-archived");
        let (port, handle) = crate::server::start_test_server_with_config(config, pool).await;
        let resp = reqwest::Client::new()
            .post(format!(
                "http://127.0.0.1:{port}/receipt-pictures/r1/confirm"
            ))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(delete_r1(port, &[]).await.0, 200);
        assert!(!dir.join("receipts_archive/r1").exists());
        assert!(dir.join("receipts_archive").exists());
        handle.abort();
    }

    #[tokio::test]
    async fn reopen_refuses_a_receipt_that_was_never_confirmed() {
        let (_dir, pool, config) = archive_fixture("restore-unarchived");
        let (port, handle) = crate::server::start_test_server_with_config(config, pool).await;
        let client = reqwest::Client::new();
        let resp = client
            .post(format!(
                "http://127.0.0.1:{port}/receipt-pictures/r1/reopen"
            ))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 409);
        handle.abort();
    }

    #[tokio::test]
    async fn confirm_refuses_a_receipt_that_was_never_parsed() {
        let (dir, pool, config) = archive_fixture("archive-unparsed");
        // There is nothing to have checked on a receipt that was not read.
        {
            let conn = pool.get().unwrap();
            conn.execute("UPDATE receipts SET parsed = 0 WHERE id = 'r1'", [])
                .unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_config(config, pool).await;
        let client = reqwest::Client::new();
        let resp = client
            .post(format!(
                "http://127.0.0.1:{port}/receipt-pictures/r1/confirm"
            ))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 409);
        assert!(
            !dir.join("receipts_archive/r1").exists(),
            "a refused confirm must not leave a folder behind"
        );
        handle.abort();
    }

    #[tokio::test]
    async fn confirming_an_unknown_receipt_is_a_404() {
        let (_dir, pool, config) = archive_fixture("archive-missing");
        let (port, handle) = crate::server::start_test_server_with_config(config, pool).await;
        let client = reqwest::Client::new();
        let resp = client
            .post(format!(
                "http://127.0.0.1:{port}/receipt-pictures/nope/confirm"
            ))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 404);
        handle.abort();
    }
    #[tokio::test]
    async fn push_workouts_atomic() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at) VALUES ('e1','Bench','weightlifting',1000,1000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let payload = serde_json::json!({
            "workouts": [{"id":"w1","name":"Push","date":1000,"createdAt":1000}],
            "workoutExercises": [{"id":"we1","workoutId":"w1","exerciseId":"e1","sortOrder":0}],
            "exerciseSets": [{"id":"s1","workoutExerciseId":"we1","setNumber":1,"reps":8,"weightKg":80.0}]
        });
        let resp = client
            .post(format!("http://127.0.0.1:{port}/workouts"))
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        {
            let conn = pool.get().unwrap();
            let c: i64 = conn
                .query_row("SELECT count(*) FROM workouts WHERE id='w1'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(c, 1);
            let c: i64 = conn
                .query_row(
                    "SELECT count(*) FROM workout_exercises WHERE id='we1'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(c, 1);
            let c: i64 = conn
                .query_row(
                    "SELECT count(*) FROM exercise_sets WHERE id='s1'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(c, 1);
        }
        handle.abort();
    }

    #[tokio::test]
    async fn pull_workouts_round_trips_the_actuals() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at) VALUES ('e1','Bench','weightlifting',1000,1000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let payload = serde_json::json!({
            "workouts": [{"id":"w1","name":"Push","date":1000,"createdAt":1000,"deletedAt":null}],
            "workoutExercises": [{"id":"we1","workoutId":"w1","exerciseId":"e1","sortOrder":0,"notes":"felt heavy","deletedAt":null}],
            "exerciseSets": [{"id":"s1","workoutExerciseId":"we1","setNumber":1,"reps":8,"weightKg":80.0,
                "restSeconds":90,"actualReps":6,"actualWeightKg":80.0,"actualRestSeconds":95,
                "completedAt":1700000000000i64,"durationMinutes":null,"distanceMeters":null,
                "actualDurationMinutes":21,"actualDistanceMeters":5200.0,"notes":"paused","deletedAt":null}]
        });
        let resp = client
            .post(format!("http://127.0.0.1:{port}/workouts"))
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let pull: serde_json::Value = client
            .get(format!("http://127.0.0.1:{port}/workouts?since=0"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(pull["items"].as_array().unwrap().len(), 1);
        let workout = &pull["items"][0];
        let exercise = &workout["exercises"].as_array().unwrap()[0];
        let set = &exercise["sets"].as_array().unwrap()[0];
        assert_eq!(set["actualReps"], 6);
        assert_eq!(set["actualWeightKg"], 80.0);
        assert_eq!(set["actualRestSeconds"], 95);
        assert_eq!(set["completedAt"], 1700000000000i64);
        assert_eq!(set["actualDurationMinutes"], 21);
        assert_eq!(set["actualDistanceMeters"], 5200.0);
        assert_eq!(set["notes"], "paused");
        assert_eq!(exercise["notes"], "felt heavy");
        handle.abort();
    }

    #[tokio::test]
    async fn push_deleted_wire_state_is_authoritative() {
        let pool = crate::db::init_memory().unwrap();
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        // A tombstoned row: the phone soft-deleted it and now pushes the state.
        let payload = serde_json::json!({
            "tasks": [{"id":"t1","date":1000,"title":"Old","done":1,"carryOver":false,"sortOrder":0,"createdAt":1000,"deletedAt":5000}]
        });
        let resp = client
            .post(format!("http://127.0.0.1:{port}/tasks"))
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        {
            let conn = pool.get().unwrap();
            let d: i64 = conn
                .query_row(
                    "SELECT count(*) FROM tasks WHERE id='t1' AND deleted_at IS NOT NULL",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(d, 1, "wire deletedAt must arm the server tombstone");
        }
        // Same row pushed alive: the phone's local state is truth, so the
        // tombstone clears instead of pinning the row forever.
        let alive = serde_json::json!({
            "tasks": [{"id":"t1","date":1000,"title":"Old","done":1,"carryOver":false,"sortOrder":0,"createdAt":1000,"deletedAt":null}]
        });
        let resp = client
            .post(format!("http://127.0.0.1:{port}/tasks"))
            .header("Authorization", "Bearer test-key")
            .json(&alive)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        {
            let conn = pool.get().unwrap();
            let d: i64 = conn
                .query_row(
                    "SELECT count(*) FROM tasks WHERE id='t1' AND deleted_at IS NULL",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(d, 1, "wire deletedAt null must clear the tombstone");
        }
        handle.abort();
    }

    #[tokio::test]
    async fn push_body_metrics_upserts() {
        let pool = crate::db::init_memory().unwrap();
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let payload = serde_json::json!({
            "bodyMetrics": [{"id":"bm1","date":1000,"weightKg":80.5,"heightCm":180.0,"createdAt":1000}]
        });
        let resp = client
            .post(format!("http://127.0.0.1:{port}/body-metrics"))
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        {
            let conn = pool.get().unwrap();
            let (weight, date): (f64, i64) = conn
                .query_row(
                    "SELECT weight_kg, date FROM body_metrics WHERE id='bm1'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(weight, 80.5);
            assert_eq!(date, 1000);
        }
        // Re-pushing the same id must update, not duplicate.
        let resp = client.post(format!("http://127.0.0.1:{port}/body-metrics")).header("Authorization","Bearer test-key").json(&serde_json::json!({
            "bodyMetrics": [{"id":"bm1","date":1000,"weightKg":81.0,"heightCm":180.0,"createdAt":1000}]
        })).send().await.unwrap();
        assert_eq!(resp.status(), 200);
        {
            let conn = pool.get().unwrap();
            let (c, weight): (i64, f64) = conn
                .query_row(
                    "SELECT count(*), weight_kg FROM body_metrics WHERE id='bm1'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(c, 1);
            assert_eq!(weight, 81.0);
        }
        handle.abort();
    }

    #[tokio::test]
    async fn the_phone_profile_is_one_row_replaced_by_each_push() {
        let pool = crate::db::init_memory().unwrap();
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{port}/profile");
        let push = |body: serde_json::Value| {
            client
                .post(&url)
                .header("Authorization", "Bearer test-key")
                .json(&body)
                .send()
        };
        let pulled = || async {
            client
                .get(&url)
                .header("Authorization", "Bearer test-key")
                .send()
                .await
                .unwrap()
                .json::<serde_json::Value>()
                .await
                .unwrap()
        };

        assert!(pulled().await["profile"].is_null());
        let resp = push(serde_json::json!({"profile": {
            "age": 34, "ageSetAt": 1000, "sex": "male", "bodyFatPercent": null,
            "trackBodyFat": false, "activityLevel": "light"
        }}))
        .await
        .unwrap();
        assert_eq!(resp.status(), 200);
        let resp = push(serde_json::json!({"profile": {
            "age": 35, "ageSetAt": 2000, "sex": "male", "bodyFatPercent": 18.5,
            "trackBodyFat": true, "activityLevel": "moderate"
        }}))
        .await
        .unwrap();
        assert_eq!(resp.status(), 200);
        let body = pulled().await;
        assert_eq!(body["profile"]["age"], 35);
        assert_eq!(body["profile"]["activityLevel"], "moderate");
        assert_eq!(body["profile"]["trackBodyFat"], true);
        let rows: i64 = pool
            .get()
            .unwrap()
            .query_row("SELECT count(*) FROM profile", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1);

        // A value the phone does not have is refused, and nothing changes.
        for bad in [
            serde_json::json!({"age": 34, "activityLevel": "athlete"}),
            serde_json::json!({"age": 0}),
            serde_json::json!({"sex": "other"}),
            serde_json::json!({"bodyFatPercent": 90.0}),
        ] {
            let resp = push(serde_json::json!({ "profile": bad })).await.unwrap();
            assert_eq!(resp.status(), 400, "{bad}");
        }
        assert_eq!(pulled().await["profile"]["age"], 35);
        handle.abort();
    }

    #[tokio::test]
    async fn a_finished_phone_sync_is_noted() {
        let pool = crate::db::init_memory().unwrap();
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let noted = || maia_read::sync::times(&pool.get().unwrap()).unwrap().phone;
        let get = |path: &str, key: &str| {
            client
                .get(format!("http://127.0.0.1:{port}{path}"))
                .header("Authorization", format!("Bearer {key}"))
                .send()
        };

        // Neither an earlier step nor a stranger is a finished sync.
        assert_eq!(
            get("/tags?since=0", "test-key").await.unwrap().status(),
            200
        );
        assert_eq!(
            get("/transactions?since=0", "wrong")
                .await
                .unwrap()
                .status(),
            401
        );
        assert_eq!(noted(), None);

        assert_eq!(
            get("/transactions?since=0", "test-key")
                .await
                .unwrap()
                .status(),
            200
        );
        let first = noted().unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        assert_eq!(
            get("/transactions?since=0", "test-key")
                .await
                .unwrap()
                .status(),
            200
        );
        assert!(noted().unwrap() > first);
        handle.abort();
    }

    #[tokio::test]
    async fn phone_logs_are_accepted() {
        let (port, handle) = crate::server::start_test_server().await;
        let client = reqwest::Client::new();
        let resp = client
            .post(format!("http://127.0.0.1:{port}/phone-logs"))
            .header("Authorization", "Bearer test-key")
            .json(&serde_json::json!({"lines":["tip info test line"]}))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        handle.abort();
    }

    #[tokio::test]
    async fn push_templates_atomic() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at) VALUES ('e1','Bench','weightlifting',1000,1000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let payload = serde_json::json!({
            "workoutTemplates": [{"id":"t1","name":"MyTemplate","startDate":1000,"createdAt":1000,"updatedAt":1000}],
            "workoutTemplateExercises": [{"id":"te1","templateId":"t1","exerciseId":"e1","sortOrder":0}],
            "workoutTemplateSets": [{"id":"ts1","templateExerciseId":"te1","setNumber":1,"reps":8}]
        });
        let resp = client
            .post(format!("http://127.0.0.1:{port}/templates"))
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        {
            let conn = pool.get().unwrap();
            let c: i64 = conn
                .query_row(
                    "SELECT count(*) FROM workout_templates WHERE id='t1'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(c, 1);
        }
        handle.abort();
    }

    #[tokio::test]
    async fn pull_templates_returns_exercises_and_sets() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at) VALUES ('e1','Bench','weightlifting',1000,1000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let payload = serde_json::json!({
            "workoutTemplates": [{"id":"t1","name":"MyTemplate","startDate":1000,"createdAt":1000,"updatedAt":1000}],
            "workoutTemplateExercises": [{"id":"te1","templateId":"t1","exerciseId":"e1","sortOrder":0}],
            "workoutTemplateSets": [{"id":"ts1","templateExerciseId":"te1","setNumber":1,"reps":8,"restSeconds":90,"weightKg":60.0}]
        });
        let resp = client
            .post(format!("http://127.0.0.1:{port}/templates"))
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        drop(client);

        let (port2, handle2) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let resp = client
            .get(format!("http://127.0.0.1:{port2}/templates"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.unwrap();
        let t = &body["items"][0];
        assert_eq!(t["name"], "MyTemplate");
        let ex = &t["exercises"][0];
        assert_eq!(ex["exerciseId"], "e1");
        let set = &ex["sets"][0];
        assert_eq!(set["reps"], 8);
        assert_eq!(set["restSeconds"], 90, "rest seconds must survive the pull");
        assert_eq!(set["weightKg"], 60.0);
        drop(client);
        handle.abort();
        handle2.abort();
    }

    #[tokio::test]
    async fn receipt_pictures_json_fallback() {
        let pool = crate::db::init_memory().unwrap();
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let payload = serde_json::json!({"receipts":[{"id":"r1","localPath":"/tmp/a.jpg","uploadStatus":0,"parsed":false,"createdAt":1000}]});
        let resp = client
            .post(format!("http://127.0.0.1:{port}/receipt-pictures"))
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        {
            let conn = pool.get().unwrap();
            let c: i64 = conn
                .query_row("SELECT count(*) FROM receipts WHERE id='r1'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(c, 1);
        }
        handle.abort();
    }

    /// The link between a receipt and its transaction is the server's: a
    /// phone pushing the receipt again, holding no link, must not clear it.
    #[tokio::test]
    async fn a_receipt_push_keeps_the_servers_transaction_link() {
        let pool = crate::db::init_memory().unwrap();
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let push = |payload: serde_json::Value| {
            client
                .post(format!("http://127.0.0.1:{port}/receipt-pictures"))
                .header("Authorization", "Bearer test-key")
                .json(&payload)
                .send()
        };
        let receipt = serde_json::json!({"receipts":[{"id":"r1","localPath":"/tmp/a.jpg","uploadStatus":0,"parsed":false,"createdAt":1000}]});
        assert_eq!(push(receipt.clone()).await.unwrap().status(), 200);
        pool.get()
            .unwrap()
            .execute("UPDATE receipts SET transaction_id='t1' WHERE id='r1'", [])
            .unwrap();

        assert_eq!(push(receipt).await.unwrap().status(), 200);
        let link: Option<String> = pool
            .get()
            .unwrap()
            .query_row(
                "SELECT transaction_id FROM receipts WHERE id='r1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(link.as_deref(), Some("t1"));
        handle.abort();
    }

    /// The desktop links a receipt through its own endpoint; a transaction push
    /// from an older phone, holding no receipt, must not clear the link.
    #[tokio::test]
    async fn a_receipt_is_linked_over_http_and_a_transaction_push_keeps_it() {
        let pool = crate::db::init_memory().unwrap();
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let base = format!("http://127.0.0.1:{port}");
        let post = |path: &str, payload: serde_json::Value| {
            client
                .post(format!("{base}{path}"))
                .header("Authorization", "Bearer test-key")
                .json(&payload)
                .send()
        };
        let txn = serde_json::json!({"transactions":[{"id":"t1","type":"expense","amount":12.5,"currencyCode":"EUR","amountBase":12.5,"rateUsed":1.0,"date":1000,"isDraft":false,"createdAt":1000}],"deleted":[]});
        assert_eq!(
            post("/transactions", txn.clone()).await.unwrap().status(),
            200
        );
        let receipt = serde_json::json!({"receipts":[{"id":"r1","localPath":"/tmp/a.jpg","uploadStatus":0,"parsed":false,"createdAt":1000}]});
        assert_eq!(
            post("/receipt-pictures", receipt).await.unwrap().status(),
            200
        );

        let link = |transaction: &str| {
            client
                .put(format!("{base}/receipt-pictures/r1/transaction"))
                .header("Authorization", "Bearer test-key")
                .json(&serde_json::json!({"transactionId": transaction}))
                .send()
        };
        assert_eq!(link("nope").await.unwrap().status(), 404);
        assert_eq!(link("t1").await.unwrap().status(), 200);

        assert_eq!(post("/transactions", txn).await.unwrap().status(), 200);
        let ends = || -> (Option<String>, Option<String>) {
            let conn = pool.get().unwrap();
            (
                conn.query_row(
                    "SELECT transaction_id FROM receipts WHERE id='r1'",
                    [],
                    |r| r.get(0),
                )
                .unwrap(),
                conn.query_row(
                    "SELECT receipt_id FROM transactions WHERE id='t1'",
                    [],
                    |r| r.get(0),
                )
                .unwrap(),
            )
        };
        assert_eq!(ends(), (Some("t1".into()), Some("r1".into())));

        let unlinked = client
            .delete(format!("{base}/receipt-pictures/r1/transaction"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(unlinked.status(), 200);
        assert_eq!(ends(), (None, None));
        handle.abort();
    }

    #[tokio::test]
    async fn backup_roundtrip() {
        let dir = std::env::temp_dir().join(format!("maia-test-backup-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("fitfat_sync.db");
        let config = crate::config::Config::new(db_path.clone(), "test-key".to_string())
            .with_bind_addr("0.0.0.0:0");
        let (port, handle) = crate::server::start_server(config).await.unwrap();
        let client = reqwest::Client::new();
        let base = format!("http://127.0.0.1:{port}");

        // Nothing stored yet.
        let resp = client
            .get(format!("{base}/backup/latest"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 404);

        // A gzip payload well past the 2 MB body cap axum applies by default.
        let mut data = b"\x1f\x8b".to_vec();
        data.extend(std::iter::repeat_n(b'x', 3 * 1024 * 1024));

        let resp = client
            .post(format!("{base}/backup"))
            .header("Authorization", "Bearer test-key")
            .header("Content-Type", "application/octet-stream")
            .body(data.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            200,
            "a multi-megabyte backup must be accepted"
        );

        let resp = client
            .get(format!("{base}/backup/latest"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(
            resp.headers()
                .get(reqwest::header::CONTENT_DISPOSITION)
                .and_then(|v| v.to_str().ok()),
            Some("attachment; filename=\"fitfat-backup.json.gz\"")
        );
        let returned = resp.bytes().await.unwrap();
        assert_eq!(returned.len(), data.len(), "stored backup was truncated");
        assert_eq!(
            returned.as_ref(),
            data.as_slice(),
            "backup came back altered"
        );

        // The temporary file must not survive a successful upload.
        let phone_dir = dir.join("backup").join("phone");
        let leftovers: Vec<String> = std::fs::read_dir(&phone_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(leftovers.len(), 1);
        assert!(leftovers[0].ends_with(".json.gz"), "{leftovers:?}");

        // Each upload is kept, and the newest is the one handed back.
        let keep = |count: i64| {
            client
                .put(format!("{base}/backup/keep"))
                .header("Authorization", "Bearer test-key")
                .json(&serde_json::json!({ "count": count }))
                .send()
        };
        assert_eq!(keep(0).await.unwrap().status(), 400);
        let second = br#"{"tasks":[{"id":"a"}]}"#.to_vec();
        let resp = client
            .post(format!("{base}/backup"))
            .header("Authorization", "Bearer test-key")
            .body(second.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(std::fs::read_dir(&phone_dir).unwrap().count(), 2);
        let returned = client
            .get(format!("{base}/backup/latest"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap();
        assert_eq!(returned.as_ref(), second.as_slice());

        // Keeping one drops the older at once.
        let resp = keep(1).await.unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(
            resp.json::<serde_json::Value>().await.unwrap()["removed"],
            1
        );
        assert_eq!(std::fs::read_dir(&phone_dir).unwrap().count(), 1);
        let got = client
            .get(format!("{base}/backup/keep"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap()
            .json::<serde_json::Value>()
            .await
            .unwrap();
        assert_eq!(got["count"], 1);

        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn backup_requires_auth() {
        let dir =
            std::env::temp_dir().join(format!("maia-test-backup-auth-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("fitfat_sync.db");
        let config = crate::config::Config::new(db_path.clone(), "test-key".to_string())
            .with_bind_addr("0.0.0.0:0");
        let (port, handle) = crate::server::start_server(config).await.unwrap();
        let client = reqwest::Client::new();
        let base = format!("http://127.0.0.1:{port}");

        // A backup is the whole database, so it must not be readable or writable
        // without the bearer token.
        for resp in [
            client
                .get(format!("{base}/backup/latest"))
                .send()
                .await
                .unwrap(),
            client
                .post(format!("{base}/backup"))
                .body(b"data".to_vec())
                .send()
                .await
                .unwrap(),
        ] {
            assert_eq!(resp.status(), 401);
        }

        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    // -----------------------------------------------------------------------
    // Receipt OCR pipeline
    //
    // These exercise the request/response and persistence contract. The model
    // call itself is not mocked: `receipt_ocr_live_gemini` covers it and only
    // runs when `MAIA_TEST_GEMINI_KEY` is set.
    // -----------------------------------------------------------------------

    /// Spins up a server on a temp DB with a (fake) model key so `state.ocr` is
    /// populated, and returns the temp dir so the caller can clean up.
    async fn start_receipt_ocr_server(
        model_key: Option<&str>,
    ) -> (u16, tokio::task::JoinHandle<()>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("maia-test-ocr-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("maia.db");
        let mut config =
            crate::config::Config::new(db_path, "test-key".to_string()).with_bind_addr("0.0.0.0:0");
        if let Some(k) = model_key {
            config = config.with_model(k, "gemini-2.5-flash");
        }
        let pool = crate::db::init_db(&config.db_path).unwrap();
        if model_key.is_some() {
            crate::ai_setup::route_for_tests(
                &pool.get().unwrap(),
                &config,
                &[
                    ("receipt_ocr", &["gemini"]),
                    ("receipt_matching", &["gemini"]),
                    ("statement_extraction", &["gemini"]),
                ],
            );
        }
        let (port, handle) = crate::server::start_test_server_with_config(config, pool).await;
        (port, handle, dir)
    }

    fn ocr_form(id: &str, bytes: &[u8], mime: &str) -> reqwest::multipart::Form {
        let part = reqwest::multipart::Part::bytes(bytes.to_vec())
            .file_name(format!("{id}.jpg"))
            .mime_str(mime)
            .unwrap();
        reqwest::multipart::Form::new()
            .text("receiptId", id.to_string())
            .part("picture", part)
    }

    #[tokio::test]
    async fn receipt_ocr_upload_requires_auth() {
        let (port, handle, dir) = start_receipt_ocr_server(Some("fake-key")).await;
        let client = reqwest::Client::new();
        let resp = client
            .post(format!("http://127.0.0.1:{port}/receipt-pictures/upload"))
            .multipart(ocr_form("r-auth", b"\xff\xd8\xff", "image/jpeg"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 401);
        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn receipt_ocr_without_model_key_is_503() {
        let (port, handle, dir) = start_receipt_ocr_server(None).await;
        let client = reqwest::Client::new();
        let resp = client
            .post(format!("http://127.0.0.1:{port}/receipt-pictures/upload"))
            .header("Authorization", "Bearer test-key")
            .multipart(ocr_form("r-nokey", b"\xff\xd8\xff", "image/jpeg"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 503);
        let body: serde_json::Value = resp.json().await.unwrap();
        assert!(
            body["message"]
                .as_str()
                .unwrap()
                .contains("no strategy reads receipts"),
            "unexpected body {body}"
        );
        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn receipt_ocr_upload_persists_image_and_row() {
        let (port, handle, dir) = start_receipt_ocr_server(Some("fake-key")).await;
        let client = reqwest::Client::new();
        // A PNG payload, so the stored extension follows the declared MIME.
        let png = b"\x89PNG\r\n\x1a\nfake".to_vec();
        let resp = client
            .post(format!("http://127.0.0.1:{port}/receipt-pictures/upload"))
            .header("Authorization", "Bearer test-key")
            .multipart(ocr_form("r-persist", &png, "image/png"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 202);
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(body["id"], "r-persist");
        assert_eq!(body["status"], "parsing");

        // Image is on disk under the DB directory, and the row points at it
        // with a *relative* path so no server layout leaks to clients.
        let stored = dir.join("receipt_pictures").join("r-persist.png");
        assert!(stored.exists(), "expected {} to exist", stored.display());
        assert_eq!(std::fs::read(&stored).unwrap(), png);

        let pool = crate::db::init_db(&dir.join("maia.db")).unwrap();
        let conn = pool.get().unwrap();
        let row: (String, i64, i64) = conn
            .query_row(
                "SELECT remote_path, upload_status, parsed FROM receipts WHERE id = 'r-persist'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(row.0, "receipt_pictures/r-persist.png");
        assert_eq!(row.1, 4, "expected upload_status parsing(4)");
        assert_eq!(row.2, 0, "parsed must start false");
        drop(conn);
        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn receipt_ocr_parse_and_picture_endpoints() {
        let (port, handle, dir) = start_receipt_ocr_server(Some("fake-key")).await;
        let client = reqwest::Client::new();
        let resp = client
            .post(format!("http://127.0.0.1:{port}/receipt-pictures/upload"))
            .header("Authorization", "Bearer test-key")
            .multipart(ocr_form("r-poll", b"\xff\xd8\xff", "image/jpeg"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 202);

        // The image is served back byte-for-byte.
        let resp = client
            .get(format!(
                "http://127.0.0.1:{port}/receipt-pictures/r-poll/picture"
            ))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(
            resp.headers()["content-type"].to_str().unwrap(),
            "image/jpeg"
        );
        assert_eq!(resp.bytes().await.unwrap().as_ref(), b"\xff\xd8\xff");

        // The parse eventually reaches a terminal state. The fake key means the
        // upstream call fails, which lands in `error` — the point is that the
        // row always stops being `parsing`.
        let mut status = String::new();
        for _ in 0..60 {
            let body: serde_json::Value = client
                .get(format!(
                    "http://127.0.0.1:{port}/receipt-pictures/r-poll/parse"
                ))
                .header("Authorization", "Bearer test-key")
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            status = body["status"].as_str().unwrap().to_string();
            if status == "error" || status == "parsed" {
                assert_eq!(body["id"], "r-poll");
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        assert!(
            status == "error" || status == "parsed",
            "parse never left `parsing`, last status {status}"
        );

        // Unknown ids 404 rather than erroring.
        let resp = client
            .get(format!(
                "http://127.0.0.1:{port}/receipt-pictures/nope/parse"
            ))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 404);
        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn receipt_ocr_rejects_bad_input() {
        let (port, handle, dir) = start_receipt_ocr_server(Some("fake-key")).await;
        let client = reqwest::Client::new();

        // No `picture` part at all.
        let form = reqwest::multipart::Form::new().text("receiptId", "r-empty".to_string());
        let resp = client
            .post(format!("http://127.0.0.1:{port}/receipt-pictures/upload"))
            .header("Authorization", "Bearer test-key")
            .multipart(form)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 400);

        // An empty picture part.
        let form = reqwest::multipart::Form::new()
            .text("receiptId", "r-empty2".to_string())
            .part(
                "picture",
                reqwest::multipart::Part::bytes(Vec::new())
                    .file_name("r-empty2.jpg")
                    .mime_str("image/jpeg")
                    .unwrap(),
            );
        let resp = client
            .post(format!("http://127.0.0.1:{port}/receipt-pictures/upload"))
            .header("Authorization", "Bearer test-key")
            .multipart(form)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 400);

        // A `receiptId` that would escape the picture directory.
        let resp = client
            .post(format!("http://127.0.0.1:{port}/receipt-pictures/upload"))
            .header("Authorization", "Bearer test-key")
            .multipart(ocr_form("../../escape", b"\xff\xd8\xff", "image/jpeg"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 400);

        // And the traversal target was not created.
        assert!(!dir.parent().unwrap().join("escape.jpg").exists());
        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn receipt_push_preserves_archive_state() {
        // A phone push must not wipe archive bookkeeping recorded by the
        // desktop: the legacy handler's ON CONFLICT clause lists columns
        // explicitly, so archived_* are left alone.
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute(
                "INSERT INTO receipts (id, local_path, upload_status, parsed, created_at, archived_path, archived_at)
                 VALUES ('r-arch', '/tmp/a.jpg', 2, 1, 1000, 'receipts_archive/r-arch', 5000)",
                [],
            )
            .unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let payload = serde_json::json!({"receipts":[{"id":"r-arch","localPath":"/tmp/a.jpg","remotePath":"receipt_pictures/r-arch.jpg","uploadStatus":2,"parsed":true,"createdAt":1000}]});
        let resp = client
            .post(format!("http://127.0.0.1:{port}/receipt-pictures"))
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let conn = pool.get().unwrap();
        let (arch_path, arch_at): (Option<String>, Option<i64>) = conn
            .query_row(
                "SELECT archived_path, archived_at FROM receipts WHERE id='r-arch'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(arch_path.as_deref(), Some("receipts_archive/r-arch"));
        assert_eq!(arch_at, Some(5000));
        drop(conn);
        handle.abort();
    }

    #[tokio::test]
    async fn receipt_push_stores_relative_remote_path() {
        // `remote_path` reaches the phone via `pull_receipts`, so it must stay
        // relative rather than leaking the server's absolute directory.
        let dir = std::env::temp_dir().join(format!("maia-test-rel-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("maia.db");
        let config = crate::config::Config::new(db_path.clone(), "test-key".to_string())
            .with_bind_addr("0.0.0.0:0");
        let pool = crate::db::init_db(&config.db_path).unwrap();
        let (port, handle) =
            crate::server::start_test_server_with_config(config, pool.clone()).await;

        // Exercise the multipart branch: `receipt` JSON field + `picture` bytes.
        let boundary = "----maiaTestBoundary";
        let body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"receipt\"\r\n\r\n\
             {}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"picture\"; filename=\"r-rel.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n{}\r\n--{boundary}--\r\n",
            serde_json::json!({
                "id": "r-rel",
                "localPath": "/phone/path/r-rel.jpg",
                "uploadStatus": 2,
                "parsed": false,
                "createdAt": 1000
            }),
            "JPEGDATA"
        );
        let client = reqwest::Client::new();
        let resp = client
            .post(format!("http://127.0.0.1:{port}/receipt-pictures"))
            .header("Authorization", "Bearer test-key")
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);

        let conn = pool.get().unwrap();
        let remote: Option<String> = conn
            .query_row(
                "SELECT remote_path FROM receipts WHERE id='r-rel'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        drop(conn);

        let remote = remote.expect("remote_path should be set by the multipart branch");
        assert_eq!(remote, "receipt_pictures/r-rel.jpg");
        assert!(
            !std::path::Path::new(&remote).is_absolute(),
            "remote_path must not be absolute: {remote}"
        );
        assert!(!remote.contains(std::env::temp_dir().to_string_lossy().as_ref()));
        assert!(dir.join("receipt_pictures").join("r-rel.jpg").exists());

        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Live domain-logic check for the OCR pipeline, calling the vision model
    /// directly. Deliberately excludes the DB and the axum endpoints: this
    /// covers only the conversion chain (image bytes → base64 → Gemini → JSON
    /// text → `ParsedReceipt`), so a failure points at the model, the prompt or
    /// the schema rather than at request plumbing.
    ///
    /// Ignored by default because it needs a real key and costs one API call:
    /// ```sh
    /// GEMINI_API_KEY=... cargo test -p maia receipt_ocr_live -- --ignored --nocapture
    /// ```
    /// Requires a receipt image in `testdata/` — see
    /// `testdata/README.md`. That directory is gitignored.
    #[tokio::test]
    #[ignore = "needs a real Gemini key and a receipt image; run with --ignored --nocapture"]
    async fn receipt_ocr_live_gemini() {
        /// Hardcoded input, relative to this crate; change here for a different
        /// filename. Anchored to the manifest because `cargo test` runs with the
        /// crate directory as CWD, not the workspace root.
        const RECEIPT_IMAGE: &str = "testdata/receipt.jpg";
        const MODEL: &str = ai::DEFAULT_GEMINI_MODEL;

        let key = ["GEMINI_API_KEY", "MAIA_TEST_GEMINI_KEY"]
            .into_iter()
            .find_map(|name| std::env::var(name).ok().filter(|v| !v.trim().is_empty()))
            .unwrap_or_else(|| {
                panic!("set GEMINI_API_KEY (or MAIA_TEST_GEMINI_KEY) to run the live OCR test")
            });

        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(RECEIPT_IMAGE);
        assert!(
            path.exists(),
            "receipt image not found at {} — see testdata/README.md",
            path.display()
        );
        let bytes = std::fs::read(&path).expect("read receipt image");
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_else(|| "jpg".to_string());
        let mime = crate::handlers::media::content_type_for_ext(&ext);
        println!("input: {} ({} bytes, {mime})", path.display(), bytes.len());

        use crate::receipt_ocr::ParsedReceipt;
        use ai::Vllm;
        let model = ai::Model::with_model(key, MODEL.to_string());

        // The whole conversion: bytes → base64 → Gemini → JSON text → struct.
        let parsed = match model
            .extract_image_bytes::<ParsedReceipt>(bytes, mime)
            .await
        {
            Ok(Some(p)) => p,
            Ok(None) => panic!("model returned no content for {}", path.display()),
            Err(e) => panic!("model call failed for {}: {e:?}", path.display()),
        };

        // Fields the mobile draft builder reads out of this map.
        assert!(
            !parsed.merchant.trim().is_empty(),
            "merchant is empty; got {parsed:?}"
        );
        assert!(
            !parsed.currency.trim().is_empty(),
            "currency is empty; got {parsed:?}"
        );
        assert!(parsed.total > 0.0, "total is not positive; got {parsed:?}");
        assert!(
            !parsed.date.trim().is_empty(),
            "date is empty; got {parsed:?}"
        );

        // Round-trip through JSON: these are the exact keys the client depends
        // on, and the pre-rename names must stay gone.
        let json = serde_json::to_value(&parsed).expect("serialise parsed receipt");
        assert!(json.get("merchant").is_some(), "missing `merchant`: {json}");
        assert!(json.get("items").is_some(), "missing `items`: {json}");
        assert!(json.get("store").is_none(), "legacy `store` leaked: {json}");
        assert!(
            json.get("products").is_none(),
            "legacy `products` leaked: {json}"
        );

        println!("parsed {} line item(s)", parsed.items.len());
        println!(
            "{}",
            serde_json::to_string_pretty(&json).expect("pretty-print parsed receipt")
        );
    }

    // -----------------------------------------------------------------------
    // Domain-logic conversion chain, against a stub Gemini.
    //
    // These two are NOT ignored: they run in the default suite and need no API
    // key or network. They cover the same conversion the live test does —
    // bytes → base64 → request JSON → response JSON text → `ParsedReceipt` —
    // plus the rejected-key path, by pointing `ai::Model::with_base_url` at a
    // local server that imitates Gemini's envelopes.
    // -----------------------------------------------------------------------

    /// Starts a stub Gemini and returns its base URL plus a handle to abort.
    async fn stub_gemini(
        status: axum::http::StatusCode,
        body: serde_json::Value,
    ) -> (String, tokio::task::JoinHandle<()>) {
        async fn handler(
            axum::extract::State(state): axum::extract::State<(
                axum::http::StatusCode,
                serde_json::Value,
            )>,
        ) -> impl axum::response::IntoResponse {
            let (status, body) = state;
            (status, axum::Json(body))
        }
        // The client appends `/interactions` to the base URL; a fallback keeps
        // the stub indifferent to the exact path.
        let app = axum::Router::new()
            .fallback(axum::routing::post(handler))
            .with_state((status, body));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://127.0.0.1:{port}"), handle)
    }

    #[tokio::test]
    async fn receipt_ocr_converts_gemini_response_into_parsed_receipt() {
        use crate::receipt_ocr::ParsedReceipt;
        use ai::Vllm;

        // The JSON the model is expected to emit, embedded as the text part.
        let inner = serde_json::json!({
            "merchant": "Carrefour",
            "date": "2026-08-15 14:30:00",
            "total": 42.75,
            "currency": "EUR",
            "items": [{"name": "Milk", "price": 1.2, "currency": "EUR"}],
            "discounts": [{"description": "loyalty", "amount": 2.0}]
        });
        let (base_url, handle) = stub_gemini(
            axum::http::StatusCode::OK,
            serde_json::json!({
                "id": "v1_stub",
                "object": "interaction",
                "model": "gemini-3.8-flash",
                "status": "completed",
                "steps": [
                    {"type": "thought", "signature": "sig"},
                    {"type": "model_output", "content": [{"type": "text", "text": inner.to_string()}]}
                ],
                "usage": {"total_input_tokens": 10, "total_output_tokens": 20, "total_tokens": 30}
            }),
        )
        .await;

        let model =
            ai::Model::with_base_url("test-key".into(), "gemini-2.5-flash".into(), base_url);
        let parsed = model
            .extract_image_bytes::<ParsedReceipt>(
                b"\xff\xd8\xffnot-a-real-jpeg".to_vec(),
                "image/jpeg",
            )
            .await
            .expect("call stub gemini")
            .expect("stub returned content");

        // Domain object is populated from the model's JSON text.
        assert_eq!(parsed.merchant, "Carrefour");
        assert_eq!(parsed.date, "2026-08-15 14:30:00");
        assert_eq!(parsed.total, 42.75);
        assert_eq!(parsed.currency, "EUR");
        assert_eq!(parsed.items.len(), 1);
        assert_eq!(parsed.items[0].name, "Milk");
        assert_eq!(parsed.discounts.len(), 1);
        assert_eq!(parsed.discounts[0].amount, 2.0);

        // And the keys the mobile draft builder reads are present, with the
        // pre-rename names absent.
        let json = serde_json::to_value(&parsed).unwrap();
        assert_eq!(json["merchant"], "Carrefour");
        assert!(json["items"].is_array());
        assert!(json.get("store").is_none());
        assert!(json.get("products").is_none());
        handle.abort();
    }

    #[tokio::test]
    async fn receipt_ocr_surfaces_gemini_rejection_instead_of_decode_error() {
        use crate::receipt_ocr::ParsedReceipt;
        use ai::Vllm;

        // Gemini answers a bad key with a non-2xx and an `error.message`
        // envelope. Decoding that as a success would hide the real cause.
        let (base_url, handle) = stub_gemini(
            axum::http::StatusCode::BAD_REQUEST,
            serde_json::json!({"error": {"code": 400, "message": "API key not valid. Please pass a valid API key.", "status": "INVALID_ARGUMENT"}}),
        )
        .await;

        let model = ai::Model::with_base_url("bad-key".into(), "gemini-2.5-flash".into(), base_url);
        let err = model
            .extract_image_bytes::<ParsedReceipt>(b"\xff\xd8\xff".to_vec(), "image/jpeg")
            .await
            .expect_err("a 400 must not be reported as success");

        match err {
            ai::ModelError::Api {
                status,
                ref message,
                ..
            } => {
                assert_eq!(status, 400);
                assert!(
                    message.contains("API key not valid"),
                    "unexpected message: {message}"
                );
            }
            other => panic!("expected ModelError::Api, got {other:?}"),
        }
        handle.abort();
    }

    /// An OpenAI-compatible stub that answers each request with the next of
    /// [replies] (the last one repeats) and records every request body.
    async fn stub_openai(
        replies: Vec<(axum::http::StatusCode, serde_json::Value)>,
    ) -> (
        String,
        std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>>,
        tokio::task::JoinHandle<()>,
    ) {
        type Seen = std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>>;
        type Replies = std::sync::Arc<Vec<(axum::http::StatusCode, serde_json::Value)>>;
        async fn handler(
            axum::extract::State((replies, seen)): axum::extract::State<(Replies, Seen)>,
            uri: axum::http::Uri,
            axum::Json(body): axum::Json<serde_json::Value>,
        ) -> impl axum::response::IntoResponse {
            assert_eq!(uri.path(), "/v1/chat/completions");
            let n = {
                let mut seen = seen.lock().unwrap();
                seen.push(body);
                seen.len() - 1
            };
            let (status, body) = replies[n.min(replies.len() - 1)].clone();
            (status, axum::Json(body))
        }
        let seen: Seen = Default::default();
        let app = axum::Router::new()
            .fallback(axum::routing::post(handler))
            .with_state((std::sync::Arc::new(replies), seen.clone()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://127.0.0.1:{port}/v1"), seen, handle)
    }

    fn chat_reply(content: &str) -> serde_json::Value {
        serde_json::json!({ "choices": [{ "message": { "role": "assistant", "content": content } }] })
    }

    use maia_read::ai_setup::Logic;

    /// A receipt strategy of one-model steps [ids], as Settings adds it.
    fn strategy_for_tests(
        pool: &crate::db::DbPool,
        name: &str,
        logic: Logic,
        ids: &[&str],
    ) -> String {
        crate::ai_setup::add_strategy(
            &pool.get().unwrap(),
            crate::ai_setup::StrategyInput {
                kind: Some(maia_read::ai_setup::ReadKind::Receipt),
                name: name.into(),
                logic,
                steps: ids
                    .iter()
                    .map(|id| maia_read::ai_setup::Route {
                        model_id: id.to_string(),
                        ocr_model_id: None,
                        with_picture: true,
                    })
                    .collect(),
            },
            0,
        )
        .unwrap()
    }

    /// A service whose day's calls are used up refuses its model without
    /// asking it and without cooling it down; a local model in the same chain
    /// still answers.
    #[tokio::test]
    async fn a_used_up_budget_skips_cloud_models_and_local_ones_still_answer() {
        let (url, seen, _stub) = stub_openai(vec![(
            axum::http::StatusCode::OK,
            chat_reply(r#"{"ok":true}"#),
        )])
        .await;
        let limits = ai::Limits {
            services: [("api.example.invalid".to_string(), Some(0))].into(),
            ..ai::Limits::default()
        };
        let budget = std::sync::Arc::new(ai::Budget::new(limits, || "d".into(), None));
        let set = ai::ModelSet::new(&[
            openai_spec("cloud", "https://api.example.invalid/v1".into()),
            openai_spec("local", url),
        ])
        .with_budget(budget.clone());
        let chain = set.chain(&["cloud".into(), "local".into()], false);
        let out = chain
            .generate_json("s", "p", &serde_json::json!({"type": "object"}))
            .await
            .unwrap();
        assert_eq!(out.model.id, "local");
        assert_eq!(out.attempts.len(), 1);
        assert_eq!(out.attempts[0].failure, ai::Failure::BudgetUsed);
        assert!(out.attempts[0].error.contains(ai::BUDGET_USED));
        assert!(set.get("cloud").unwrap().ready(), "not cooled down");
        assert_eq!(
            seen.lock().unwrap().len(),
            1,
            "only the local model was asked"
        );
        assert!(
            out.attempts[0]
                .error
                .contains("api.example.invalid: 0 calls a day"),
            "{}",
            out.attempts[0].error
        );
        assert_eq!(budget.counts().total(), 0, "a local call is not counted");
    }

    /// The day's calls are kept in the database by model and service: a new
    /// budget (a restart) carries on from them. The limits come from the
    /// settings: 20 a service unless set, a model's own when set.
    #[test]
    fn the_days_cloud_calls_survive_a_restart_and_limits_come_from_the_settings() {
        let pool = crate::db::init_memory().unwrap();
        let ai = crate::ai_setup::Ai::load(&pool, &Default::default(), None).unwrap();
        assert_eq!(
            ai.budget.limits().service("openrouter.ai"),
            Some(20),
            "the default"
        );
        assert!(
            ai.budget
                .try_take("gemini", "generativelanguage.googleapis.com")
                .is_ok()
        );
        assert!(
            ai.budget
                .try_take("gemini", "generativelanguage.googleapis.com")
                .is_ok()
        );
        let again = crate::ai_setup::Ai::load(&pool, &Default::default(), None).unwrap();
        let counts = again.budget.counts();
        assert_eq!(counts.models["gemini"], 2);
        assert_eq!(counts.services["generativelanguage.googleapis.com"], 2);

        {
            let conn = pool.get().unwrap();
            crate::ai_setup::set_service_limit(&conn, "OpenRouter.ai", Some(3)).unwrap();
            crate::ai_setup::set_service_limit(&conn, "generativelanguage.googleapis.com", None)
                .unwrap();
            assert!(crate::ai_setup::set_service_limit(&conn, "a/b", Some(1)).is_err());
            conn.execute(
                "INSERT INTO ai_models (id, provider, model, vision, enabled, origin, created_at,
                                    updated_at, calls_per_day)
             VALUES ('flash', 'gemini', 'gemini-2.5-flash', 1, 1, 'user', 0, 0, 5)",
                [],
            )
            .unwrap();
        }
        let limits = crate::ai_setup::Ai::load(&pool, &Default::default(), None)
            .unwrap()
            .budget
            .limits();
        assert_eq!(limits.service("openrouter.ai"), Some(3));
        assert_eq!(limits.service("generativelanguage.googleapis.com"), None);
        assert_eq!(limits.service("api.openai.com"), Some(20));
        assert_eq!(limits.model("flash"), Some(5));
    }

    async fn rested_receipt(pool: &crate::db::DbPool, id: &str) -> (String, serde_json::Value) {
        for _ in 0..300 {
            let row: Option<(String, Option<String>)> = rusqlite::OptionalExtension::optional(
                pool.get().unwrap().query_row(
                    "SELECT state, last_failure FROM document_reads WHERE kind = 'receipt' AND key = ?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                ),
            )
            .unwrap();
            if let Some((state, failure)) = row
                && state != "queued"
                && state != "reading"
            {
                let failure = failure.map(|f| serde_json::from_str(&f).unwrap());
                return (state, failure.unwrap_or_default());
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("{id} is still being read");
    }

    /// A model that is resting is not asked when a receipt arrives, nor by the
    /// scheduled reading, which stops and counts the receipts as left; read by
    /// hand, it is.
    #[tokio::test]
    async fn a_resting_model_is_only_asked_by_hand() {
        let (url, seen, _stub) = stub_openai(vec![(
            axum::http::StatusCode::BAD_GATEWAY,
            serde_json::json!({"error": {"message": "no upstream"}}),
        )])
        .await;
        let dir = std::env::temp_dir().join(format!("maia-test-resting-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string())
            .with_bind_addr("0.0.0.0:0");
        config.models = vec![openai_spec("gemma", url)];
        let pool = crate::db::init_db(&config.db_path).unwrap();
        crate::ai_setup::route_for_tests(
            &pool.get().unwrap(),
            &config,
            &[("receipt_ocr", &["gemma"])],
        );
        let night = strategy_for_tests(&pool, "Night", Logic::First, &["gemma"]);
        read_receipts_with(&pool, &night);
        let state = crate::AppState::new(config.clone(), pool.clone());
        let (port, handle) =
            crate::server::start_test_server_with_config(config, pool.clone()).await;
        let client = reqwest::Client::new();
        let base = format!("http://127.0.0.1:{port}/receipt-pictures");
        let upload = async |id: &str| {
            let sent = client
                .post(format!("{base}/upload"))
                .header("Authorization", "Bearer test-key")
                .multipart(ocr_form(id, b"\xff\xd8\xff", "image/jpeg"))
                .send()
                .await
                .unwrap();
            assert_eq!(sent.status(), 202);
        };

        upload("r1").await;
        let (first, failure) = rested_receipt(&pool, "r1").await;
        assert_eq!(
            (first.as_str(), failure["reason"].as_str()),
            ("failed", Some("models"))
        );
        assert_eq!(seen.lock().unwrap().len(), 1);

        upload("r2").await;
        let (second, failure) = rested_receipt(&pool, "r2").await;
        assert_eq!(
            (second.as_str(), failure["reason"].as_str()),
            ("failed", Some("resting"))
        );
        assert!(failure["until"].as_i64().unwrap() > crate::db::server_time_ms());
        assert_eq!(seen.lock().unwrap().len(), 1, "not asked while it rests");

        // A server started now knows it from the database.
        let (jobs, _) =
            crate::handlers::receipt_ocr::queue_receipts(&state, vec!["r2".into()], &night);
        crate::handlers::receipt_ocr::run_strategy(
            state.clone(),
            jobs,
            crate::receipt_readings::Cause::Reread,
        )
        .await;
        assert_eq!(seen.lock().unwrap().len(), 2, "asked by hand");

        let state = crate::AppState::new(state.config.as_ref().clone(), pool.clone());
        let summary = read_what_is_left(&state, false).await;
        assert_eq!(summary["stopped"], "resting");
        assert_eq!(summary["left"], 2);
        assert_eq!(summary["read"], 0);
        assert_eq!(seen.lock().unwrap().len(), 2);
        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A read that failed is counted as failed, also when the receipt keeps an
    /// earlier reading that needs review.
    #[tokio::test]
    async fn the_scheduled_reading_counts_a_failed_read_as_failed() {
        let (url, _seen, _stub) = stub_openai(vec![(
            axum::http::StatusCode::BAD_REQUEST,
            serde_json::json!({"error": {"message": "no"}}),
        )])
        .await;
        let dir = std::env::temp_dir().join(format!("maia-test-tally-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("receipt_pictures")).unwrap();
        std::fs::write(dir.join("receipt_pictures/r1.jpg"), b"\xff\xd8\xff").unwrap();
        let mut config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string());
        config.models = vec![openai_spec("gemma", url)];
        let pool = crate::db::init_db(&config.db_path).unwrap();
        crate::ai_setup::route_for_tests(&pool.get().unwrap(), &config, &[]);
        let night = strategy_for_tests(&pool, "Night", Logic::First, &["gemma"]);
        {
            let conn = pool.get().unwrap();
            conn.execute_batch(
                r#"INSERT INTO receipts (id, local_path, remote_path, upload_status, parsed, parsed_json, created_at, updated_at)
                     VALUES ('r1', '', 'receipt_pictures/r1.jpg', 2, 1,
                             '{"merchant":"Lidl","date":"","total":1.5,"currency":"EUR","items":[]}', 1, 1);
                   INSERT INTO document_reads (kind, key, state, updated_at)
                     VALUES ('receipt', 'r1', 'needs_review', 1);"#,
            )
            .unwrap();
        }
        read_receipts_with(&pool, &night);
        let state = crate::AppState::new(config, pool.clone());
        let summary = read_what_is_left(&state, false).await;
        assert_eq!(summary["failed"], 1, "{summary}");
        assert_eq!(summary["needsReview"], 0);
        assert_eq!(rested_receipt(&pool, "r1").await.0, "needs_review");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An upload whose picture could not be stored is refused and leaves the
    /// receipt unknown, so sending it again stores it. One the user corrected
    /// keeps the correction.
    #[tokio::test]
    async fn an_upload_is_accepted_only_with_its_picture_and_keeps_corrections() {
        let (port, handle, dir) = start_receipt_ocr_server(Some("fake-key")).await;
        let client = reqwest::Client::new();
        let upload = async || {
            client
                .post(format!("http://127.0.0.1:{port}/receipt-pictures/upload"))
                .header("Authorization", "Bearer test-key")
                .multipart(ocr_form("r1", b"\xff\xd8\xff", "image/jpeg"))
                .send()
                .await
                .unwrap()
                .status()
        };
        let pool = crate::db::init_db(&dir.join("maia.db")).unwrap();
        // A file where the picture folder should be: nothing can be stored.
        let folder = dir.join("receipt_pictures");
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::write(&folder, b"").unwrap();
        assert_eq!(upload().await, 500);
        let known: i64 = pool
            .get()
            .unwrap()
            .query_row(
                "SELECT (SELECT count(*) FROM receipts) + (SELECT count(*) FROM document_reads)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(known, 0, "nothing is left behind");

        std::fs::remove_file(&folder).unwrap();
        assert_eq!(upload().await, 202);
        assert!(folder.join("r1.jpg").exists());
        rested_receipt(&pool, "r1").await;

        let corrected =
            r#"{"merchant":"Mine","date":"2026-11-01","total":1.5,"currency":"EUR","items":[]}"#;
        {
            let conn = pool.get().unwrap();
            conn.execute(
                "UPDATE receipts SET parsed = 1, parsed_json = ?1 WHERE id = 'r1'",
                [corrected],
            )
            .unwrap();
            conn.execute(
                "UPDATE document_reads SET state = 'settled', current_reading_id = 'corrected'",
                [],
            )
            .unwrap();
        }
        std::fs::remove_file(folder.join("r1.jpg")).unwrap();
        for _ in 0..2 {
            assert_eq!(upload().await, 202);
            assert!(folder.join("r1.jpg").exists(), "a lost picture comes back");
            let json: String = pool
                .get()
                .unwrap()
                .query_row("SELECT parsed_json FROM receipts", [], |r| r.get(0))
                .unwrap();
            assert_eq!(json, corrected);
        }
        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The scheduled reading reads failed, needing review and never read
    /// receipts with its strategy; settled and confirmed ones are left; a
    /// closed window starts nothing; a second run reads nothing again.
    #[tokio::test]
    async fn the_scheduled_reading_reads_what_is_left_once_per_strategy() {
        let good = r#"{"merchant":"Lidl","date":"2026-11-01","total":1.5,"currency":"EUR","items":[{"name":"Bread","price":1.5,"currency":"EUR"}]}"#;
        let (url, seen, _stub) =
            stub_openai(vec![(axum::http::StatusCode::OK, chat_reply(good))]).await;
        let dir = crate::Scratch::new("scheduled");
        std::fs::create_dir_all(dir.join("receipt_pictures")).unwrap();
        let ids = ["new", "failed", "review", "settled", "confirmed"];
        for id in ids {
            std::fs::write(
                dir.join(format!("receipt_pictures/{id}.jpg")),
                b"\xff\xd8\xff",
            )
            .unwrap();
        }
        let mut config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string());
        config.models = vec![openai_spec("gemma", url)];
        let pool = crate::db::init_db(&config.db_path).unwrap();
        crate::ai_setup::route_for_tests(&pool.get().unwrap(), &config, &[]);
        let night = strategy_for_tests(&pool, "Night", Logic::First, &["gemma"]);
        {
            let conn = pool.get().unwrap();
            for id in ids {
                conn.execute(
                    "INSERT INTO receipts (id, local_path, remote_path, upload_status, parsed, created_at, updated_at)
                     VALUES (?1, '', ?2, 2, 0, 1, 1)",
                    rusqlite::params![id, format!("receipt_pictures/{id}.jpg")],
                )
                .unwrap();
            }
            conn.execute_batch(
                "UPDATE receipts SET confirmed_at = 1 WHERE id = 'confirmed';
                 INSERT INTO document_reads (kind, key, state, updated_at) VALUES
                    ('receipt', 'failed', 'failed', 1), ('receipt', 'review', 'needs_review', 1),
                    ('receipt', 'settled', 'settled', 1), ('receipt', 'confirmed', 'locked', 1);",
            )
            .unwrap();
        }
        read_receipts_with(&pool, &night);
        let state = crate::AppState::new(config, pool.clone());

        // Its window opens while the real clock is outside it: it starts none.
        let closed = read_what_is_left(&state, true).await;
        assert_eq!(closed["stopped"], "windowClosed", "{closed}");
        assert_eq!(closed["chosen"], 3);
        assert_eq!(closed["left"], 3);
        assert_eq!(closed["read"], 0);
        assert!(seen.lock().unwrap().is_empty());

        let first = read_what_is_left(&state, false).await;
        assert_eq!(first["stopped"], serde_json::Value::Null);
        let receipts = &first;
        assert_eq!(receipts["strategy"], "Night");
        assert_eq!(
            (receipts["chosen"].as_u64(), receipts["read"].as_u64()),
            (Some(3), Some(3))
        );
        assert_eq!(seen.lock().unwrap().len(), 3);
        let causes: Vec<String> = pool
            .get()
            .unwrap()
            .prepare("SELECT DISTINCT cause FROM receipt_readings")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(causes, ["scheduled"]);

        let second = read_what_is_left(&state, false).await;
        assert_eq!(second["chosen"], 0, "read once per strategy");
        assert_eq!(seen.lock().unwrap().len(), 3);
    }

    /// Sets "Read what is left" to read receipts with [strategy], in a window
    /// of an hour starting 12 hours from now, so it is closed now.
    fn read_receipts_with(pool: &crate::db::DbPool, strategy: &str) {
        let conn = pool.get().unwrap();
        let mut w = crate::workflows::get(&conn, crate::db::READ_WHAT_IS_LEFT)
            .unwrap()
            .unwrap();
        let later = chrono::Local::now() + chrono::Duration::hours(12);
        w.enabled = true;
        w.triggers = vec![crate::workflows::Trigger::Daily {
            window: crate::workflows::Window {
                start: later.format("%H:00").to_string(),
                end: (later + chrono::Duration::hours(1)).format("%H:00").to_string(),
            },
        }];
        w.steps = vec![crate::workflows::StepCall {
            step: "read_receipts".into(),
            settings: serde_json::json!({ "strategy": strategy }),
        }];
        crate::workflows::save(&conn, &w, crate::db::server_time_ms()).unwrap();
    }

    /// Runs "Read what is left" through the engine, by hand or, with
    /// [window], as its window opening (while the real clock is outside it):
    /// the `read_receipts` step's summary.
    async fn read_what_is_left(state: &crate::AppState, window: bool) -> serde_json::Value {
        let at = if window {
            chrono::Local::now() + chrono::Duration::hours(12)
        } else {
            assert!(state.workflows.request(crate::db::READ_WHAT_IS_LEFT));
            chrono::Local::now()
        };
        for run in crate::workflows::engine::tick(state, at).unwrap() {
            run.await.unwrap();
        }
        let (summary, error): (Option<String>, Option<String>) = state
            .db
            .get()
            .unwrap()
            .query_row(
                "SELECT summary_json, error FROM workflow_runs WHERE workflow_id = ?1
                  ORDER BY rowid DESC LIMIT 1",
                [crate::db::READ_WHAT_IS_LEFT],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let summary: serde_json::Value =
            serde_json::from_str(&summary.unwrap_or_else(|| panic!("the run failed: {error:?}")))
                .unwrap();
        summary["steps"][0]["summary"].clone()
    }

    /// A state whose receipt matching is model [id] at [url], with Lidl's
    /// products MLIJEKO, DOMESTOS, JOGURT and KEKSI open (no category,
    /// brand, package or ingredient), one complete product, the ingredient
    /// Milk, and the workflow `match-model` running `match_model`.
    fn match_model_state(
        id: &str,
        url: String,
        settings: serde_json::Value,
        limit: Option<u32>,
    ) -> crate::AppState {
        let pool = crate::db::init_memory().unwrap();
        let mut config = crate::config::Config::default();
        config.models = vec![openai_spec(id, url)];
        {
            let conn = pool.get().unwrap();
            crate::ai_setup::route_for_tests(&conn, &config, &[("receipt_matching", &[id])]);
            if let Some(n) = limit {
                crate::ai_setup::set_service_limit(&conn, "api.example.invalid", Some(n)).unwrap();
            }
            conn.execute_batch(
                "DELETE FROM workflows;
                 INSERT INTO stores (id, name, created_at, updated_at) VALUES ('lidl', 'Lidl', 1, 1);
                 INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at)
                     VALUES ('milk', 'Milk', 1, 1, 1, 1, 1, 1);
                 INSERT INTO products (id, store_id, name, created_at, updated_at) VALUES
                     ('prod-milk', 'lidl', 'MLIJEKO 1L', 1, 1), ('prod-cleaner', 'lidl', 'DOMESTOS', 2, 2),
                     ('prod-yogurt', 'lidl', 'JOGURT', 3, 3), ('prod-biscuits', 'lidl', 'KEKSI', 4, 4);
                 INSERT INTO products (id, store_id, name, brand, category, package_amount, package_unit, package_count, created_at, updated_at)
                     VALUES ('prod-done', 'lidl', 'SAPUN', 'Dove', 'hygiene', 100, 'g', 1, 5, 5);",
            )
            .unwrap();
            crate::workflows::save(
                &conn,
                &crate::workflows::Workflow {
                    id: "match-model".into(),
                    name: "Match with a model".into(),
                    enabled: true,
                    triggers: vec![crate::workflows::Trigger::Every { minutes: 1440 }],
                    conditions: Vec::new(),
                    steps: vec![crate::workflows::StepCall {
                        step: "match_model".into(),
                        settings,
                    }],
                    settings: serde_json::json!({}),
                    seeded: false,
                },
                1,
            )
            .unwrap();
        }
        crate::AppState::new(config, pool)
    }

    async fn match_model_run(state: &crate::AppState) -> serde_json::Value {
        assert!(state.workflows.request("match-model"));
        for run in crate::workflows::engine::tick(state, chrono::Local::now()).unwrap() {
            run.await.unwrap();
        }
        let (summary, error): (Option<String>, Option<String>) = state
            .db
            .get()
            .unwrap()
            .query_row(
                "SELECT summary_json, error FROM workflow_runs WHERE workflow_id = 'match-model'
                  ORDER BY rowid DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let summary: serde_json::Value =
            serde_json::from_str(&summary.unwrap_or_else(|| panic!("the run failed: {error:?}")))
                .unwrap();
        summary["steps"][0]["summary"].clone()
    }

    fn open_suggestions(state: &crate::AppState) -> Vec<(String, String, String)> {
        state
            .db
            .get()
            .unwrap()
            .prepare(
                "SELECT target_id, kind, value_json FROM suggestions WHERE state = 'open'
                  ORDER BY target_id, kind",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    /// One call about the shop's open products: what each lacks becomes a
    /// suggestion; an id, category or package that is not real is dropped
    /// and counted, as is an ingredient for what is not food. Each product
    /// asked is marked with its fingerprint, so a second run asks nothing.
    #[tokio::test]
    async fn match_model_suggests_what_a_product_lacks_and_drops_what_does_not_exist() {
        let answer = serde_json::json!({ "products": [
            { "id": "prod-milk", "category": "drink", "name": "Mlijeko 1 L", "brand": "Dukat", "package": "1L",
              "ingredient_id": "milk", "confidence": 0.9, "reason": "Fresh milk" },
            { "id": "prod-cleaner", "category": "household", "ingredient_id": "milk", "package": "big",
              "confidence": 0.8, "reason": "A cleaner" },
            { "id": "prod-yogurt", "category": "food", "ingredient_id": "ghost", "confidence": 0.7, "reason": "Yogurt" },
            { "id": "prod-biscuits", "category": "food", "new_ingredient": "Biscuits", "confidence": 0.6, "reason": "Biscuits" },
            { "id": "prod-nope", "category": "food", "confidence": 1, "reason": "Made up" },
        ]});
        let (url, seen, _stub) = stub_openai(vec![(
            axum::http::StatusCode::OK,
            chat_reply(&answer.to_string()),
        )])
        .await;
        let state = match_model_state("gemma", url, serde_json::json!({}), None);

        let first = match_model_run(&state).await;
        assert_eq!(
            (
                &first["asked"],
                &first["calls"],
                &first["suggested"],
                &first["dropped"],
                &first["left"]
            ),
            (
                &serde_json::json!(4),
                &serde_json::json!(1),
                &serde_json::json!(9),
                &serde_json::json!(4),
                &serde_json::json!(0)
            ),
            "{first}"
        );
        assert_eq!(seen.lock().unwrap().len(), 1);
        let prompt = seen.lock().unwrap()[0].to_string();
        assert!(
            prompt.contains("prod-milk") && !prompt.contains("prod-done"),
            "a complete product is not asked about"
        );
        let s = |t: &str, k: &str, v: &str| (t.to_string(), k.to_string(), v.to_string());
        assert_eq!(
            open_suggestions(&state),
            [
                s("prod-biscuits", "product.category", r#"{"value":"food"}"#),
                s(
                    "prod-biscuits",
                    "product.new_ingredient",
                    r#"{"value":"Biscuits"}"#
                ),
                s(
                    "prod-cleaner",
                    "product.category",
                    r#"{"value":"household"}"#
                ),
                s("prod-milk", "product.brand", r#"{"value":"Dukat"}"#),
                s("prod-milk", "product.category", r#"{"value":"drink"}"#),
                s(
                    "prod-milk",
                    "product.ingredient",
                    r#"{"ingredientId":"milk"}"#
                ),
                s("prod-milk", "product.name", r#"{"value":"Mlijeko 1 L"}"#),
                s("prod-milk", "product.package", r#"{"value":"1 l"}"#),
                s("prod-yogurt", "product.category", r#"{"value":"food"}"#),
            ]
        );
        let conn = state.db.get().unwrap();
        let (origin, model, fingerprint, run): (String, String, Option<String>, Option<String>) = conn
            .query_row(
                "SELECT origin, model, fingerprint, run_id FROM suggestions WHERE kind = 'product.brand'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            (origin.as_str(), Some(model.clone())),
            ("model", first["model"].as_str().map(String::from))
        );
        assert!(fingerprint.is_some() && run.is_some());
        let asked: i64 = conn
            .query_row(
                "SELECT count(*) FROM events WHERE kind = 'product.asked' AND run_id IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(asked, 4);
        assert!(
            conn.query_row(
                "SELECT count(*) FROM products WHERE brand IS NOT NULL AND id <> 'prod-done'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap()
                == 0,
            "nothing is applied"
        );
        drop(conn);

        // Asked already, as they are now: nothing.
        let second = match_model_run(&state).await;
        assert_eq!(
            (&second["asked"], &second["left"]),
            (&serde_json::json!(0), &serde_json::json!(0))
        );
        assert_eq!(seen.lock().unwrap().len(), 1);

        // A product whose values changed is a new question.
        state
            .db
            .get()
            .unwrap()
            .execute(
                "UPDATE products SET category = 'household' WHERE id = 'prod-cleaner'",
                [],
            )
            .unwrap();
        let third = match_model_run(&state).await;
        assert_eq!(third["asked"], 1, "{third}");
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    /// A run stopped after its calls (or by a restart) leaves the rest for
    /// the next one, which asks only about those.
    #[tokio::test]
    async fn match_model_carries_on_where_a_run_stopped() {
        let (url, seen, _stub) = stub_openai(vec![(
            axum::http::StatusCode::OK,
            chat_reply(r#"{"products":[]}"#),
        )])
        .await;
        let state = match_model_state(
            "gemma",
            url,
            serde_json::json!({ "batchSize": 3, "maxBatches": 1 }),
            None,
        );
        let first = match_model_run(&state).await;
        assert_eq!(
            (&first["asked"], &first["left"], &first["stopped"]),
            (
                &serde_json::json!(3),
                &serde_json::json!(1),
                &serde_json::json!("maxBatches")
            ),
            "{first}"
        );
        let second = match_model_run(&state).await;
        assert_eq!(
            (&second["asked"], &second["left"]),
            (&serde_json::json!(1), &serde_json::json!(0))
        );
        let prompts: Vec<String> = seen.lock().unwrap().iter().map(|b| b.to_string()).collect();
        assert_eq!(prompts.len(), 2);
        assert!(
            prompts[1].contains("prod-biscuits") && !prompts[1].contains("prod-milk"),
            "only the one left"
        );
    }

    /// With the day's cloud calls used up, nothing is asked and the run says so.
    #[tokio::test]
    async fn match_model_stops_when_the_days_cloud_calls_are_used_up() {
        let state = match_model_state(
            "cloud",
            "https://api.example.invalid/v1".into(),
            serde_json::json!({}),
            Some(0),
        );
        let out = match_model_run(&state).await;
        assert_eq!(
            (&out["asked"], &out["left"], &out["stopped"]),
            (
                &serde_json::json!(0),
                &serde_json::json!(4),
                &serde_json::json!("outOfBudget")
            ),
            "{out}"
        );
        assert!(open_suggestions(&state).is_empty());
    }
    /// A stub Open Food Facts answering every search with [body]; counts them.
    async fn stub_openfoodfacts(
        body: serde_json::Value,
    ) -> (
        String,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        tokio::task::JoinHandle<()>,
    ) {
        type Seen = std::sync::Arc<std::sync::Mutex<Vec<String>>>;
        async fn handler(
            axum::extract::State((body, seen)): axum::extract::State<(serde_json::Value, Seen)>,
            uri: axum::http::Uri,
        ) -> axum::Json<serde_json::Value> {
            assert_eq!(uri.path(), "/cgi/search.pl");
            seen.lock()
                .unwrap()
                .push(uri.query().unwrap_or_default().to_string());
            axum::Json(body)
        }
        let seen: Seen = Default::default();
        let app = axum::Router::new()
            .fallback(axum::routing::get(handler))
            .with_state((body, seen.clone()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://127.0.0.1:{port}"), seen, handle)
    }

    /// A state searching [url], with the workflow `off-lookup` running
    /// `lookup_openfoodfacts`, Lidl and products:
    /// - `prod-plant` "NUT.PLANT 350G", no brand, with a model's clean name
    ///   "Nutella Plant Based", brand "Ferrero" and new ingredient;
    /// - `prod-nutella` "NUTELLA" by Ferrero (many close hits);
    /// - `prod-milk` "MLIJEKO" by Dukat (no close hit);
    /// - `prod-short` "NUT 350": no brand, no clean name, not searched.
    fn openfoodfacts_state(url: String) -> crate::AppState {
        let pool = crate::db::init_memory().unwrap();
        let mut config = crate::config::Config::default();
        config.openfoodfacts_url = url;
        {
            let conn = pool.get().unwrap();
            conn.execute_batch(
                "DELETE FROM workflows;
                 INSERT INTO stores (id, name, created_at, updated_at) VALUES ('lidl', 'Lidl', 1, 1);
                 INSERT INTO products (id, store_id, name, brand, created_at, updated_at) VALUES
                     ('prod-plant', 'lidl', 'NUT.PLANT 350G', NULL, 1, 1),
                     ('prod-nutella', 'lidl', 'NUTELLA', 'Ferrero', 2, 2),
                     ('prod-milk', 'lidl', 'MLIJEKO', 'Dukat', 3, 3),
                     ('prod-short', 'lidl', 'NUT 350', NULL, 4, 4);",
            )
            .unwrap();
            for (kind, value) in [
                ("product.name", "Nutella Plant Based"),
                ("product.brand", "Ferrero"),
                ("product.new_ingredient", "Hazelnut spread"),
            ] {
                crate::suggestions::suggest(
                    &conn,
                    &crate::suggestions::New {
                        kind,
                        target_id: "prod-plant",
                        value,
                        confidence: Some(0.9),
                        reason: None,
                        origin: "model",
                        model: Some("gemma"),
                        fingerprint: None,
                        run_id: None,
                    },
                    1,
                )
                .unwrap()
                .unwrap();
            }
            crate::workflows::save(
                &conn,
                &crate::workflows::Workflow {
                    id: "off-lookup".into(),
                    name: "Look up".into(),
                    enabled: true,
                    triggers: vec![crate::workflows::Trigger::Every { minutes: 1440 }],
                    conditions: Vec::new(),
                    steps: vec![crate::workflows::StepCall {
                        step: "lookup_openfoodfacts".into(),
                        settings: serde_json::json!({}),
                    }],
                    settings: serde_json::json!({}),
                    seeded: false,
                },
                1,
            )
            .unwrap();
        }
        crate::AppState::new(config, pool)
    }

    async fn openfoodfacts_run(state: &crate::AppState) -> serde_json::Value {
        assert!(state.workflows.request("off-lookup"));
        for run in crate::workflows::engine::tick(state, chrono::Local::now()).unwrap() {
            run.await.unwrap();
        }
        let (summary, error): (Option<String>, Option<String>) = state
            .db
            .get()
            .unwrap()
            .query_row(
                "SELECT summary_json, error FROM workflow_runs WHERE workflow_id = 'off-lookup'
                  ORDER BY rowid DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let summary: serde_json::Value =
            serde_json::from_str(&summary.unwrap_or_else(|| panic!("the run failed: {error:?}")))
                .unwrap();
        summary["steps"][0]["summary"].clone()
    }

    /// The one close hit gives the barcode and package the product lacks
    /// (the brand is suggested already) and its nutrition becomes the new
    /// ingredient's draft; many close hits and none give nothing; a product
    /// with neither a brand nor a clean name is not searched. The answers
    /// are kept: a second run searches nothing.
    #[tokio::test]
    async fn openfoodfacts_one_close_hit_suggests_what_the_product_lacks() {
        let body: serde_json::Value =
            serde_json::from_str(include_str!("../fixtures/openfoodfacts/ferrero_nutella.json"))
                .unwrap();
        let (url, seen, _stub) = stub_openfoodfacts(body).await;
        let state = openfoodfacts_state(url);

        let first = openfoodfacts_run(&state).await;
        assert_eq!(
            (
                &first["searched"],
                &first["suggested"],
                &first["drafts"],
                &first["ambiguous"],
                &first["notFound"]
            ),
            (
                &serde_json::json!(3),
                &serde_json::json!(2),
                &serde_json::json!(1),
                &serde_json::json!(1),
                &serde_json::json!(1)
            ),
            "{first}"
        );
        let queries = seen.lock().unwrap().clone();
        assert!(
            queries[0].contains("search_terms=ferrero+nutella+plant+based"),
            "{queries:?}"
        );
        assert!(
            !queries
                .iter()
                .any(|q| q.contains("nut+350") || q.contains("terms=nut&"))
        );
        let conn = state.db.get().unwrap();
        let from_off: Vec<(String, String, String)> = conn
            .prepare(
                "SELECT target_id, kind, value_json FROM suggestions WHERE origin = 'openfoodfacts'
                  ORDER BY kind",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            from_off,
            [
                (
                    "prod-plant".to_string(),
                    "product.barcode".to_string(),
                    r#"{"value":"8000500426494"}"#.to_string()
                ),
                (
                    "prod-plant".to_string(),
                    "product.package".to_string(),
                    r#"{"value":"350 g"}"#.to_string()
                ),
            ]
        );
        let draft: serde_json::Value = serde_json::from_str(
            &conn
                .query_row(
                    "SELECT value_json FROM suggestions WHERE kind = 'product.new_ingredient'",
                    [],
                    |r| r.get::<_, String>(0),
                )
                .unwrap(),
        )
        .unwrap();
        assert_eq!(draft["value"], "Hazelnut spread");
        assert_eq!(draft["draft"]["barcode"], "8000500426494");
        assert_eq!(draft["draft"]["caloriesPer100g"], 534.0);
        // The same name again is not a second suggestion though it has a draft now.
        assert!(
            crate::suggestions::suggest(
                &conn,
                &crate::suggestions::New {
                    kind: "product.new_ingredient",
                    target_id: "prod-plant",
                    value: "Hazelnut spread",
                    confidence: None,
                    reason: None,
                    origin: "model",
                    model: None,
                    fingerprint: None,
                    run_id: None,
                },
                2,
            )
            .unwrap()
            .is_none()
        );
        drop(conn);

        let second = openfoodfacts_run(&state).await;
        assert_eq!(
            (&second["searched"], &second["cached"], &second["suggested"]),
            (
                &serde_json::json!(0),
                &serde_json::json!(3),
                &serde_json::json!(0)
            ),
            "{second}"
        );
        assert_eq!(seen.lock().unwrap().len(), 3);
    }

    /// Turned off, the step searches nothing.
    #[tokio::test]
    async fn openfoodfacts_turned_off_calls_nothing() {
        let (url, seen, _stub) = stub_openfoodfacts(serde_json::json!({"products": []})).await;
        let state = openfoodfacts_state(url);
        crate::openfoodfacts::set_lookup_enabled(&state.db.get().unwrap(), false).unwrap();
        let out = openfoodfacts_run(&state).await;
        assert_eq!(out["stopped"], "off", "{out}");
        assert!(seen.lock().unwrap().is_empty());
        crate::openfoodfacts::set_lookup_enabled(&state.db.get().unwrap(), true).unwrap();
        let on = openfoodfacts_run(&state).await;
        assert_eq!(on["searched"], 3, "{on}");
    }

    fn openai_spec(id: &str, base_url: String) -> ai::ModelSpec {
        ai::ModelSpec {
            id: id.into(),
            provider: ai::Provider::OpenAi,
            base_url: Some(base_url),
            model: "qwen2.5vl:7b".into(),
            api_key: String::new(),
            vision: true,
            max_concurrent: None,
            requests_per_minute: None,
        }
    }

    /// The first model rejects the key; the chain moves on, the second reads
    /// the receipt, and the result says which one did and why the first failed.
    #[tokio::test]
    async fn a_model_chain_falls_back_and_reports_who_answered() {
        use crate::receipt_ocr::ParsedReceipt;

        let (gemini_url, gemini) = stub_gemini(
            axum::http::StatusCode::BAD_REQUEST,
            serde_json::json!({"error": {"message": "API key not valid."}}),
        )
        .await;
        let receipt = serde_json::json!({
            "merchant": "Lidl", "date": "2026-11-01 10:00:00", "total": 3.5, "currency": "EUR",
            "items": [{"name": "Bread", "price": 3.5, "currency": "EUR"}], "discounts": []
        });
        let (openai_url, seen, openai) = stub_openai(vec![(
            axum::http::StatusCode::OK,
            chat_reply(&receipt.to_string()),
        )])
        .await;

        let chain = ai::ModelChain::new(vec![
            ai::Model::from_spec(&ai::ModelSpec {
                id: "gemini-flash".into(),
                provider: ai::Provider::Gemini,
                base_url: Some(gemini_url),
                model: "gemini-2.5-flash".into(),
                api_key: "bad".into(),
                vision: true,
                max_concurrent: None,
                requests_per_minute: None,
            }),
            ai::Model::from_spec(&openai_spec("local", openai_url)),
        ]);
        let generated = chain
            .extract_image_bytes::<ParsedReceipt>(b"\xff\xd8\xff".to_vec(), "image/png")
            .await
            .expect("the second model answers");

        assert_eq!(generated.value.merchant, "Lidl");
        assert_eq!(generated.model.to_string(), "local (qwen2.5vl:7b)");
        assert_eq!(generated.attempts.len(), 1);
        assert_eq!(generated.attempts[0].model.id, "gemini-flash");
        assert!(
            generated.attempts[0].error.contains("API key not valid"),
            "{:?}",
            generated.attempts
        );

        let request = &seen.lock().unwrap()[0];
        assert_eq!(request["model"], "qwen2.5vl:7b");
        assert_eq!(request["response_format"]["type"], "json_schema");
        let schema = request["response_format"]["json_schema"]["schema"].to_string();
        assert!(
            !schema.contains("propertyOrdering") && !schema.contains("nullable"),
            "Gemini's keywords are stripped: {schema}"
        );
        assert!(
            !schema.contains(r#""format":"enum""#),
            "Nvidia refuses the enum format: {schema}"
        );
        let sent = &request["response_format"]["json_schema"]["schema"];
        let keys: Vec<&String> = sent["properties"].as_object().unwrap().keys().collect();
        assert_eq!(keys[..3], ["merchant", "brand", "tax_id"], "reading order");
        assert_eq!(sent["required"].as_array().unwrap().len(), keys.len());
        assert_eq!(
            sent["properties"]["tax_id"]["type"],
            serde_json::json!(["string", "null"])
        );
        assert_eq!(
            sent["properties"]["items"]["items"]["required"],
            serde_json::json!([
                "name",
                "quantity",
                "unit",
                "unit_price",
                "package",
                "price",
                "discount",
                "vat_rate",
                "vat_code",
                "code",
                "kind",
                "currency"
            ])
        );
        let image = request["messages"][0]["content"][1]["image_url"]["url"]
            .as_str()
            .unwrap();
        assert!(image.starts_with("data:image/png;base64,"), "{image}");
        gemini.abort();
        openai.abort();
    }

    /// A short rate limit is waited out on the same model; a text question,
    /// which someone may be waiting for, falls back at once.
    #[tokio::test]
    async fn a_short_rate_limit_is_waited_out_when_reading_an_image() {
        use crate::receipt_ocr::ParsedReceipt;
        let busy = (
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            serde_json::json!({"error": {"message": "Please try again in 50ms"}}),
        );
        let reading =
            r#"{"merchant":"Lidl","date":"2026-11-01","total":1,"currency":"EUR","items":[]}"#;
        let ok = (axum::http::StatusCode::OK, chat_reply(reading));
        let (first_url, first_seen, first) = stub_openai(vec![
            busy.clone(),
            ok.clone(),
            busy.clone(),
            busy.clone(),
            busy,
        ])
        .await;
        let (second_url, second_seen, second) = stub_openai(vec![ok]).await;
        let chain = ai::ModelChain::new(vec![
            ai::Model::from_spec(&openai_spec("first", first_url)),
            ai::Model::from_spec(&openai_spec("second", second_url)),
        ]);
        let image =
            || chain.extract_image_bytes::<ParsedReceipt>(b"\xff\xd8\xff".to_vec(), "image/jpeg");

        let read = image().await.unwrap();
        assert_eq!(
            read.model.id, "first",
            "the better model read it after the wait"
        );
        assert_eq!(read.attempts.len(), 1);
        assert_eq!(read.attempts[0].failure, ai::Failure::RateLimited);

        let read = image().await.unwrap();
        assert_eq!(
            read.model.id, "second",
            "limited twice in a row, it falls back"
        );
        assert_eq!(read.attempts.len(), 2);

        let asked = first_seen.lock().unwrap().len();
        let answer = chain
            .generate_json("s", "p", &serde_json::json!({"type": "object"}))
            .await
            .unwrap();
        assert_eq!(answer.model.id, "second");
        assert_eq!(
            first_seen.lock().unwrap().len(),
            asked + 1,
            "asked once, not waited for"
        );
        assert_eq!(second_seen.lock().unwrap().len(), 2);
        first.abort();
        second.abort();
    }

    /// A model whose quota is used up is not asked first again, but is still
    /// there when every other model fails.
    #[tokio::test]
    async fn a_used_up_model_is_left_for_last() {
        let spent = (
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            serde_json::json!({"error": {"message": "Rate limit exceeded: free-models-per-day"}}),
        );
        let ok = (axum::http::StatusCode::OK, chat_reply(r#"{"ok": true}"#));
        let broken = (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            serde_json::json!({"error": {"message": "down"}}),
        );
        let (first_url, first_seen, first) = stub_openai(vec![spent, ok.clone()]).await;
        let (second_url, _, second) = stub_openai(vec![ok.clone(), ok, broken]).await;
        let chain = ai::ModelChain::new(vec![
            ai::Model::from_spec(&openai_spec("first", first_url)),
            ai::Model::from_spec(&openai_spec("second", second_url)),
        ]);
        let schema = serde_json::json!({"type": "object"});

        let one = chain.generate_json("s", "p", &schema).await.unwrap();
        assert_eq!(
            (one.model.id.as_str(), one.attempts[0].failure),
            ("second", ai::Failure::QuotaExhausted)
        );
        let two = chain.generate_json("s", "p", &schema).await.unwrap();
        assert_eq!(two.model.id, "second");
        assert!(two.attempts.is_empty(), "the used-up model was not asked");
        assert_eq!(first_seen.lock().unwrap().len(), 1);
        let three = chain.generate_json("s", "p", &schema).await.unwrap();
        assert_eq!(three.model.id, "first", "the last resort");
        first.abort();
        second.abort();
    }

    /// A model that cannot be reached cools down: it is skipped, asked only
    /// when every other model failed, and a restart remembers it. "Try now"
    /// puts it back in turn.
    #[tokio::test]
    async fn an_unreachable_model_cools_down_and_a_restart_remembers_it() {
        let down = (
            axum::http::StatusCode::BAD_GATEWAY,
            serde_json::json!({"error": {"message": "no upstream"}}),
        );
        let ok = (axum::http::StatusCode::OK, chat_reply(r#"{"ok": true}"#));
        let (first_url, first_seen, first) = stub_openai(vec![down, ok.clone()]).await;
        let (second_url, _, second) = stub_openai(vec![ok]).await;
        let specs = vec![
            openai_spec("first", first_url),
            openai_spec("second", second_url),
        ];
        let pool = crate::db::init_memory().unwrap();
        let ids = vec!["first".to_string(), "second".to_string()];
        let schema = serde_json::json!({"type": "object"});

        let set = crate::model_health::model_set(&specs, &pool);
        let one = set
            .chain(&ids, false)
            .generate_json("s", "p", &schema)
            .await
            .unwrap();
        assert_eq!(
            (one.model.id.as_str(), one.attempts[0].failure),
            ("second", ai::Failure::Api)
        );
        let status = set.get("first").unwrap().status();
        assert_eq!(
            (status.health.state, status.available),
            (ai::health::State::Cooling, false)
        );
        assert_eq!(
            status.health.cooling_until.unwrap() - status.health.updated_at,
            30_000
        );

        let restarted = crate::model_health::model_set(&specs, &pool);
        let two = restarted
            .chain(&ids, false)
            .generate_json("s", "p", &schema)
            .await
            .unwrap();
        assert!(
            two.attempts.is_empty(),
            "the cooling model was skipped after the restart"
        );
        assert_eq!(first_seen.lock().unwrap().len(), 1);

        restarted.get("first").unwrap().reset_health();
        let three = restarted
            .chain(&ids, false)
            .generate_json("s", "p", &schema)
            .await
            .unwrap();
        assert_eq!(three.model.id, "first", "back in turn after Try now");
        let stored = crate::model_health::load(&pool.get().unwrap()).unwrap();
        assert_eq!(stored[0].state, ai::health::State::Ok);
        first.abort();
        second.abort();
    }

    /// A refused key turns a model off until the key changes; it is still
    /// asked when nothing else answers.
    #[tokio::test]
    async fn a_refused_key_waits_for_a_new_key() {
        let refused = (
            axum::http::StatusCode::UNAUTHORIZED,
            serde_json::json!({"error": {"message": "bad key"}}),
        );
        let (url, seen, stub) = stub_openai(vec![refused]).await;
        let pool = crate::db::init_memory().unwrap();
        let mut spec = openai_spec("paid", url);
        spec.api_key = "old".into();
        let ids = vec!["paid".to_string()];
        let schema = serde_json::json!({"type": "object"});

        let set = crate::model_health::model_set(std::slice::from_ref(&spec), &pool);
        assert!(
            set.chain(&ids, false)
                .generate_json("s", "p", &schema)
                .await
                .is_err()
        );
        assert_eq!(
            set.get("paid").unwrap().status().health.state,
            ai::health::State::Disabled
        );
        assert!(
            set.chain(&ids, false)
                .generate_json("s", "p", &schema)
                .await
                .is_err()
        );
        assert_eq!(
            seen.lock().unwrap().len(),
            2,
            "alone, it is still the last resort"
        );

        let same_key = crate::model_health::model_set(std::slice::from_ref(&spec), &pool);
        assert_eq!(
            same_key.get("paid").unwrap().status().health.state,
            ai::health::State::Disabled
        );
        spec.api_key = "new".into();
        let new_key = crate::model_health::model_set(&[spec], &pool);
        assert_eq!(
            new_key.get("paid").unwrap().status().health.state,
            ai::health::State::Ok
        );
        stub.abort();
    }

    /// Two models on one local server (two Ollama models) are never asked at
    /// once, so the server never holds both in memory; a remote one is not held.
    #[tokio::test]
    async fn models_on_one_local_server_take_turns() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        #[derive(Clone, Default)]
        struct Load {
            now: Arc<AtomicUsize>,
            most: Arc<AtomicUsize>,
        }
        async fn answer(
            axum::extract::State(load): axum::extract::State<Load>,
        ) -> axum::Json<serde_json::Value> {
            load.most
                .fetch_max(load.now.fetch_add(1, SeqCst) + 1, SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(60)).await;
            load.now.fetch_sub(1, SeqCst);
            axum::Json(chat_reply(r#"{"ok": true}"#))
        }
        let load = Load::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = axum::Router::new()
            .fallback(axum::routing::post(answer))
            .with_state(load.clone());
        let stub = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let url = format!("http://127.0.0.1:{port}/v1");
        let mut b = openai_spec("b", url.clone());
        b.model = "glm-ocr:latest".into();
        let set = ai::ModelSet::new(&[openai_spec("a", url), b]);
        let (a_chain, b_chain) = (
            set.chain(&["a".to_string()], false),
            set.chain(&["b".to_string()], false),
        );
        let schema = serde_json::json!({"type": "object"});
        let (w, x, y, z) = tokio::join!(
            a_chain.generate_json("s", "p", &schema),
            b_chain.generate_json("s", "p", &schema),
            a_chain.generate_json("s", "p", &schema),
            b_chain.generate_json("s", "p", &schema),
        );
        assert!([w, x, y, z].iter().all(|r| r.is_ok()));
        assert_eq!(
            load.most.load(SeqCst),
            1,
            "one call at a time on the server, whichever model"
        );
        stub.abort();
    }

    /// A local model is unloaded (`keep_alive: 0` on Ollama's
    /// `/api/generate`) once a batch of calls to it is over: once, after the
    /// last of them, and not while a next call comes within the pause.
    #[tokio::test]
    async fn a_local_model_is_unloaded_once_its_batch_is_over() {
        use std::sync::{Arc, Mutex};
        type Log = Arc<Mutex<Vec<(String, serde_json::Value)>>>;
        async fn answer(
            axum::extract::State(log): axum::extract::State<Log>,
            uri: axum::http::Uri,
            axum::Json(body): axum::Json<serde_json::Value>,
        ) -> axum::Json<serde_json::Value> {
            log.lock().unwrap().push((uri.path().to_string(), body));
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            axum::Json(chat_reply(r#"{"ok": true}"#))
        }
        let log = Log::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = axum::Router::new()
            .fallback(axum::routing::post(answer))
            .with_state(log.clone());
        let stub = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let set = ai::ModelSet::new(&[openai_spec("a", format!("http://127.0.0.1:{port}/v1"))]);
        set.unload_idle_after(Some(std::time::Duration::from_millis(150)));
        let chain = set.chain(&["a".to_string()], false);
        let schema = serde_json::json!({"type": "object"});
        let unloads = |log: &Log| {
            log.lock()
                .unwrap()
                .iter()
                .filter(|(path, _)| path == "/api/generate")
                .map(|(_, body)| body.clone())
                .collect::<Vec<_>>()
        };

        let (x, y, z) = tokio::join!(
            chain.generate_json("s", "p", &schema),
            chain.generate_json("s", "p", &schema),
            chain.generate_json("s", "p", &schema),
        );
        assert!([x, y, z].iter().all(|r| r.is_ok()));
        assert!(unloads(&log).is_empty(), "not while the batch may go on");
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert_eq!(
            unloads(&log),
            vec![serde_json::json!({"model": "qwen2.5vl:7b", "keep_alive": 0})]
        );
        assert_eq!(
            log.lock().unwrap().last().unwrap().0,
            "/api/generate",
            "after the last call"
        );

        // A call that comes within the pause keeps it loaded.
        chain.generate_json("s", "p", &schema).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        chain.generate_json("s", "p", &schema).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert_eq!(unloads(&log).len(), 2, "one more unload, after both");
        stub.abort();
    }

    /// Each model takes its own number of calls at once, shared by every
    /// chain built from one set, and a slot is held only during the call: a
    /// receipt falling back to the second model frees the first for the next.
    #[tokio::test]
    async fn each_model_takes_its_own_number_of_calls_at_once() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        #[derive(Clone, Default)]
        struct Load {
            now: Arc<AtomicUsize>,
            most: Arc<AtomicUsize>,
        }
        async fn answer(
            axum::extract::State((load, reply, ms)): axum::extract::State<(Load, String, u64)>,
        ) -> axum::Json<serde_json::Value> {
            load.most
                .fetch_max(load.now.fetch_add(1, SeqCst) + 1, SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
            load.now.fetch_sub(1, SeqCst);
            axum::Json(chat_reply(&reply))
        }
        async fn serve(reply: &str, ms: u64) -> (String, Load, tokio::task::JoinHandle<()>) {
            let load = Load::default();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let app = axum::Router::new()
                .fallback(axum::routing::post(answer))
                .with_state((load.clone(), reply.to_string(), ms));
            (
                format!("http://127.0.0.1:{port}/v1"),
                load,
                tokio::spawn(async move {
                    let _ = axum::serve(listener, app).await;
                }),
            )
        }
        // The local model answers something unusable, so every read falls back.
        let (local_url, local, local_stub) = serve("not json", 80).await;
        let (remote_url, remote, remote_stub) = serve(r#"{"ok": true}"#, 300).await;
        let mut remote_spec = openai_spec("remote", remote_url);
        remote_spec.max_concurrent = Some(4);
        let specs = vec![openai_spec("local", local_url), remote_spec];
        assert_eq!(
            specs[0].effective_max_concurrent(),
            1,
            "a model on this machine takes one call"
        );
        let set = ai::ModelSet::new(&specs);
        let ids = vec!["local".to_string(), "remote".to_string()];
        let (ocr, matching) = (set.chain(&ids, false), set.chain(&ids, false));
        let schema = serde_json::json!({"type": "object"});

        let started = std::time::Instant::now();
        let (a, b, c, d) = tokio::join!(
            ocr.generate_json("s", "p", &schema),
            matching.generate_json("s", "p", &schema),
            ocr.generate_json("s", "p", &schema),
            matching.generate_json("s", "p", &schema),
        );
        let answers = [a, b, c, d];
        let elapsed = started.elapsed();
        assert!(
            answers
                .iter()
                .all(|a| a.as_ref().unwrap().model.id == "remote")
        );
        assert_eq!(
            local.most.load(SeqCst),
            1,
            "one call at a time across both chains"
        );
        assert!(
            remote.most.load(SeqCst) >= 2,
            "the remote model reads several while the local one is busy"
        );
        // Four local calls one after another (80 ms each), the last remote
        // call (300 ms) after them: about 620 ms. Holding the local slot
        // through the fallback would make it 4 × 380.
        assert!(
            elapsed < std::time::Duration::from_millis(1000),
            "{elapsed:?}"
        );
        local_stub.abort();
        remote_stub.abort();
    }

    /// A reading that misses a key field is read again by the better models,
    /// and the more complete reading becomes the current one; both are kept.
    #[tokio::test]
    async fn a_reading_that_misses_too_much_is_read_again_by_a_better_model() {
        let poor =
            r#"{"merchant":"Lidl","date":"2026-11-01","total":0,"currency":"EUR","items":[]}"#;
        let good = r#"{"merchant":"Lidl","date":"2026-11-01","total":1.5,"currency":"EUR","tax_id":"66089976432",
            "items":[{"name":"Bread","price":1.5,"currency":"EUR"}]}"#;
        let (local_url, _, local) =
            stub_openai(vec![(axum::http::StatusCode::OK, chat_reply(poor))]).await;
        let (better_url, better_seen, better) =
            stub_openai(vec![(axum::http::StatusCode::OK, chat_reply(good))]).await;
        let dir = std::env::temp_dir().join(format!("maia-test-escalate-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("receipt_pictures")).unwrap();
        std::fs::write(dir.join("receipt_pictures/r.jpg"), b"\xff\xd8\xff").unwrap();
        let mut config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string());
        config.models = vec![
            openai_spec("local", local_url),
            openai_spec("better", better_url),
        ];
        let pool = crate::db::init_db(&config.db_path).unwrap();
        crate::ai_setup::route_for_tests(
            &pool.get().unwrap(),
            &config,
            &[
                ("receipt_ocr", &["local"]),
                ("receipt_ocr_better", &["better"]),
            ],
        );
        pool.get().unwrap().execute_batch(
            "INSERT INTO receipts (id, local_path, remote_path, upload_status, parsed, created_at, updated_at, deleted_at) VALUES
                ('r', '', 'receipt_pictures/r.jpg', 4, 0, 1, 1, NULL);",
        ).unwrap();
        crate::handlers::receipt_ocr::resume_unfinished(&crate::AppState::new(
            config,
            pool.clone(),
        ));

        let row = || -> (i64, Option<String>) {
            pool.get()
                .unwrap()
                .query_row(
                    "SELECT upload_status, parsed_model FROM receipts WHERE id = 'r'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap()
        };
        for _ in 0..100 {
            if row().1.as_deref().is_some_and(|m| m.starts_with("better")) && row().0 != 4 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
        assert_eq!(row(), (2, Some("better (qwen2.5vl:7b)".to_string())));
        assert_eq!(better_seen.lock().unwrap().len(), 1);
        let readings = crate::receipt_readings::list(&pool.get().unwrap(), "r", true).unwrap();
        let causes: Vec<(&str, &str)> = readings
            .iter()
            .map(|r| (r.cause.as_str(), r.model_id.as_str()))
            .collect();
        assert_eq!(
            causes,
            [("resume", "better"), ("resume", "local")],
            "both readings are kept, newest first"
        );
        assert_eq!(readings[1].missing.as_ref().unwrap().missing_key, ["total"]);
        assert!(readings[0].missing.as_ref().unwrap().missing_key.is_empty());
        let conn = pool.get().unwrap();
        let row = crate::reads::load(&conn, crate::reads::Kind::Receipt, "r")
            .unwrap()
            .unwrap();
        // Better than the first, but it still misses address, payment, number and VAT.
        assert_eq!(row.state, crate::reads::State::NeedsReview);
        assert_eq!(
            row.current_reading_id.as_deref(),
            Some(readings[0].id.as_str()),
            "the better reading is current"
        );
        // Confirming while a model reads it is refused.
        conn.execute(
            "UPDATE document_reads SET state = 'reading' WHERE key = 'r'",
            [],
        )
        .unwrap();
        let state = crate::AppState::new(
            crate::config::Config::new(dir.join("maia.db"), "k".into()),
            pool.clone(),
        );
        let refused = crate::handlers::receipt_ocr::move_receipt(
            &state,
            &conn,
            "r",
            crate::reads::Event::Lock,
        );
        assert!(refused.unwrap_err().to_string().contains("being read"));
        local.abort();
        better.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Many receipts read with a strategy go step by step, so a local server
    /// loads each model once; with `every`, each receipt keeps every answer.
    #[tokio::test]
    async fn many_receipts_are_read_step_by_step() {
        use axum::response::IntoResponse;
        let good = r#"{"merchant":"Lidl","date":"2026-11-01","total":1.5,"currency":"EUR","items":[{"name":"Bread","price":1.5,"currency":"EUR"}]}"#;
        let (url, seen, stub) =
            stub_openai(vec![(axum::http::StatusCode::OK, chat_reply(good))]).await;
        let dir = std::env::temp_dir().join(format!("maia-test-batch-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("receipt_pictures")).unwrap();
        for id in ["r", "s"] {
            std::fs::write(
                dir.join(format!("receipt_pictures/{id}.jpg")),
                b"\xff\xd8\xff",
            )
            .unwrap();
        }
        let mut config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string());
        let mut glm = openai_spec("glm", url.clone());
        glm.model = "glm-ocr:latest".into();
        config.models = vec![openai_spec("gemma", url), glm];
        let pool = crate::db::init_db(&config.db_path).unwrap();
        crate::ai_setup::route_for_tests(
            &pool.get().unwrap(),
            &config,
            &[("receipt_ocr", &["gemma", "glm"])],
        );
        pool.get().unwrap().execute_batch(
            "INSERT INTO receipts (id, local_path, remote_path, upload_status, parsed, created_at, updated_at, deleted_at) VALUES
                ('r', '', 'receipt_pictures/r.jpg', 2, 0, 1, 1, NULL),
                ('s', '', 'receipt_pictures/s.jpg', 2, 0, 1, 1, NULL),
                ('gone', '', NULL, 2, 0, 1, 1, NULL);",
        ).unwrap();
        let every = strategy_for_tests(&pool, "Every", Logic::Every, &["gemma", "glm"]);
        let state = crate::AppState::new(config, pool.clone());
        let answer = crate::handlers::receipt_ocr::read_receipts(
            axum::extract::State(state),
            axum::Json(
                serde_json::from_value(
                    serde_json::json!({ "ids": ["r", "s", "gone"], "strategy": every }),
                )
                .unwrap(),
            ),
        )
        .await
        .into_response();
        assert_eq!(answer.status(), axum::http::StatusCode::ACCEPTED);
        let body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(answer.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(body["accepted"], serde_json::json!(["r", "s"]));
        assert_eq!(body["refused"][0]["id"], "gone");

        let busy = |id: &str| {
            crate::reads::load(&pool.get().unwrap(), crate::reads::Kind::Receipt, id)
                .unwrap()
                .is_some_and(|r| r.state.busy())
        };
        for _ in 0..200 {
            if !busy("r") && !busy("s") {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
        let asked: Vec<String> = seen
            .lock()
            .unwrap()
            .iter()
            .map(|b| b["model"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            asked,
            [
                "qwen2.5vl:7b",
                "qwen2.5vl:7b",
                "glm-ocr:latest",
                "glm-ocr:latest"
            ],
            "model by model"
        );
        for id in ["r", "s"] {
            assert!(!busy(id));
            let readings = crate::receipt_readings::list(&pool.get().unwrap(), id, true).unwrap();
            assert_eq!(readings.len(), 2, "{id}: one answer per model");
            assert!(
                readings
                    .iter()
                    .all(|r| r.cause == "reread" && r.outcome == "ok")
            );
        }
        stub.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Reading with each local model asks every one, keeps every answer, and
    /// makes the most complete one current; a model that fails is recorded too.
    #[tokio::test]
    async fn reading_with_each_model_keeps_every_answer_and_the_best_is_current() {
        use axum::response::IntoResponse;
        let poor =
            r#"{"merchant":"Lidl","date":"2026-11-01","total":0,"currency":"EUR","items":[]}"#;
        let good = r#"{"merchant":"Lidl","date":"2026-11-01","total":1.5,"currency":"EUR","tax_id":"66089976432",
            "items":[{"name":"Bread","price":1.5,"currency":"EUR"}]}"#;
        let (a_url, _, a) = stub_openai(vec![(axum::http::StatusCode::OK, chat_reply(poor))]).await;
        let (b_url, _, b) = stub_openai(vec![(axum::http::StatusCode::OK, chat_reply(good))]).await;
        let (c_url, _, c) = stub_openai(vec![(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            serde_json::json!({ "error": "down" }),
        )])
        .await;
        let dir = std::env::temp_dir().join(format!("maia-test-each-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("receipt_pictures")).unwrap();
        std::fs::write(dir.join("receipt_pictures/r.jpg"), b"\xff\xd8\xff").unwrap();
        let mut config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string());
        config.models = vec![
            openai_spec("a", a_url),
            openai_spec("b", b_url),
            openai_spec("c", c_url),
        ];
        let pool = crate::db::init_db(&config.db_path).unwrap();
        crate::ai_setup::route_for_tests(
            &pool.get().unwrap(),
            &config,
            &[("receipt_ocr", &["a", "b", "c"])],
        );
        pool.get().unwrap().execute_batch(
            "INSERT INTO receipts (id, local_path, remote_path, upload_status, parsed, created_at, updated_at, deleted_at) VALUES
                ('r', '', 'receipt_pictures/r.jpg', 2, 0, 1, 1, NULL);",
        ).unwrap();
        let every = strategy_for_tests(&pool, "Every", Logic::Every, &["a", "b", "c"]);
        let state = crate::AppState::new(config, pool.clone());
        let read = || {
            axum::Json(
                serde_json::from_value(serde_json::json!({ "ids": ["r"], "strategy": every }))
                    .unwrap(),
            )
        };
        let answer = crate::handlers::receipt_ocr::read_receipts(
            axum::extract::State(state.clone()),
            read(),
        )
        .await
        .into_response();
        assert_eq!(answer.status(), axum::http::StatusCode::ACCEPTED);

        let busy = || {
            crate::reads::load(&pool.get().unwrap(), crate::reads::Kind::Receipt, "r")
                .unwrap()
                .is_some_and(|r| r.state.busy())
        };
        for _ in 0..200 {
            if !busy() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
        assert!(!busy());
        let readings = crate::receipt_readings::list(&pool.get().unwrap(), "r", true).unwrap();
        let mut seen: Vec<(&str, &str, &str)> = readings
            .iter()
            .map(|r| (r.cause.as_str(), r.model_id.as_str(), r.outcome.as_str()))
            .collect();
        seen.sort();
        assert_eq!(seen.len(), 3, "{seen:?}");
        assert!(seen.iter().all(|(cause, _, _)| *cause == "reread"));
        assert_eq!(seen.iter().filter(|(_, _, o)| *o == "ok").count(), 2);
        let model: Option<String> = pool
            .get()
            .unwrap()
            .query_row(
                "SELECT parsed_model FROM receipts WHERE id = 'r'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(
            model.is_some_and(|m| m.starts_with("b ")),
            "the most complete is current"
        );
        let record = crate::reads::load(&pool.get().unwrap(), crate::reads::Kind::Receipt, "r")
            .unwrap()
            .unwrap();
        let current = readings.iter().find(|r| r.model_id == "b").unwrap();
        assert_eq!(
            record.current_reading_id.as_deref(),
            Some(current.id.as_str())
        );

        // While it is read, another read is refused.
        pool.get()
            .unwrap()
            .execute(
                "UPDATE document_reads SET state = 'reading' WHERE key = 'r'",
                [],
            )
            .unwrap();
        let again =
            crate::handlers::receipt_ocr::read_receipts(axum::extract::State(state), read())
                .await
                .into_response();
        let body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(again.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(
            body["refused"][0]["error"]
                .as_str()
                .unwrap()
                .contains("being read"),
            "{body}"
        );
        a.abort();
        b.abort();
        c.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A statement PDF: the local model's reading does not reconcile, so the
    /// better model reads it too; both answers are kept, the one that adds up
    /// is staged, and the user can stage the other one, or a merge, instead.
    #[tokio::test]
    async fn a_statement_keeps_every_model_reading_and_stages_the_chosen_one() {
        let dir = std::env::temp_dir().join(format!(
            "maia-test-statement-readings-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        // pdftotext stands in: it prints the March 2023 fixture (726.86 → 2,350.47).
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/statements/firstrade-2023-03.txt"
        );
        let script = dir.join("pdftotext");
        std::fs::write(&script, format!("#!/bin/sh\ncat '{fixture}'\n")).unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let pdf = dir.join("march.pdf");
        std::fs::write(&pdf, b"%PDF-1.4 march").unwrap();

        let missing = r#"{"transactions": []}"#;
        let wire = |amount: f64| {
            serde_json::json!({ "transactions": [{ "date": "2023-03-06", "action": "WIRE", "description": "Wire Funds Received", "credit": amount, "section": "funds" }] }).to_string()
        };
        let (local_url, _, local) =
            stub_openai(vec![(axum::http::StatusCode::OK, chat_reply(missing))]).await;
        let (better_url, _, better) = stub_openai(vec![(
            axum::http::StatusCode::OK,
            chat_reply(&wire(1623.61)),
        )])
        .await;
        let mut config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string())
            .with_bind_addr("127.0.0.1:0");
        config.pdftotext_bin = script.display().to_string();
        config.statements.store = dir.join("store");
        config.models = vec![
            openai_spec("local", local_url),
            openai_spec("better", better_url),
        ];
        let pool = crate::db::init_db(&config.db_path).unwrap();
        crate::ai_setup::route_for_tests(
            &pool.get().unwrap(),
            &config,
            &[
                ("statement_extraction", &["local"]),
                ("statement_extraction_better", &["better"]),
            ],
        );
        let state = crate::AppState::new(config.clone(), pool.clone());

        let docs = vec![crate::statements::RawDocument::file(
            crate::statements::DocumentKind::Pdf,
            std::fs::read(&pdf).unwrap(),
            pdf.clone(),
        )];
        let staged =
            crate::statements::run_upload(crate::statements::SourceId::Firstrade, docs, &state)
                .await
                .unwrap();
        let id = staged[0].statement_id.clone();
        let lines = || -> Vec<(f64, String)> {
            let conn = pool.get().unwrap();
            let mut stmt = conn.prepare("SELECT amount, status FROM bank_statement_lines WHERE statement_id = ?1 ORDER BY amount").unwrap();
            stmt.query_map([&id], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        assert_eq!(
            lines(),
            [(1623.61, "pending".to_string())],
            "the reading that adds up was staged"
        );

        let (port, server) =
            crate::server::start_test_server_with_config(config, pool.clone()).await;
        let client = reqwest::Client::new();
        let url = |path: &str| format!("http://127.0.0.1:{port}/statements/{id}{path}");
        let get = || async {
            client
                .get(url("/readings"))
                .header("Authorization", "Bearer test-key")
                .send()
                .await
                .unwrap()
                .json::<serde_json::Value>()
                .await
                .unwrap()
        };
        let page = get().await;
        let readings = page["readings"].as_array().unwrap();
        let summary: Vec<(&str, &str, usize)> = readings
            .iter()
            .map(|r| {
                (
                    r["cause"].as_str().unwrap(),
                    r["modelId"].as_str().unwrap(),
                    r["checks"].as_array().unwrap().len(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [("import", "better", 0), ("import", "local", 1)],
            "{page}"
        );
        assert_eq!(page["current"], readings[0]["id"]);
        assert_eq!(
            readings[1]["parsed"],
            serde_json::json!({ "transactions": [] }),
            "the model's own JSON is kept"
        );
        assert!(
            readings[1]["inputText"]
                .as_str()
                .unwrap()
                .contains("TRANSACTION"),
            "and the text it was sent"
        );
        assert_eq!(page["header"]["closingCash"], 2350.47);
        assert_eq!(page["state"], "settled");

        let put = |body: serde_json::Value| {
            let client = client.clone();
            let to = url("/reading");
            async move {
                client
                    .put(to)
                    .header("Authorization", "Bearer test-key")
                    .json(&body)
                    .send()
                    .await
                    .unwrap()
            }
        };
        let resp = put(serde_json::json!({ "readingId": readings[1]["id"] })).await;
        assert_eq!(resp.status(), 200);
        assert!(
            lines().is_empty(),
            "staged again from the local model's reading: {:?}",
            lines()
        );
        assert_eq!(get().await["current"], readings[1]["id"]);
        assert_eq!(
            get().await["state"],
            "needs_review",
            "the local reading does not add up"
        );

        let merged =
            serde_json::from_str::<serde_json::Value>(&wire(1600.0)).unwrap()["transactions"]
                .clone();
        let resp = put(serde_json::json!({ "transactions": merged })).await;
        let body: serde_json::Value = resp.json().await.unwrap();
        assert!(
            body["warnings"][0]
                .as_str()
                .unwrap()
                .contains("do not reconcile"),
            "{body}"
        );
        assert_eq!(lines(), [(1600.0, "pending".to_string())]);
        assert_eq!(get().await["current"], "merged");
        assert_eq!(
            get().await["state"],
            "needs_review",
            "a merge that does not add up needs review"
        );
        let page = get().await;
        assert_eq!(page["final"]["fixed"], true, "{page}");
        assert_eq!(page["final"]["by"], "fixed by you");
        assert_eq!(page["final"]["transactions"][0]["credit"], 1600.0);

        // A model's answer that adds up is kept among the readings, but never
        // staged over the rows the user fixed.
        let docs = vec![crate::statements::RawDocument::file(
            crate::statements::DocumentKind::Pdf,
            std::fs::read(&pdf).unwrap(),
            pdf.clone(),
        )];
        let prepared = crate::statements::firstrade_pdf::prepare(&state, &docs)
            .await
            .unwrap()
            .unwrap();
        let rows = crate::statement_readings::transactions(
            &serde_json::from_str::<serde_json::Value>(&wire(1623.61)).unwrap(),
        )
        .unwrap();
        let (mut adds_up, problems) = crate::statement_readings::checked(&prepared.header, rows);
        assert!(problems.is_empty(), "{problems:?}");
        adds_up.reading_id = Some("a-model".into());
        crate::statements::firstrade_pdf::answer(&state, &prepared, Ok((adds_up, problems)))
            .unwrap();
        assert_eq!(get().await["current"], "merged", "the fix stays");

        // While a model reads it, nothing else moves; a restart carries on
        // with the steps not done (none here), so it keeps what it had.
        pool.get()
            .unwrap()
            .execute(
                "UPDATE document_reads SET state = 'reading' WHERE kind = 'statement'",
                [],
            )
            .unwrap();
        assert_eq!(
            put(serde_json::json!({ "readingId": readings[0]["id"] }))
                .await
                .status(),
            409
        );
        assert_eq!(get().await["reading"], true);
        crate::handlers::statement_readings::resume_unfinished(&state);
        for _ in 0..200 {
            if get().await["reading"] == false {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
        assert_eq!(
            get().await["state"],
            "needs_review",
            "it keeps the merge it had"
        );
        server.abort();
        local.abort();
        better.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A receipt a restart cut short carries on with its strategy from the
    /// step it had reached: the steps done are not asked again.
    #[tokio::test]
    async fn a_resumed_read_carries_on_from_the_step_it_reached() {
        let reading =
            r#"{"merchant":"Lidl","date":"2026-11-01","total":1,"currency":"EUR","items":[]}"#;
        let (url, seen, stub) =
            stub_openai(vec![(axum::http::StatusCode::OK, chat_reply(reading))]).await;
        let dir = std::env::temp_dir().join(format!("maia-test-carry-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("receipt_pictures")).unwrap();
        std::fs::write(dir.join("receipt_pictures/cut.jpg"), b"\xff\xd8\xff").unwrap();
        let mut config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string());
        let mut second = openai_spec("second", url.clone());
        second.model = "glm-ocr:latest".into();
        config.models = vec![openai_spec("first", url), second];
        let pool = crate::db::init_db(&config.db_path).unwrap();
        crate::ai_setup::route_for_tests(&pool.get().unwrap(), &config, &[]);
        let every = strategy_for_tests(&pool, "Every", Logic::Every, &["first", "second"]);
        pool.get().unwrap().execute(
            "INSERT INTO receipts (id, local_path, remote_path, upload_status, parsed, created_at, updated_at, deleted_at) VALUES
                ('cut', '', 'receipt_pictures/cut.jpg', 4, 0, 1, 1, NULL);",
            [],
        ).unwrap();
        pool.get()
            .unwrap()
            .execute(
                "INSERT INTO document_reads (kind, key, state, strategy_id, steps_done, updated_at)
                 VALUES ('receipt', 'cut', 'reading', ?1, '[0]', 1)",
                [&every],
            )
            .unwrap();
        crate::handlers::receipt_ocr::resume_unfinished(&crate::AppState::new(
            config,
            pool.clone(),
        ));
        let busy = || {
            crate::reads::load(&pool.get().unwrap(), crate::reads::Kind::Receipt, "cut")
                .unwrap()
                .is_some_and(|r| r.state.busy())
        };
        for _ in 0..100 {
            if !busy() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
        assert!(!busy());
        let asked: Vec<String> = seen
            .lock()
            .unwrap()
            .iter()
            .map(|b| b["model"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(asked, ["glm-ocr:latest"], "only the step not done");
        let record = crate::reads::load(&pool.get().unwrap(), crate::reads::Kind::Receipt, "cut")
            .unwrap()
            .unwrap();
        assert_eq!(record.steps_done, [0, 1]);
        assert_eq!(record.strategy_id.as_deref(), Some(every.as_str()));
        let runs = new_receipt_runs(&pool, 1).await;
        assert_eq!(runs[0].0, "resume", "{runs:?}");
        stub.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The runs of "Read new receipts", oldest first, once there are [n]
    /// ended: (trigger, state, the step's words).
    async fn new_receipt_runs(
        pool: &crate::db::DbPool,
        n: usize,
    ) -> Vec<(String, String, String)> {
        let mut runs = Vec::new();
        for _ in 0..300 {
            runs = pool
                .get()
                .unwrap()
                .prepare(
                    "SELECT trigger, state, summary_json FROM workflow_runs
                      WHERE workflow_id = ?1 AND state != 'running' ORDER BY rowid",
                )
                .unwrap()
                .query_map([crate::db::READ_NEW_RECEIPTS], |r| {
                    let summary: Option<String> = r.get(2)?;
                    let words = summary
                        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                        .and_then(|s| s["steps"][0]["summary"]["words"].as_str().map(String::from))
                        .unwrap_or_default();
                    Ok((r.get(0)?, r.get(1)?, words))
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            if runs.len() >= n {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(runs.len(), n, "{runs:?}");
        runs
    }

    /// An upload is read by the workflow "Read new receipts": one run per
    /// upload that comes alone. Read ▾ is recorded as a run of it too. Turned
    /// off, an upload is kept unread and nothing reads it.
    #[tokio::test]
    async fn reading_on_arrival_is_the_workflow_read_new_receipts() {
        let reading =
            r#"{"merchant":"Lidl","date":"2026-11-01","total":1,"currency":"EUR","items":[]}"#;
        let (url, seen, stub) =
            stub_openai(vec![(axum::http::StatusCode::OK, chat_reply(reading))]).await;
        let dir = std::env::temp_dir().join(format!("maia-test-arrival-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string())
            .with_bind_addr("127.0.0.1:0");
        config.models = vec![openai_spec("m", url)];
        let pool = crate::db::init_db(&config.db_path).unwrap();
        crate::ai_setup::route_for_tests(&pool.get().unwrap(), &config, &[("receipt_ocr", &["m"])]);
        let (port, server) =
            crate::server::start_test_server_with_config(config, pool.clone()).await;
        let client = reqwest::Client::new();
        let upload = async |id: &str| -> serde_json::Value {
            let resp = client
                .post(format!("http://127.0.0.1:{port}/receipt-pictures/upload"))
                .header("Authorization", "Bearer test-key")
                .multipart(ocr_form(id, b"\xff\xd8\xff", "image/jpeg"))
                .send()
                .await
                .unwrap();
            assert_eq!(resp.status(), 202);
            resp.json().await.unwrap()
        };

        assert_eq!(upload("a").await["status"], "parsing");
        rested_receipt(&pool, "a").await;
        let runs = new_receipt_runs(&pool, 1).await;
        assert_eq!(
            (runs[0].0.as_str(), runs[0].1.as_str()),
            ("event", "done"),
            "{runs:?}"
        );
        assert!(runs[0].2.starts_with("1 receipt read: "), "{runs:?}");
        assert_eq!(seen.lock().unwrap().len(), 1);

        let resp = client
            .post(format!("http://127.0.0.1:{port}/receipt-pictures/read"))
            .header("Authorization", "Bearer test-key")
            .json(&serde_json::json!({ "ids": ["a"] }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 202);
        let runs = new_receipt_runs(&pool, 2).await;
        assert_eq!(runs[1].0, "read", "{runs:?}");
        assert!(runs[1].2.starts_with("1 receipt read: "), "{runs:?}");

        pool.get()
            .unwrap()
            .execute(
                "UPDATE workflows SET enabled = 0 WHERE id = ?1",
                [crate::db::READ_NEW_RECEIPTS],
            )
            .unwrap();
        assert_eq!(upload("b").await["status"], "uploaded");
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        let conn = pool.get().unwrap();
        let (status, parsed, picture): (i64, i64, String) = conn
            .query_row(
                "SELECT upload_status, parsed, remote_path FROM receipts WHERE id = 'b'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((status, parsed), (2, 0));
        assert_eq!(picture, "receipt_pictures/b.jpg");
        assert!(
            crate::reads::load(&conn, crate::reads::Kind::Receipt, "b")
                .unwrap()
                .is_none(),
            "never read"
        );
        drop(conn);
        new_receipt_runs(&pool, 2).await;
        assert_eq!(seen.lock().unwrap().len(), 2);
        server.abort();
        stub.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Receipts a restart cut short are read when the server comes back; ones
    /// that had finished are not.
    #[tokio::test]
    async fn unfinished_receipts_are_resumed_at_startup() {
        let reading =
            r#"{"merchant":"Lidl","date":"2026-11-01","total":1,"currency":"EUR","items":[]}"#;
        let (url, seen, stub) =
            stub_openai(vec![(axum::http::StatusCode::OK, chat_reply(reading))]).await;
        let dir = std::env::temp_dir().join(format!("maia-test-resume-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("receipt_pictures")).unwrap();
        std::fs::write(dir.join("receipt_pictures/cut.jpg"), b"\xff\xd8\xff").unwrap();
        let mut config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string());
        config.models = vec![openai_spec("m", url)];
        let pool = crate::db::init_db(&config.db_path).unwrap();
        crate::ai_setup::route_for_tests(&pool.get().unwrap(), &config, &[("receipt_ocr", &["m"])]);
        pool.get().unwrap().execute_batch(
            "INSERT INTO receipts (id, local_path, remote_path, upload_status, parsed, created_at, updated_at, deleted_at) VALUES
                ('cut', '', 'receipt_pictures/cut.jpg', 4, 0, 1, 1, NULL),
                ('gone', '', 'receipt_pictures/gone.jpg', 4, 0, 2, 2, NULL),
                ('failed', '', 'receipt_pictures/cut.jpg', 3, 0, 3, 3, NULL),
                ('deleted', '', 'receipt_pictures/cut.jpg', 4, 0, 4, 4, 4);",
        ).unwrap();
        crate::handlers::receipt_ocr::resume_unfinished(&crate::AppState::new(
            config,
            pool.clone(),
        ));

        let row = |id: &str| -> (i64, i64, Option<String>) {
            pool.get()
                .unwrap()
                .query_row(
                    "SELECT upload_status, parsed, parse_error FROM receipts WHERE id = ?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap()
        };
        for _ in 0..100 {
            if row("cut").0 != 4 && row("gone").0 != 4 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
        assert_eq!(row("cut"), (2, 1, None));
        let (status, _, error) = row("gone");
        assert_eq!(
            status, 3,
            "a missing picture ends as an error, not parsing forever"
        );
        assert!(error.unwrap().contains("cannot read the picture"));
        assert_eq!(
            row("failed"),
            (3, 0, None),
            "a finished failure is the user's to retry"
        );
        assert_eq!(seen.lock().unwrap().len(), 1);
        let cause: String = pool
            .get()
            .unwrap()
            .query_row(
                "SELECT cause FROM receipt_readings WHERE receipt_id = 'cut'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cause, "resume");
        stub.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder sent in one go is read as fast as the model takes calls
    /// (`max_concurrent`), and all of it is read.
    #[tokio::test]
    async fn receipts_wait_their_turn_to_be_read() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        static NOW: AtomicUsize = AtomicUsize::new(0);
        static MOST: AtomicUsize = AtomicUsize::new(0);
        async fn slow() -> axum::Json<serde_json::Value> {
            MOST.fetch_max(NOW.fetch_add(1, SeqCst) + 1, SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            NOW.fetch_sub(1, SeqCst);
            axum::Json(chat_reply(
                r#"{"merchant":"Lidl","date":"2026-11-01","total":1,"currency":"EUR","items":[]}"#,
            ))
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let stub_port = listener.local_addr().unwrap().port();
        let app = axum::Router::new().fallback(axum::routing::post(slow));
        let stub = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let dir = std::env::temp_dir().join(format!("maia-test-queue-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string())
            .with_bind_addr("127.0.0.1:0");
        let mut spec = openai_spec("m", format!("http://127.0.0.1:{stub_port}/v1"));
        spec.max_concurrent = Some(2);
        config.models = vec![spec];
        let pool = crate::db::init_db(&config.db_path).unwrap();
        crate::ai_setup::route_for_tests(&pool.get().unwrap(), &config, &[("receipt_ocr", &["m"])]);
        let (port, server) =
            crate::server::start_test_server_with_config(config, pool.clone()).await;
        let client = reqwest::Client::new();
        for i in 0..6 {
            let resp = client
                .post(format!("http://127.0.0.1:{port}/receipt-pictures/upload"))
                .header("Authorization", "Bearer test-key")
                .multipart(ocr_form(&format!("q{i}"), b"\xff\xd8\xff", "image/jpeg"))
                .send()
                .await
                .unwrap();
            assert_eq!(resp.status(), 202, "an upload never waits for the queue");
        }
        let progress = async || -> serde_json::Value {
            client
                .get(format!("http://127.0.0.1:{port}/receipt-pictures/progress"))
                .header("Authorization", "Bearer test-key")
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap()
        };
        let mut seen_both = false;
        // "Read new receipts" starts once the uploads settle.
        for _ in 0..400 {
            let p = progress().await;
            let (reading, waiting) = (
                p["reading"].as_array().unwrap(),
                p["waiting"].as_array().unwrap(),
            );
            assert!(reading.len() <= 2, "{p}");
            seen_both |= !reading.is_empty() && !waiting.is_empty();
            if seen_both {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(3)).await;
        }
        assert!(seen_both, "some are read while the others wait");
        let mut read = 0;
        for _ in 0..100 {
            read = pool
                .get()
                .unwrap()
                .query_row("SELECT count(*) FROM receipts WHERE parsed = 1", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap();
            if read == 6 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(read, 6);
        for _ in 0..40 {
            if progress().await["reading"] == serde_json::json!([]) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let p = progress().await;
        assert_eq!(
            (&p["reading"], &p["waiting"]),
            (&serde_json::json!([]), &serde_json::json!([]))
        );
        assert_eq!(p["issues"].as_object().unwrap().len(), 6);
        assert!(MOST.load(SeqCst) <= 2, "{} at once", MOST.load(SeqCst));
        server.abort();
        stub.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every attempt of a read is kept: the model whose answer did not fit,
    /// with its text and the reason, then the one that read it, with its cost
    /// and checks. A second read adds to them.
    #[tokio::test]
    async fn reading_attempts_are_recorded() {
        let receipt = serde_json::json!({
            "merchant": "Lidl", "date": "2026-11-01 10:00:00", "total": 4.5, "currency": "EUR",
            "items": [{"name": "Bread", "price": 3.5, "currency": "EUR"}]
        });
        let mut good = chat_reply(&receipt.to_string());
        good["usage"] = serde_json::json!({"prompt_tokens": 900, "completion_tokens": 80});
        let ok = axum::http::StatusCode::OK;
        let (bad_url, _, bad) = stub_openai(vec![(ok, chat_reply(r#"{"merchant":"Lidl"}"#))]).await;
        let (good_url, _, good) = stub_openai(vec![(ok, good)]).await;

        let dir = std::env::temp_dir().join(format!("maia-test-readings-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string())
            .with_bind_addr("127.0.0.1:0");
        config.models = vec![
            openai_spec("first", bad_url),
            openai_spec("second", good_url),
        ];
        let pool = crate::db::init_db(&config.db_path).unwrap();
        crate::ai_setup::route_for_tests(
            &pool.get().unwrap(),
            &config,
            &[("receipt_ocr", &["first", "second"])],
        );
        let (port, server) =
            crate::server::start_test_server_with_config(config, pool.clone()).await;
        let client = reqwest::Client::new();
        let url = |path: &str| format!("http://127.0.0.1:{port}/receipt-pictures{path}");
        let get = async |path: &str| -> serde_json::Value {
            client
                .get(url(path))
                .header("Authorization", "Bearer test-key")
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap()
        };
        let wait_for = async |n: usize| -> serde_json::Value {
            for _ in 0..100 {
                let page = get("/r1/matching").await;
                let idle: i64 = pool
                    .get()
                    .unwrap()
                    .query_row(
                        "SELECT upload_status FROM receipts WHERE id = 'r1'",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap();
                if idle != 4 && page["readings"].as_array().unwrap().len() == n {
                    return get("/r1/matching").await;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            panic!("never saw {n} attempts");
        };

        let resp = client
            .post(url("/upload"))
            .header("Authorization", "Bearer test-key")
            .multipart(ocr_form("r1", b"\xff\xd8\xff", "image/jpeg"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 202);
        let page = wait_for(2).await;
        assert_eq!(page["readBy"], "second (qwen2.5vl:7b)");
        assert_eq!(
            page["issues"][0]["code"], "lines_total",
            "3.50 of lines, 4.50 in total"
        );
        assert_eq!(page["issues"][0]["severity"], "wrong");
        assert!(
            page["readings"][0].get("rawText").is_none(),
            "the page leaves the texts out"
        );
        let progress = get("/progress").await;
        assert_eq!(
            progress["issues"]["r1"], page["issues"],
            "the list and the page say the same"
        );
        assert!(
            page["issues"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["code"] == "lines" && i["count"] == 1)
        );

        let full = get("/r1/readings").await;
        // Each step is a run of its own, newest first.
        let by = |id: &str| {
            full["readings"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["modelId"] == id)
                .unwrap()
                .clone()
        };
        let (first, second) = (&by("first"), &by("second"));
        assert_eq!(first["modelId"], "first");
        assert_eq!(first["outcome"], "schema_mismatch");
        assert!(
            first["error"].as_str().unwrap().contains("date"),
            "names the missing field: {first}"
        );
        assert_eq!(first["rawText"], r#"{"merchant":"Lidl"}"#);
        assert_eq!(second["outcome"], "ok");
        assert_eq!(second["inputTokens"], 900);
        assert_eq!(second["outputTokens"], 80);
        assert_eq!(second["parsed"]["total"], 4.5);
        assert_eq!(second["checks"][0]["status"], "failed");
        assert_eq!(second["cause"], "upload");
        assert_eq!(second["imageBytes"], 3);
        assert_ne!(
            first["runId"], second["runId"],
            "each step is a run of its own"
        );

        let resp = client
            .post(url("/r1/parse"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 202);
        let page = wait_for(4).await;
        assert_eq!(page["readings"][0]["cause"], "reread", "latest run first");
        assert_eq!(page["readings"][0]["position"], 0);
        assert_ne!(page["readings"][0]["runId"], page["readings"][2]["runId"]);

        server.abort();
        bad.abort();
        good.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A server without `json_schema` support answers 400; the backend asks
    /// again in `json_object` mode with the schema in the prompt, and accepts
    /// an answer wrapped in a Markdown fence.
    #[tokio::test]
    async fn an_openai_endpoint_without_json_schema_is_retried_in_json_mode() {
        let (url, seen, handle) = stub_openai(vec![
            (
                axum::http::StatusCode::BAD_REQUEST,
                serde_json::json!({"error": {"message": "response_format json_schema is not supported"}}),
            ),
            (axum::http::StatusCode::OK, chat_reply("```json\n{\"ok\": true}\n```")),
        ])
        .await;
        let chain = ai::ModelChain::new(vec![ai::Model::from_spec(&openai_spec("local", url))]);
        let generated = chain
            .generate_json(
                "You check things.",
                "Is it fine?",
                &serde_json::json!({"type": "object", "properties": {"ok": {"type": "boolean"}}, "propertyOrdering": ["ok"]}),
            )
            .await
            .expect("the retry answers");
        assert_eq!(generated.value, serde_json::json!({"ok": true}));
        assert!(
            generated.attempts.is_empty(),
            "a retry inside one model is not a fallback"
        );

        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1]["response_format"]["type"], "json_object");
        let system = seen[1]["messages"][0]["content"].as_str().unwrap();
        assert!(system.starts_with("You check things."), "{system}");
        assert!(
            system.contains("\"boolean\""),
            "the schema is in the prompt: {system}"
        );
        handle.abort();
    }

    #[tokio::test]
    async fn a_chain_where_every_model_fails_names_each_failure() {
        let (url, _seen, handle) =
            stub_openai(vec![(axum::http::StatusCode::OK, chat_reply("not json"))]).await;
        let chain = ai::ModelChain::new(vec![
            ai::Model::from_spec(&openai_spec("a", url.clone())),
            ai::Model::from_spec(&openai_spec("b", url)),
        ]);
        let err = chain
            .generate_json("s", "p", &serde_json::json!({"type": "object"}))
            .await
            .expect_err("nobody answered with JSON");
        let ai::ChainError::AllFailed(attempts) = &err else {
            panic!("{err:?}")
        };
        assert_eq!(
            attempts
                .iter()
                .map(|a| a.model.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert!(
            err.to_string()
                .contains("a (qwen2.5vl:7b): the model gave no usable answer"),
            "{err}"
        );
        assert!(matches!(
            ai::ModelChain::default()
                .generate_json("s", "p", &serde_json::json!({}))
                .await,
            Err(ai::ChainError::Empty)
        ));
        handle.abort();
    }

    #[tokio::test]
    async fn exercise_media_not_found_and_found() {
        let dir = std::env::temp_dir().join(format!("maia-test-media-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("exercise_media")).unwrap();
        std::fs::write(dir.join("exercise_media/test-id.jpg"), b"fake jpg").unwrap();
        let db_path = dir.join("fitfat_sync.db");
        let config =
            crate::config::Config::new(db_path, "test-key".to_string()).with_bind_addr("0.0.0.0:0");
        let (port, handle) = crate::server::start_server(config).await.unwrap();
        let client = reqwest::Client::new();
        let resp = client
            .get(format!("http://127.0.0.1:{port}/exercises/test-id.jpg"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(resp.headers().get("content-type").unwrap(), "image/jpeg");
        let resp2 = client
            .get(format!("http://127.0.0.1:{port}/media/test-id.jpg"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp2.status(), 200);
        assert_eq!(resp2.headers().get("content-type").unwrap(), "image/jpeg");
        let resp = client
            .get(format!("http://127.0.0.1:{port}/media/missing.jpg"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 404);
        // Exercise media is public so plain <img>/<video> tags (no
        // Authorization header) can load it; JSON routes stay protected.
        let resp = client
            .get(format!("http://127.0.0.1:{port}/media/test-id.jpg"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(resp.headers().get("content-type").unwrap(), "image/jpeg");
        let resp = client
            .get(format!("http://127.0.0.1:{port}/exercises/test-id.jpg"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let resp = client
            .get(format!("http://127.0.0.1:{port}/exercises?since=0"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 401);
        let resp = client
            .post(format!("http://127.0.0.1:{port}/ingredients"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 401);
        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn read_workouts_meals_body_metrics() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO workouts (id, name, date, created_at, updated_at) VALUES ('w1','Push',1000,1000,1000)", []).unwrap();
            conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at) VALUES ('e1','Bench','weightlifting',1000,1000)", []).unwrap();
            conn.execute("INSERT INTO workout_exercises (id, workout_id, exercise_id, sort_order, updated_at) VALUES ('we1','w1','e1',0,1000)", []).unwrap();
            conn.execute("INSERT INTO exercise_sets (id, workout_exercise_id, set_number, reps, weight_kg, updated_at) VALUES ('s1','we1',1,8,80,1000)", []).unwrap();
            conn.execute("INSERT INTO meals (id, name, eaten_at, created_at, updated_at) VALUES ('m1','Lunch',1000,1000,1000)", []).unwrap();
            conn.execute("INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at) VALUES ('i1','Oats',100,10,20,5,1000,1000)", []).unwrap();
            conn.execute("INSERT INTO foods (id, name, created_at, updated_at) VALUES ('f1','Oats bowl',1000,1000)", []).unwrap();
            conn.execute("INSERT INTO food_ingredients (food_id, ingredient_id, amount, updated_at) VALUES ('f1','i1',100,1000)", []).unwrap();
            // A portion snapshot, frozen at log time.
            conn.execute("INSERT INTO meal_foods (id, meal_id, food_id, amount, calories, protein, carbs, fat, sodium, fiber, sugar, updated_at) VALUES ('mf1','m1','f1',200,200,20,40,10,NULL,NULL,NULL,1000)", []).unwrap();
            conn.execute("INSERT INTO body_metrics (id, date, weight_kg, created_at, updated_at) VALUES ('b1',1000,70.5,1000,1000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool).await;
        let client = reqwest::Client::new();
        let resp = client
            .get(format!("http://127.0.0.1:{port}/workouts?since=0"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(body["items"].as_array().unwrap().len(), 1);
        let workout = &body["items"][0];
        assert_eq!(workout["exercises"].as_array().unwrap().len(), 1);
        assert_eq!(workout["exercises"][0]["sets"].as_array().unwrap().len(), 1);
        let resp = client
            .get(format!("http://127.0.0.1:{port}/meals?since=0"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(body["meals"].as_array().unwrap().len(), 1);
        let meal_foods = body["mealFoods"].as_array().unwrap();
        assert_eq!(meal_foods.len(), 1);
        // The frozen portion is replayed verbatim, and the food name is joined
        // live so a rename shows up in old meals without moving the numbers.
        assert_eq!(meal_foods[0]["foodId"], "f1");
        assert_eq!(meal_foods[0]["foodName"], "Oats bowl");
        assert_eq!(meal_foods[0]["amount"], 200.0);
        assert_eq!(meal_foods[0]["calories"], 200.0);
        let resp = client
            .get(format!("http://127.0.0.1:{port}/body-metrics?since=0"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body: serde_json::Value = resp.json().await.unwrap();
        assert_eq!(body["items"].as_array().unwrap().len(), 1);
        assert_eq!(body["items"][0]["weightKg"], 70.5);
        handle.abort();
    }

    /// An ingredient logged directly goes through its derived `i:` food, which
    /// phones never push. The server used to skip that row, so its calories
    /// vanished from the server and, on the next pull, from the phone.
    #[tokio::test]
    async fn push_meals_keeps_an_ingredient_logged_directly() {
        let pool = crate::db::init_memory().unwrap();
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let url = |p: &str| format!("http://127.0.0.1:{port}{p}");
        let post = |p: &str, body: serde_json::Value| {
            client
                .post(url(p))
                .header("Authorization", "Bearer test-key")
                .json(&body)
                .send()
        };
        let resp = post("/ingredients", serde_json::json!({
            "id":"ing1","name":"Rice","caloriesPer100g":130,"proteinPer100g":2.7,"carbsPer100g":28,
            "fatPer100g":0.3,"isArchived":false,"createdAt":1
        })).await.unwrap();
        assert_eq!(resp.status(), 200);
        let resp = post("/foods", serde_json::json!({"items":[
            {"id":"r1","name":"Rice bowl","createdAt":1,"components":[{"ingredientId":"ing1","amount":200}]}
        ]})).await.unwrap();
        assert_eq!(resp.status(), 200);
        let resp = post("/meals", serde_json::json!({
            "meals":[{"id":"m1","name":"Lunch","eatenAt":1000,"createdAt":1000}],
            "mealFoods":[
                {"id":"mf1","mealId":"m1","foodId":"i:ing1","amount":150,"calories":195,"protein":4,"carbs":42,"fat":0.45},
                {"id":"mf2","mealId":"m1","foodId":"r1","amount":100,"calories":130,"protein":2.7,"carbs":28,"fat":0.3}
            ]
        })).await.unwrap();
        assert_eq!(resp.status(), 200);

        let body: serde_json::Value = client
            .get(url("/meals?since=0"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let items = body["mealFoods"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        let total: f64 = items.iter().map(|i| i["calories"].as_f64().unwrap()).sum();
        assert_eq!(total, 325.0);
        let direct = items.iter().find(|i| i["foodId"] == "i:ing1").unwrap();
        assert_eq!(direct["foodName"], "Rice");

        // The wrapper resolves like a recipe of one ingredient at 100 g...
        let amount: f64 = pool.get().unwrap()
            .query_row("SELECT amount FROM food_ingredients WHERE food_id='i:ing1' AND ingredient_id='ing1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(amount, 100.0);
        // ...but it is not a recipe, so it stays out of the shared food list.
        let foods: serde_json::Value = client
            .get(url("/foods?since=0"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let ids: Vec<&str> = foods["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, vec!["r1"]);

        // Renaming the ingredient renames the wrapper, as on the phone.
        post("/ingredients", serde_json::json!({
            "id":"ing1","name":"White rice","caloriesPer100g":130,"proteinPer100g":2.7,"carbsPer100g":28,
            "fatPer100g":0.3,"isArchived":false,"createdAt":1
        })).await.unwrap();
        let name: String = pool
            .get()
            .unwrap()
            .query_row("SELECT name FROM foods WHERE id='i:ing1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(name, "White rice");
        handle.abort();
    }

    /// A food the server cannot resolve rejects the push instead of being
    /// dropped: the meal keeps what the server had, so the pull that follows
    /// cannot delete anything from the phone.
    #[tokio::test]
    async fn push_meals_rejects_an_unknown_food_without_touching_the_meal() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO meals (id, name, eaten_at, created_at, updated_at) VALUES ('m1','Lunch',1000,1000,1000)", []).unwrap();
            conn.execute("INSERT INTO foods (id, name, created_at, updated_at) VALUES ('f1','Oats bowl',1000,1000)", []).unwrap();
            conn.execute("INSERT INTO meal_foods (id, meal_id, food_id, amount, calories, protein, carbs, fat, updated_at) VALUES ('mf1','m1','f1',200,200,20,40,10,1000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let resp = client.post(format!("http://127.0.0.1:{port}/meals"))
            .header("Authorization", "Bearer test-key")
            .json(&serde_json::json!({
                "meals":[{"id":"m1","name":"Lunch v2","eatenAt":1000,"createdAt":1000}],
                "mealFoods":[
                    {"id":"mf1","mealId":"m1","foodId":"f1","amount":200,"calories":200,"protein":20,"carbs":40,"fat":10},
                    {"id":"mf2","mealId":"m1","foodId":"never-pushed","amount":100,"calories":90,"protein":1,"carbs":1,"fat":1},
                    {"id":"mf3","mealId":"m1","foodId":"i:no-such-ingredient","amount":100,"calories":50,"protein":1,"carbs":1,"fat":1}
                ]
            }))
            .send().await.unwrap();
        assert_eq!(resp.status(), 422);
        let body: serde_json::Value = resp.json().await.unwrap();
        let message = body["message"].as_str().unwrap();
        assert!(
            message.contains("never-pushed") && message.contains("i:no-such-ingredient"),
            "{message}"
        );

        let conn = pool.get().unwrap();
        let (name, updated): (String, i64) = conn
            .query_row(
                "SELECT name, updated_at FROM meals WHERE id='m1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((name.as_str(), updated), ("Lunch", 1000));
        let count: i64 = conn
            .query_row(
                "SELECT count(*) FROM meal_foods WHERE meal_id='m1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
        handle.abort();
    }

    /// A child-only change must still return the whole workout: the phone had
    /// already seen the parent row, which used to suppress the graph forever.
    #[tokio::test]
    async fn pull_workouts_returns_the_graph_when_only_a_child_changed() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at) VALUES ('e1','Bench','weightlifting',1000,1000)", []).unwrap();
            conn.execute("INSERT INTO workouts (id, name, date, created_at, updated_at) VALUES ('w1','Push',1000,1000,1000)", []).unwrap();
            // The exercise was added later than the workout itself.
            conn.execute("INSERT INTO workout_exercises (id, workout_id, exercise_id, sort_order, updated_at) VALUES ('we1','w1','e1',0,2000)", []).unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool).await;
        let client = reqwest::Client::new();
        let body: serde_json::Value = client
            .get(format!("http://127.0.0.1:{port}/workouts?since=1500"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(body["items"].as_array().unwrap().len(), 1);
        assert_eq!(body["items"][0]["exercises"].as_array().unwrap().len(), 1);
        handle.abort();
    }

    /// A user-created exercise's MET is the user's to set and change; a
    /// catalogue row's MET is curated, so a push may only fill it when missing.
    #[tokio::test]
    async fn push_exercises_met_follows_the_owner() {
        let pool = crate::db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute(
                "INSERT INTO exercises (id, name, exercise_type, body_part, is_canonical, created_at, updated_at, met)
                 VALUES ('walking', 'Walking', 'cardio', 'Cardio', 1, 1, 1, 3.5)",
                [],
            )
            .unwrap();
        }
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let push = |body: serde_json::Value| {
            let client = client.clone();
            async move {
                let resp = client
                    .post(format!("http://127.0.0.1:{port}/exercises"))
                    .header("Authorization", "Bearer test-key")
                    .json(&body)
                    .send()
                    .await
                    .unwrap();
                assert_eq!(resp.status(), 200);
            }
        };
        let met = |id: &str| -> Option<f64> {
            pool.get()
                .unwrap()
                .query_row("SELECT met FROM exercises WHERE id=?1", [id], |r| r.get(0))
                .unwrap()
        };
        let skate = |met: serde_json::Value| {
            serde_json::json!({"exercises": [{
                "id": "skate", "name": "Skating", "exerciseType": "cardio",
                "isCanonical": true, "createdAt": 1000, "met": met
            }]})
        };

        push(skate(serde_json::json!(7.0))).await;
        assert_eq!(met("skate"), Some(7.0));
        // Re-rated on the phone: the new value replaces the old one.
        push(skate(serde_json::json!(7.5))).await;
        assert_eq!(met("skate"), Some(7.5));
        // A phone that predates MET sends nothing; that must not wipe it.
        push(serde_json::json!({"exercises": [{
            "id": "skate", "name": "Skating", "exerciseType": "cardio", "createdAt": 1000
        }]}))
        .await;
        assert_eq!(met("skate"), Some(7.5));

        // A catalogue row keeps its curated value.
        push(serde_json::json!({"exercises": [{
            "id": "walking", "name": "Walking", "exerciseType": "cardio",
            "bodyPart": "Cardio", "createdAt": 1, "met": 9.0
        }]}))
        .await;
        assert_eq!(met("walking"), Some(3.5));
        handle.abort();
    }

    #[tokio::test]
    async fn push_exercises_inserts_missing_and_never_overwrites() {
        let pool = crate::db::init_memory().unwrap();
        let (port, handle) = crate::server::start_test_server_with_db(pool.clone()).await;
        let client = reqwest::Client::new();
        let payload = serde_json::json!({
            "exercises": [{
                "id": "custom1",
                "name": "Sled push",
                "exerciseType": "cardio",
                "instructions": "[\"Push the sled\"]",
                "isCanonical": true,
                "createdAt": 1000,
                "imagePath": "/local/only.jpg",
                "videoPath": null
            }]
        });
        let resp = client
            .post(format!("http://127.0.0.1:{port}/exercises"))
            .header("Authorization", "Bearer test-key")
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        {
            let conn = pool.get().unwrap();
            let (name, created_at): (String, i64) = conn
                .query_row(
                    "SELECT name, created_at FROM exercises WHERE id='custom1'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(name, "Sled push");
            assert_eq!(created_at, 1000);
        }

        // A later push must not rewrite the row, only revive it.
        let update = serde_json::json!({
            "exercises": [{"id": "custom1", "name": "Renamed", "exerciseType": "cardio", "createdAt": 999}]
        });
        let resp = client
            .post(format!("http://127.0.0.1:{port}/exercises"))
            .header("Authorization", "Bearer test-key")
            .json(&update)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        {
            let conn = pool.get().unwrap();
            let name: String = conn
                .query_row("SELECT name FROM exercises WHERE id='custom1'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(name, "Sled push");
        }

        let delete = serde_json::json!({"deleted": ["custom1"]});
        let resp = client
            .post(format!("http://127.0.0.1:{port}/exercises"))
            .header("Authorization", "Bearer test-key")
            .json(&delete)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        {
            let conn = pool.get().unwrap();
            let deleted: Option<i64> = conn
                .query_row(
                    "SELECT deleted_at FROM exercises WHERE id='custom1'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(deleted.is_some());
        }
        handle.abort();
    }
}

/// Statement staging and import, exercised against a real in-memory database.
///
/// These skip HTTP: the store is where idempotency, duplicate detection,
/// matching and FX resolution live, and testing it directly keeps failures
/// pointed at one rule instead of at routing.
#[cfg(test)]
mod statement_tests {
    use crate::db;
    use crate::statements::{
        SourceId, ToDatabaseRecord,
        draft::{
            LineKind, SaveOutcome, StatementDraft, StatementLineDraft, SuggestedType, TradeDetails,
            TradeSide,
        },
        store::{self, ImportLine, ImportRequest},
    };

    fn ms(year: i32, month: u32, day: u32) -> i64 {
        chrono::NaiveDate::from_ymd_opt(year, month, day)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis()
    }

    fn line(description: &str, amount: f64, posted_at: i64, key: &str) -> StatementLineDraft {
        StatementLineDraft {
            source_ref: None,
            posted_at,
            description: description.to_string(),
            amount,
            currency_code: "EUR".to_string(),
            balance_after: None,
            category_hint: None,
            line_kind: if amount < 0.0 {
                LineKind::Debit
            } else {
                LineKind::Credit
            },
            suggested_type: Some(if amount < 0.0 {
                SuggestedType::Expense
            } else {
                SuggestedType::Income
            }),
            suggested_category: None,
            metadata: serde_json::Value::Null,
            trade: None,
            fingerprint: key.to_string(),
            dedupe_key: key.to_string(),
        }
    }

    fn draft(
        source_key: &str,
        hash: &str,
        account_number: &str,
        lines: Vec<StatementLineDraft>,
    ) -> StatementDraft {
        StatementDraft {
            source: SourceId::CreditAgricole,
            institution: "Crédit Agricole".to_string(),
            account_name: format!("Account {account_number}"),
            account_number: Some(account_number.to_string()),
            currency_code: "EUR".to_string(),
            period_start: None,
            period_end: None,
            opening_balance: None,
            closing_balance: None,
            source_path: None,
            stored_path: None,
            source_hash: hash.to_string(),
            source_key: source_key.to_string(),
            parsed: serde_json::Value::Null,
            warnings: Vec::new(),
            lines,
        }
    }

    /// A feed draft: the source key is the month bucket and the hash covers
    /// the whole payload, so every month of one fetch shares it.
    fn feed_draft(
        month: &str,
        hash: &str,
        account_number: &str,
        lines: Vec<StatementLineDraft>,
    ) -> StatementDraft {
        StatementDraft {
            source: SourceId::Trading212,
            institution: "Trading 212".to_string(),
            account_name: "Trading 212".to_string(),
            account_number: Some(account_number.to_string()),
            currency_code: "EUR".to_string(),
            period_start: None,
            period_end: None,
            opening_balance: None,
            closing_balance: None,
            source_path: None,
            stored_path: None,
            source_hash: hash.to_string(),
            source_key: format!("trading212:{account_number}:{month}"),
            parsed: serde_json::Value::Null,
            warnings: Vec::new(),
            lines,
        }
    }

    /// A trade is informational: it shows in the review but is never imported.
    fn trade_line(description: &str, posted_at: i64, key: &str) -> StatementLineDraft {
        let mut line = line(description, 0.0, posted_at, key);
        line.line_kind = LineKind::Trade;
        line
    }

    fn save(pool: &db::DbPool, drafts: Vec<StatementDraft>) -> Vec<SaveOutcome> {
        let mut conn = pool.get().unwrap();
        let tx = conn.transaction().unwrap();
        let outcomes = drafts.save(&tx).unwrap();
        tx.commit().unwrap();
        outcomes
    }

    fn import(
        pool: &db::DbPool,
        statement_id: &str,
        request: ImportRequest,
    ) -> store::ImportOutcome {
        let mut conn = pool.get().unwrap();
        let tx = conn.transaction().unwrap();
        let outcome = store::import_statement(&tx, statement_id, request, "EUR").unwrap();
        tx.commit().unwrap();
        outcome
    }

    fn empty_request() -> ImportRequest {
        ImportRequest {
            lines: Vec::<ImportLine>::new(),
            root_id: None,
            counterpart_account_id: None,
            auto_link: None,
        }
    }

    /// `(status, duplicate_of)` of every line of a statement.
    fn line_states(pool: &db::DbPool, statement_id: &str) -> Vec<(String, Option<String>)> {
        let conn = pool.get().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT status, duplicate_of FROM bank_statement_lines
                 WHERE statement_id=?1 ORDER BY created_at",
            )
            .unwrap();
        let rows = stmt
            .query_map(rusqlite::params![statement_id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        rows
    }

    /// The id of every line of a statement.
    fn line_ids(pool: &db::DbPool, statement_id: &str) -> Vec<String> {
        let conn = pool.get().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT id FROM bank_statement_lines WHERE statement_id=?1 ORDER BY created_at",
            )
            .unwrap();
        let rows = stmt
            .query_map(rusqlite::params![statement_id], |r| r.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        rows
    }

    /// The root a statement's accounts belong under: its name, its kind and
    /// the source it is found by.
    fn root_of(pool: &db::DbPool) -> (String, String, String) {
        let conn = pool.get().unwrap();
        conn.query_row(
            "SELECT name, kind, source FROM account_roots LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
    }

    /// The account an import made: its name, its type, and the root it hangs
    /// under.
    fn account_of(pool: &db::DbPool) -> (String, String, Option<String>) {
        let conn = pool.get().unwrap();
        conn.query_row(
            "SELECT name, type, root_id FROM accounts LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
    }

    /// An import creates the root its institution needs, and the account
    /// becomes a leaf of it. A bank has savings products and everything else;
    /// a broker's account is cash.
    /// A staged trade keeps the cash it moved and what it bought, so the
    /// booking can read them back from the line instead of the provider's
    /// raw row. The source's own metadata is kept beside them.
    #[test]
    fn a_staged_trade_keeps_its_cash_amount_and_its_details() {
        let pool = db::init_memory().unwrap();
        let mut buy = line("Bought 7 VOO", -3_500.0, ms(2026, 9, 10), "buy");
        buy.line_kind = LineKind::Trade;
        buy.suggested_type = None;
        buy.metadata = serde_json::json!({ "action": "Bought" });
        buy.trade = Some(TradeDetails::new(
            TradeSide::Buy,
            "VOO".to_string(),
            Some(7.0),
            Some(500.0),
        ));
        // A line whose source wrote no metadata at all still keeps the trade.
        let mut sale = trade_line("Sold 3 NVDA", ms(2026, 9, 11), "sale");
        sale.amount = 359.75;
        sale.trade = Some(TradeDetails::new(
            TradeSide::Sell,
            "NVDA".to_string(),
            Some(3.0),
            None,
        ));
        save(
            &pool,
            vec![draft(
                "firstrade:x:hash",
                "hash",
                "x",
                vec![buy.clone(), sale.clone()],
            )],
        );

        let conn = pool.get().unwrap();
        let stored = |description: &str| -> (f64, String, Option<String>) {
            conn.query_row(
                "SELECT amount, status, metadata_json FROM bank_statement_lines
                 WHERE description=?1",
                [description],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap()
        };
        let (amount, status, metadata) = stored("Bought 7 VOO");
        assert_eq!(amount, -3_500.0);
        assert_eq!(
            status, "pending",
            "a trade with its details is offered for import"
        );
        assert_eq!(store::stored_trade(metadata.as_deref()), buy.trade);
        let metadata: serde_json::Value =
            serde_json::from_str(metadata.as_deref().unwrap()).unwrap();
        assert_eq!(metadata["action"], "Bought");

        let (amount, _, metadata) = stored("Sold 3 NVDA");
        assert_eq!(amount, 359.75);
        assert_eq!(store::stored_trade(metadata.as_deref()), sale.trade);
    }

    fn traded(
        description: &str,
        amount: f64,
        posted_at: i64,
        key: &str,
        side: TradeSide,
    ) -> StatementLineDraft {
        let mut line = trade_line(description, posted_at, key);
        line.amount = amount;
        line.trade = Some(TradeDetails::new(
            side,
            "VOO".to_string(),
            Some(1.0),
            Some(amount.abs()),
        ));
        line
    }

    fn firstrade(hash: &str, lines: Vec<StatementLineDraft>) -> StatementDraft {
        let mut statement = draft(
            &format!("firstrade:firstrade:{hash}"),
            hash,
            "firstrade",
            lines,
        );
        statement.source = SourceId::Firstrade;
        statement.institution = "Firstrade".to_string();
        statement.account_name = "Firstrade".to_string();
        statement
    }

    /// `(type, amount, from account name, to account name)` of a transaction.
    fn booked(pool: &db::DbPool, transaction_id: &str) -> (String, f64, String, Option<String>) {
        let conn = pool.get().unwrap();
        conn.query_row(
            "SELECT t.type, t.amount, a.name, b.name FROM transactions t
             JOIN accounts a ON a.id = t.account_id
             LEFT JOIN accounts b ON b.id = t.to_account_id
             WHERE t.id=?1",
            [transaction_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap()
    }

    fn imported_ids(outcome: &store::ImportOutcome) -> Vec<String> {
        outcome
            .lines
            .iter()
            .filter_map(|line| line.transaction_id.clone())
            .collect()
    }

    /// A buy moves the cash into the broker's securities account and a sale
    /// moves it back: two transfers between the institution's own accounts,
    /// never an expense or an income, with what was traded recorded beside
    /// each. The securities account is made once, on the first trade.
    /// Booking ties each trade to its instrument: a buy a PDF read with only
    /// a CUSIP is found by it and booked under the ticker the instrument
    /// already has, and a dividend naming the ticker is tied to it too.
    #[test]
    fn a_booked_trade_and_its_dividend_are_tied_to_their_instrument() {
        let pool = db::init_memory().unwrap();
        let mut csv_buy = traded(
            "Bought 1 VOO",
            -500.0,
            ms(2026, 9, 10),
            "buy",
            TradeSide::Buy,
        );
        csv_buy.trade.as_mut().unwrap().cusip = Some("922908363".into());
        let mut pdf_buy = traded(
            "VANGUARD S&P 500 ETF",
            -510.0,
            ms(2026, 9, 12),
            "pdf",
            TradeSide::Buy,
        );
        let trade = pdf_buy.trade.as_mut().unwrap();
        trade.symbol = String::new();
        trade.cusip = Some("922908363".into());
        let mut dividend = line("Dividend VOO", 4.2, ms(2026, 9, 20), "div");
        dividend.line_kind = LineKind::Dividend;
        dividend.suggested_type = Some(SuggestedType::Income);
        dividend.metadata = serde_json::json!({ "symbol": "VOO" });
        let mut interest = line("Interest on credit", 0.2, ms(2026, 9, 21), "int");
        interest.line_kind = LineKind::Interest;
        interest.suggested_type = Some(SuggestedType::Income);
        interest.metadata = serde_json::json!({ "symbol": "", "cusip": "00099A109" });
        let outcomes = save(
            &pool,
            vec![firstrade(
                "hash",
                vec![csv_buy, pdf_buy, dividend, interest],
            )],
        );
        let outcome = import(&pool, &outcomes[0].statement_id, empty_request());
        assert_eq!(outcome.errors, 0, "{:?}", outcome.lines);

        let conn = pool.get().unwrap();
        let instruments: Vec<(String, Option<String>, Option<String>)> = conn
            .prepare("SELECT id, symbol, isin FROM instruments")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(instruments.len(), 1, "{instruments:?}");
        let (voo, symbol, isin) = &instruments[0];
        assert_eq!(symbol.as_deref(), Some("VOO"));
        assert_eq!(isin.as_deref(), Some("US9229083632"));
        let trades: Vec<(String, Option<String>)> = conn
            .prepare("SELECT symbol, instrument_id FROM trades")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            trades,
            vec![("VOO".to_string(), Some(voo.clone())); 2],
            "the PDF's buy is booked as VOO"
        );
        let tied: Vec<String> = conn
            .prepare("SELECT instrument_id FROM transaction_instruments")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            tied,
            [voo.clone()],
            "the dividend only; the cash sweep's interest is no holding"
        );
    }

    /// A statement's holdings are checked against what its institution's
    /// trades make at its period end, like the cash: a difference warns, a
    /// match says nothing, and a later trade does not count.
    #[test]
    fn the_holdings_a_statement_prints_are_checked_against_the_trades() {
        let pool = db::init_memory().unwrap();
        let buy = |key: &str, day: u32| {
            let mut line = traded(
                "Bought 1 VOO",
                -500.0,
                ms(2026, 9, day),
                key,
                TradeSide::Buy,
            );
            line.trade.as_mut().unwrap().cusip = Some("922908363".into());
            line
        };
        let statement = |held: f64, hash: &str, lines| {
            let mut statement = firstrade(hash, lines);
            statement.period_end = Some("2026-09-30".into());
            statement.parsed = serde_json::json!({
                "holdings": [{ "name": "VANGUARD S&P 500 ETF", "symbol": "VOO", "quantity": held }]
            });
            statement
        };
        let outcomes = save(
            &pool,
            vec![statement(
                6.0,
                "planted",
                vec![buy("a", 10), buy("b", 12), {
                    let mut late = buy("c", 1);
                    late.posted_at = ms(2026, 10, 2);
                    late
                }],
            )],
        );
        let id = &outcomes[0].statement_id;
        let outcome = import(&pool, id, empty_request());
        assert_eq!(outcome.errors, 0, "{:?}", outcome.lines);

        let conn = pool.get().unwrap();
        assert_eq!(
            maia_read::instruments::holdings_check(&conn, id).unwrap(),
            ["VOO: the statement holds 6, the trades make 2"]
        );
        conn.execute(
            "UPDATE bank_statements SET parsed_json = ?1 WHERE id = ?2",
            rusqlite::params![
                r#"{"holdings":[{"name":"VANGUARD S&P 500 ETF","symbol":"VOO","quantity":2}]}"#,
                id
            ],
        )
        .unwrap();
        assert!(
            maia_read::instruments::holdings_check(&conn, id)
                .unwrap()
                .is_empty()
        );
        conn.execute(
            "UPDATE bank_statements SET parsed_json = '{\"holdings\":[]}' WHERE id = ?1",
            [id],
        )
        .unwrap();
        assert!(
            maia_read::instruments::holdings_check(&conn, id)
                .unwrap()
                .is_empty(),
            "no holdings read, nothing to check"
        );
    }

    #[test]
    fn a_trade_books_cash_between_the_brokers_two_accounts() {
        let pool = db::init_memory().unwrap();
        let outcomes = save(
            &pool,
            vec![firstrade(
                "hash",
                vec![
                    traded(
                        "Bought 1 VOO",
                        -500.0,
                        ms(2026, 9, 10),
                        "buy",
                        TradeSide::Buy,
                    ),
                    traded(
                        "Sold 1 VOO",
                        520.0,
                        ms(2026, 9, 20),
                        "sale",
                        TradeSide::Sell,
                    ),
                ],
            )],
        );
        let outcome = import(&pool, &outcomes[0].statement_id, empty_request());
        assert_eq!(outcome.errors, 0, "{:?}", outcome.lines);
        let ids = imported_ids(&outcome);
        assert_eq!(ids.len(), 2);

        let mut transfers: Vec<_> = ids.iter().map(|id| booked(&pool, id)).collect();
        transfers.sort_by(|a, b| a.1.total_cmp(&b.1));
        assert_eq!(
            transfers,
            vec![
                (
                    "transfer".to_string(),
                    500.0,
                    "Firstrade".to_string(),
                    Some("Firstrade Securities".to_string())
                ),
                (
                    "transfer".to_string(),
                    520.0,
                    "Firstrade Securities".to_string(),
                    Some("Firstrade".to_string())
                ),
            ]
        );

        let conn = pool.get().unwrap();
        for id in &ids {
            assert!(crate::trades::trade_of(&conn, id).unwrap().is_some());
        }
        // One securities account, a leaf of the institution, with no number.
        let securities: Vec<(String, Option<String>, Option<String>, String)> = conn
            .prepare(
                "SELECT a.source, a.external_id, r.name, a.type FROM accounts a
                 JOIN account_roots r ON r.id = a.root_id
                 WHERE a.type='securities'",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            securities,
            vec![(
                "firstrade".to_string(),
                None,
                Some("Firstrade".to_string()),
                "securities".to_string()
            )]
        );
        let cash_type: String = conn
            .query_row(
                "SELECT type FROM accounts WHERE name='Firstrade'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cash_type, "cash");
    }

    /// A trade's type is not the user's to choose: asking for an expense still
    /// books the trade, because the money did not leave the user's hands.
    #[test]
    fn a_trade_ignores_the_type_the_request_asks_for() {
        let pool = db::init_memory().unwrap();
        let outcomes = save(
            &pool,
            vec![firstrade(
                "hash",
                vec![traded(
                    "Bought 1 VOO",
                    -500.0,
                    ms(2026, 9, 10),
                    "buy",
                    TradeSide::Buy,
                )],
            )],
        );
        let line_id = line_ids(&pool, &outcomes[0].statement_id).remove(0);
        let outcome = import(
            &pool,
            &outcomes[0].statement_id,
            ImportRequest {
                lines: vec![ImportLine {
                    id: line_id,
                    action: store::ImportAction::Import,
                    type_: Some("expense".to_string()),
                    category: Some("Shopping".to_string()),
                    counterpart_account_id: None,
                }],
                ..empty_request()
            },
        );
        let id = imported_ids(&outcome).remove(0);
        assert_eq!(booked(&pool, &id).0, "transfer");
    }

    /// A trade staged before trades kept their details has nothing to book
    /// it from. It is refused, never booked as an expense or an income.
    #[test]
    fn a_trade_without_details_is_refused_rather_than_booked_as_income() {
        let pool = db::init_memory().unwrap();
        let outcomes = save(
            &pool,
            vec![firstrade(
                "hash",
                vec![trade_line("Sold 3 NVDA", ms(2026, 9, 10), "sale")],
            )],
        );
        let statement_id = &outcomes[0].statement_id;
        assert_eq!(line_states(&pool, statement_id)[0].0, "informational");
        // As if an older build had left it importable.
        pool.get()
            .unwrap()
            .execute(
                "UPDATE bank_statement_lines SET status='pending', amount=359.75",
                [],
            )
            .unwrap();
        let outcome = import(&pool, statement_id, empty_request());
        assert_eq!(outcome.errors, 1);
        assert!(imported_ids(&outcome).is_empty());
        let transactions: i64 = pool
            .get()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(transactions, 0);
    }

    /// A trade's other side is the broker's securities account, never a line
    /// of another statement: a sale must not pair with a bank debit that
    /// happens to share its amount and day.
    #[test]
    fn a_trade_never_pairs_with_a_movement_of_the_same_amount() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 9, 10);
        // Worded like a transfer on both sides, so the matcher would score the
        // pair high enough to propose it if it looked at trades at all.
        let sale = traded("Sold 1 VOO, transfer", 359.75, day, "sale", TradeSide::Sell);
        save(
            &pool,
            vec![
                firstrade("hash", vec![sale]),
                draft(
                    "credit_agricole:1:h",
                    "h",
                    "1",
                    vec![line("VIREMENT FIRSTRADE", -359.75, day, "debit")],
                ),
            ],
        );
        let matches: i64 = pool
            .get()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM transfer_matches", [], |r| r.get(0))
            .unwrap();
        assert_eq!(matches, 0);
    }

    /// The same file, read again after trades started keeping their details,
    /// is not a no-op while it holds a trade read without them: the bytes are
    /// the only place the details can come from.
    #[test]
    fn a_statement_holding_a_trade_without_details_is_read_again() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 9, 10);
        let old = firstrade(
            "hash",
            vec![
                line("Interest", 0.37, day, "interest"),
                trade_line("Bought 1 VOO", day, "buy"),
            ],
        );
        let outcomes = save(&pool, vec![old]);
        let statement_id = outcomes[0].statement_id.clone();

        let new = firstrade(
            "hash",
            vec![
                line("Interest", 0.37, day, "interest"),
                traded("Bought 1 VOO", -500.0, day, "buy", TradeSide::Buy),
            ],
        );
        let outcomes = save(&pool, vec![new]);
        assert_eq!(outcomes[0].skipped_reason, None, "read again");
        let mut states: Vec<String> = line_states(&pool, &statement_id)
            .into_iter()
            .map(|(status, _)| status)
            .collect();
        states.sort();
        assert_eq!(states, vec!["pending", "pending"]);

        // Once it holds what the file holds, the same bytes are a no-op again.
        let again = firstrade(
            "hash",
            vec![
                line("Interest", 0.37, day, "interest"),
                traded("Bought 1 VOO", -500.0, day, "buy", TradeSide::Buy),
            ],
        );
        let outcomes = save(&pool, vec![again]);
        assert_eq!(
            outcomes[0].skipped_reason.as_deref(),
            Some("already ingested")
        );
    }

    #[test]
    fn an_import_creates_the_root_and_parents_the_account_under_it() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let mut livret = draft(
            "credit_agricole:111:hash",
            "hash",
            "111",
            vec![line("Saving", 100.0, day, "saving")],
        );
        livret.account_name = "Livret A".to_string();

        let outcomes = save(&pool, vec![livret]);
        import(&pool, &outcomes[0].statement_id, empty_request());

        assert_eq!(
            root_of(&pool),
            (
                "Crédit Agricole".to_string(),
                "bank".to_string(),
                "credit_agricole".to_string()
            )
        );
        let (name, type_, root_id) = account_of(&pool);
        assert_eq!(name, "Livret A");
        assert_eq!(type_, "savings", "a Livret A holds savings");
        assert!(root_id.is_some(), "the account is a leaf of the root");
    }

    /// A batch import with an institution chosen per statement.
    fn import_batch(
        pool: &db::DbPool,
        requests: Vec<(String, ImportRequest)>,
    ) -> anyhow::Result<Vec<store::ImportOutcome>> {
        let mut conn = pool.get().unwrap();
        let tx = conn.transaction().unwrap();
        let roots = store::root_choices(requests.iter().map(|(id, r)| (id.as_str(), r)));
        let mut outcomes = Vec::new();
        for (id, request) in requests {
            outcomes.push(store::import_statement_with(
                &tx, &id, request, &roots, "EUR",
            )?);
        }
        tx.commit().unwrap();
        Ok(outcomes)
    }

    fn request_under(root: Option<&str>) -> ImportRequest {
        ImportRequest {
            lines: Vec::new(),
            root_id: root.map(str::to_string),
            counterpart_account_id: None,
            auto_link: Some(true),
        }
    }

    fn insert_root(pool: &db::DbPool, id: &str, name: &str, source: Option<&str>) {
        pool.get()
            .unwrap()
            .execute(
                "INSERT INTO account_roots (id, name, kind, source, created_at, updated_at)
                 VALUES (?1, ?2, 'bank', ?3, 1, 1)",
                rusqlite::params![id, name, source],
            )
            .unwrap();
    }

    fn roots_of_accounts(pool: &db::DbPool) -> Vec<(String, Option<String>, Option<String>)> {
        let conn = pool.get().unwrap();
        let mut stmt = conn
            .prepare("SELECT name, root_id, source FROM accounts ORDER BY name")
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    }

    /// A transfer pair spans two statements, and each side goes under the
    /// institution chosen for its own statement. The pair used to resolve
    /// both sides with no choice at all, so it landed under a fresh root for
    /// the source while the rest of the batch went where the user said.
    #[test]
    fn a_transfer_pair_goes_under_the_chosen_institution() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 16);
        let mut debit = draft(
            "credit_agricole:111:hash-out",
            "hash-out",
            "111",
            vec![line("Virement émis VIR", -1000.0, day, "out")],
        );
        debit.account_name = "Eko".to_string();
        let mut credit = draft(
            "credit_agricole:222:hash-in",
            "hash-in",
            "222",
            vec![line("Virement en votre faveur", 1000.0, day, "in")],
        );
        credit.account_name = "Livret A".to_string();
        let outcomes = save(&pool, vec![debit, credit]);
        insert_root(&pool, "mine", "Mes comptes", None);

        let created = import_batch(
            &pool,
            vec![
                (
                    outcomes[0].statement_id.clone(),
                    request_under(Some("mine")),
                ),
                (
                    outcomes[1].statement_id.clone(),
                    request_under(Some("mine")),
                ),
            ],
        )
        .unwrap();
        assert_eq!(created[0].created, 1, "the pair is one transfer");

        assert_eq!(
            roots_of_accounts(&pool),
            vec![
                (
                    "Eko".to_string(),
                    Some("mine".to_string()),
                    Some("credit_agricole".to_string())
                ),
                (
                    "Livret A".to_string(),
                    Some("mine".to_string()),
                    Some("credit_agricole".to_string())
                ),
            ],
            "both sides of the pair are under the institution the user chose"
        );
        let roots: i64 = pool
            .get()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM account_roots", [], |r| r.get(0))
            .unwrap();
        assert_eq!(roots, 1, "no second institution was made for the pair");
    }

    /// An account the statement already points at — one the user made by hand
    /// and gave the statement's number — is filed under the statement's
    /// institution when it has none, so the tree stays complete.
    #[test]
    fn a_hand_picked_account_with_no_institution_is_filed_under_it() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let outcomes = save(
            &pool,
            vec![draft(
                "credit_agricole:111:hash",
                "hash",
                "111",
                vec![line("Card", -10.0, day, "card")],
            )],
        );
        {
            let conn = pool.get().unwrap();
            conn.execute(
                "INSERT INTO accounts (id, name, type, opening_balance, note, created_at, updated_at)
                 VALUES ('hand', 'My current account', 'cash', 0.0, NULL, 1, 1)",
                [],
            )
            .unwrap();
            conn.execute(
                "UPDATE bank_statements SET account_id='hand' WHERE id=?1",
                rusqlite::params![outcomes[0].statement_id],
            )
            .unwrap();
        }

        import(&pool, &outcomes[0].statement_id, empty_request());

        let accounts = roots_of_accounts(&pool);
        assert_eq!(
            accounts.len(),
            1,
            "the hand-made account was used, not a new one"
        );
        let (name, root, source) = &accounts[0];
        assert_eq!(name, "My current account");
        assert!(root.is_some(), "it is filed under the institution");
        assert_eq!(source.as_deref(), Some("credit_agricole"));
    }

    /// The institution must be the statement's own. Another institution's
    /// root is refused rather than mixing two banks in one tree.
    #[test]
    fn another_institutions_root_is_refused() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let outcomes = save(
            &pool,
            vec![draft(
                "credit_agricole:111:hash",
                "hash",
                "111",
                vec![line("Card", -10.0, day, "card")],
            )],
        );
        insert_root(&pool, "ft", "Firstrade", Some("firstrade"));

        let refused = import_batch(
            &pool,
            vec![(outcomes[0].statement_id.clone(), request_under(Some("ft")))],
        )
        .unwrap();
        assert_eq!(
            refused[0].created, 0,
            "a Crédit Agricole statement cannot go under Firstrade"
        );
        let error = refused[0].lines[0].error.clone().unwrap_or_default();
        assert!(error.contains("Firstrade"), "the entry says why: {error}");
        assert!(roots_of_accounts(&pool).is_empty(), "no account was made");
    }

    /// A deleted institution is revived, not duplicated: the unique index on
    /// the root's source covers deleted rows too, so a second one would fail.
    #[test]
    fn a_deleted_institution_is_revived_by_an_import() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let outcomes = save(
            &pool,
            vec![draft(
                "credit_agricole:111:hash",
                "hash",
                "111",
                vec![line("Card", -10.0, day, "card")],
            )],
        );
        insert_root(&pool, "ca", "Crédit Agricole", Some("credit_agricole"));
        pool.get()
            .unwrap()
            .execute("UPDATE account_roots SET deleted_at=5 WHERE id='ca'", [])
            .unwrap();

        import(&pool, &outcomes[0].statement_id, empty_request());

        let deleted: Option<i64> = pool
            .get()
            .unwrap()
            .query_row(
                "SELECT deleted_at FROM account_roots WHERE id='ca'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(deleted, None, "the institution is live again");
        assert_eq!(roots_of_accounts(&pool)[0].1.as_deref(), Some("ca"));
    }

    /// Choosing a hand-made institution adopts it: it becomes the institution
    /// of the statement's source, and the accounts already under it take that
    /// source too, so a leaf's source still equals its root's.
    #[test]
    fn a_hand_made_institution_is_adopted_with_its_accounts() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let outcomes = save(
            &pool,
            vec![draft(
                "credit_agricole:111:hash",
                "hash",
                "111",
                vec![line("Card", -10.0, day, "card")],
            )],
        );
        insert_root(&pool, "mine", "Mes comptes", None);
        pool.get()
            .unwrap()
            .execute(
                "INSERT INTO accounts (id, name, type, opening_balance, note, created_at, updated_at, root_id)
                 VALUES ('cash-box', 'Cash box', 'cash', 0.0, NULL, 1, 1, 'mine')",
                [],
            )
            .unwrap();

        import_batch(
            &pool,
            vec![(
                outcomes[0].statement_id.clone(),
                request_under(Some("mine")),
            )],
        )
        .unwrap();

        let source: Option<String> = pool
            .get()
            .unwrap()
            .query_row(
                "SELECT source FROM account_roots WHERE id='mine'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(source.as_deref(), Some("credit_agricole"));
        for (name, root, source) in roots_of_accounts(&pool) {
            assert_eq!(
                root.as_deref(),
                Some("mine"),
                "{name} is under the chosen institution"
            );
            assert_eq!(
                source.as_deref(),
                Some("credit_agricole"),
                "{name} took its source"
            );
        }
    }

    /// The plan's example: a Firstrade export makes a broker root with a cash
    /// leaf. The securities leaf comes later, in Stage 3.
    #[test]
    fn a_brokerage_import_makes_a_broker_root_with_a_cash_leaf() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let mut statement = draft(
            "firstrade:acct:hash",
            "hash",
            "acct",
            vec![line("Dividend", 5.0, day, "dividend")],
        );
        statement.source = SourceId::Firstrade;
        statement.institution = "Firstrade".to_string();
        statement.account_name = "Firstrade".to_string();

        let outcomes = save(&pool, vec![statement]);
        import(&pool, &outcomes[0].statement_id, empty_request());

        assert_eq!(
            root_of(&pool),
            (
                "Firstrade".to_string(),
                "broker".to_string(),
                "firstrade".to_string()
            )
        );
        let (_, type_, root_id) = account_of(&pool);
        assert_eq!(type_, "cash", "a brokerage account is cash");
        assert!(root_id.is_some(), "the account is a leaf of the root");
    }

    /// One institution, one root: two accounts of the same source are leaves
    /// of the same root, not of two roots that happen to look alike.
    #[test]
    fn two_accounts_of_one_institution_share_one_root() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let mut eko = draft(
            "credit_agricole:111:hash",
            "hash",
            "111",
            vec![line("Coffee", -3.5, day, "coffee")],
        );
        eko.account_name = "Eko by CA".to_string();
        let mut ldd = draft(
            "credit_agricole:222:hash",
            "hash2",
            "222",
            vec![line("Saving", 100.0, day, "saving")],
        );
        ldd.account_name = "LDD Solidaire".to_string();

        let outcomes = save(&pool, vec![eko, ldd]);
        import(&pool, &outcomes[0].statement_id, empty_request());
        import(&pool, &outcomes[1].statement_id, empty_request());

        let conn = pool.get().unwrap();
        let roots: i64 = conn
            .query_row("SELECT COUNT(*) FROM account_roots", [], |r| r.get(0))
            .unwrap();
        assert_eq!(roots, 1, "one institution, one root");
        let leaves: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM accounts WHERE root_id IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(leaves, 2, "both accounts are leaves of it");
        let mut stmt = conn
            .prepare("SELECT type FROM accounts ORDER BY name")
            .unwrap();
        let types: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        // "Eko by CA" then "LDD Solidaire": cash, then savings.
        assert_eq!(types, vec!["cash".to_string(), "savings".to_string()]);
    }

    #[test]
    fn restaging_the_same_bytes_is_a_no_op() {
        let pool = db::init_memory().unwrap();
        let statement = draft(
            "credit_agricole:111:hash",
            "hash",
            "111",
            vec![line("Coffee", -3.5, ms(2026, 10, 1), "coffee")],
        );

        let first = save(&pool, vec![statement.clone()]);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].inserted_lines, 1);
        assert!(first[0].skipped_reason.is_none());

        let second = save(&pool, vec![statement]);
        assert_eq!(second[0].inserted_lines, 0);
        assert_eq!(second[0].pending_lines, 1);
        assert!(
            second[0].skipped_reason.is_some(),
            "the same hash must be recognised as already ingested"
        );

        let conn = pool.get().unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM bank_statement_lines", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn restaging_a_deleted_statement_revives_it() {
        let pool = db::init_memory().unwrap();
        let statement = draft(
            "credit_agricole:444:hash",
            "hash",
            "444",
            vec![line("Coffee", -3.5, ms(2026, 10, 4), "revive")],
        );
        let first = save(&pool, vec![statement.clone()]);
        let id = first[0].statement_id.clone();
        {
            let conn = pool.get().unwrap();
            conn.execute(
                "UPDATE bank_statements SET deleted_at=1 WHERE id=?1",
                rusqlite::params![id],
            )
            .unwrap();
        }

        // Dropping the same file again is the only way back from a mistaken
        // delete, so it must revive the row instead of reporting "already
        // ingested" for something the list no longer shows.
        let again = save(&pool, vec![statement]);
        assert_eq!(again[0].statement_id, id);
        assert!(again[0].skipped_reason.is_none());
        assert_eq!(again[0].inserted_lines, 1);

        let conn = pool.get().unwrap();
        let deleted: Option<i64> = conn
            .query_row(
                "SELECT deleted_at FROM bank_statements WHERE id=?1",
                rusqlite::params![id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(deleted.is_none(), "the revived statement must be visible");
    }

    #[test]
    fn a_line_seen_in_another_statement_is_stored_as_duplicate() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let a = draft(
            "credit_agricole:111:hash-a",
            "hash-a",
            "111",
            vec![line("Coffee", -3.5, day, "same-line")],
        );
        let b = draft(
            "credit_agricole:222:hash-b",
            "hash-b",
            "222",
            vec![line("Coffee", -3.5, day, "same-line")],
        );

        let outcomes = save(&pool, vec![a, b]);
        assert_eq!(outcomes[1].duplicate_lines, 1);

        let duplicate_line_id = {
            let conn = pool.get().unwrap();
            let (id, status, duplicate_of): (String, String, Option<String>) = conn
                .query_row(
                    "SELECT id, status, duplicate_of FROM bank_statement_lines
                     WHERE statement_id=?1",
                    rusqlite::params![outcomes[1].statement_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            assert_eq!(status, "duplicate");
            assert!(duplicate_of.is_some());
            id
        };

        // A duplicate is visible but not importable, even when selected by id.
        let request = ImportRequest {
            lines: vec![ImportLine {
                id: duplicate_line_id,
                action: store::ImportAction::Import,
                type_: None,
                category: None,
                counterpart_account_id: None,
            }],
            root_id: None,
            counterpart_account_id: None,
            auto_link: None,
        };
        let outcome = import(&pool, &outcomes[1].statement_id, request);
        assert_eq!(outcome.created, 0);
        assert_eq!(outcome.lines[0].status, "duplicate");
    }

    /// A discarded statement is not something the user still holds. Its lines
    /// must not turn a fresh entry into a duplicate: the re-dropped file would
    /// stage every entry as `duplicate`, leaving nothing to import, and the
    /// file would still be moved to `parsed/` as if it had been.
    #[test]
    fn a_line_seen_only_in_a_discarded_statement_is_not_a_duplicate() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let a = draft(
            "credit_agricole:111:hash-a",
            "hash-a",
            "111",
            vec![line("Coffee", -3.5, day, "same-line")],
        );
        let b = draft(
            "credit_agricole:222:hash-b",
            "hash-b",
            "222",
            vec![line("Coffee", -3.5, day, "same-line")],
        );

        let first = save(&pool, vec![a]);
        {
            let conn = pool.get().unwrap();
            conn.execute(
                "UPDATE bank_statements SET deleted_at=1 WHERE id=?1",
                rusqlite::params![first[0].statement_id],
            )
            .unwrap();
        }

        let second = save(&pool, vec![b]);
        assert_eq!(second[0].duplicate_lines, 0);
        assert_eq!(
            line_states(&pool, &second[0].statement_id),
            vec![("pending".to_string(), None)],
            "a discarded statement claims nothing, so the entry stays importable"
        );
    }

    /// An ignored statement is the same claim as a discarded one: the user said
    /// "not this file", so its lines must not make another file's entry a
    /// duplicate.
    #[test]
    fn a_line_seen_only_in_an_ignored_statement_is_not_a_duplicate() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let a = draft(
            "credit_agricole:111:hash-a",
            "hash-a",
            "111",
            vec![line("Coffee", -3.5, day, "same-line")],
        );
        let b = draft(
            "credit_agricole:222:hash-b",
            "hash-b",
            "222",
            vec![line("Coffee", -3.5, day, "same-line")],
        );

        let first = save(&pool, vec![a]);
        {
            let conn = pool.get().unwrap();
            conn.execute(
                "UPDATE bank_statements SET status='ignored' WHERE id=?1",
                rusqlite::params![first[0].statement_id],
            )
            .unwrap();
        }

        let second = save(&pool, vec![b]);
        assert_eq!(second[0].duplicate_lines, 0);
        assert_eq!(
            line_states(&pool, &second[0].statement_id),
            vec![("pending".to_string(), None)],
            "an ignored statement claims nothing, so the entry stays importable"
        );
    }

    /// A re-read has to recompute the derived verdicts. A line that was a
    /// duplicate because a now-discarded statement held it has to come back as
    /// `pending`. The stale derived line is deleted first: leaving it would
    /// make the re-insert a no-op on `(statement_id, fingerprint)` and keep the
    /// old `duplicate` verdict forever.
    #[test]
    fn a_restage_replaces_a_stale_duplicate_line_with_a_pending_one() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let a = draft(
            "credit_agricole:111:hash-a",
            "hash-a",
            "111",
            vec![line("Coffee", -3.5, day, "same-line")],
        );
        let b = draft(
            "credit_agricole:222:hash-b",
            "hash-b",
            "222",
            vec![line("Coffee", -3.5, day, "same-line")],
        );

        let first = save(&pool, vec![a]);
        let second = save(&pool, vec![b]);
        assert_eq!(second[0].duplicate_lines, 1, "a live statement claims it");
        assert_eq!(
            line_states(&pool, &second[0].statement_id),
            vec![(
                "duplicate".to_string(),
                Some(line_ids(&pool, &first[0].statement_id)[0].clone()),
            )],
            "the duplicate names the line it was kept from",
        );

        // The claimer is discarded, so it claims nothing any more.
        {
            let conn = pool.get().unwrap();
            conn.execute(
                "UPDATE bank_statements SET deleted_at=1 WHERE id=?1",
                rusqlite::params![first[0].statement_id],
            )
            .unwrap();
        }

        // Same source_key, different bytes: the re-read branch.
        let again = draft(
            "credit_agricole:222:hash-b",
            "hash-b2",
            "222",
            vec![line("Coffee", -3.5, day, "same-line")],
        );
        let outcomes = save(&pool, vec![again]);
        assert_eq!(outcomes[0].statement_id, second[0].statement_id);
        assert_eq!(outcomes[0].duplicate_lines, 0);
        assert_eq!(
            line_states(&pool, &outcomes[0].statement_id),
            vec![("pending".to_string(), None)],
            "the stale duplicate is gone, not kept beside the fresh line"
        );
    }

    /// An `error` line is derived too: the import failed, nothing was booked,
    /// and re-reading the file is the retry. The failed line has to be deleted
    /// before the fresh one is inserted, or the insert is ignored and the line
    /// stays broken forever.
    #[test]
    fn a_restage_replaces_an_errored_line_with_a_pending_one() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let mut usd = line("Coffee", -3.5, day, "usd-line");
        usd.currency_code = "USD".to_string();

        let first = save(
            &pool,
            vec![draft(
                "credit_agricole:111:hash-a",
                "hash-a",
                "111",
                vec![usd.clone()],
            )],
        );

        // No USD/EUR rate is seeded, so the import cannot book the line.
        let outcome = import(&pool, &first[0].statement_id, empty_request());
        assert_eq!(outcome.errors, 1);
        assert_eq!(
            line_states(&pool, &first[0].statement_id),
            vec![("error".to_string(), None)],
        );

        // Same source_key, different bytes: the re-read branch.
        let again = draft("credit_agricole:111:hash-a", "hash-a2", "111", vec![usd]);
        let outcomes = save(&pool, vec![again]);
        assert_eq!(outcomes[0].statement_id, first[0].statement_id);
        assert_eq!(outcomes[0].inserted_lines, 1);
        assert_eq!(
            line_states(&pool, &outcomes[0].statement_id),
            vec![("pending".to_string(), None)],
            "the failed line is derived, so a re-read retries it"
        );
    }

    /// The trap the no-op used to spring. The file sources put the bytes in
    /// the `source_key`, so re-dropping a file is always "the same bytes" --
    /// and a statement whose entries are all duplicates holds nothing the user
    /// can act on. Reporting "already ingested" for it left the stale verdict
    /// in place forever: the claim belonged to a statement the user had
    /// discarded, so nothing was claiming the content any more.
    #[test]
    fn a_live_statement_whose_entries_all_duplicate_is_read_again() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let a = draft(
            "credit_agricole:111:hash-a",
            "hash-a",
            "111",
            vec![line("Coffee", -3.5, day, "same-line")],
        );
        let b = draft(
            "credit_agricole:222:hash-b",
            "hash-b",
            "222",
            vec![line("Coffee", -3.5, day, "same-line")],
        );

        let first = save(&pool, vec![a]);
        let second = save(&pool, vec![b]);
        assert_eq!(second[0].duplicate_lines, 1, "the live statement claims it");

        // The claimer is discarded, so it claims nothing any more.
        {
            let conn = pool.get().unwrap();
            conn.execute(
                "UPDATE bank_statements SET deleted_at=1 WHERE id=?1",
                rusqlite::params![first[0].statement_id],
            )
            .unwrap();
        }

        // The same file again, byte for byte.
        let again = draft(
            "credit_agricole:222:hash-b",
            "hash-b",
            "222",
            vec![line("Coffee", -3.5, day, "same-line")],
        );
        let outcomes = save(&pool, vec![again]);
        assert!(
            outcomes[0].skipped_reason.is_none(),
            "nothing left to act on means the statement is read again"
        );
        assert_eq!(outcomes[0].inserted_lines, 1);
        assert_eq!(
            line_states(&pool, &outcomes[0].statement_id),
            vec![("pending".to_string(), None)],
            "the released claim is released: the entry is importable again"
        );
    }

    /// An entry the user has already acted on keeps the statement a no-op.
    /// Re-reading it would touch rows the user decided about.
    #[test]
    fn an_unchanged_statement_with_an_imported_entry_is_a_no_op() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let statement = draft(
            "credit_agricole:111:hash-a",
            "hash-a",
            "111",
            vec![line("Coffee", -3.5, day, "coffee")],
        );

        let first = save(&pool, vec![statement.clone()]);
        let outcome = import(&pool, &first[0].statement_id, empty_request());
        assert_eq!(outcome.created, 1);
        assert_eq!(
            line_states(&pool, &first[0].statement_id),
            vec![("imported".to_string(), None)],
        );

        let again = save(&pool, vec![statement]);
        assert!(
            again[0].skipped_reason.is_some(),
            "an imported entry is the user's own decision and settles the statement"
        );
        assert_eq!(again[0].inserted_lines, 0);
        assert_eq!(
            line_states(&pool, &first[0].statement_id),
            vec![("imported".to_string(), None)],
        );
        // Importing again adds nothing, so it is no event.
        let again = import(&pool, &first[0].statement_id, empty_request());
        assert_eq!(again.created, 0);
        let events: i64 = pool
            .get()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM events WHERE kind = 'statement.imported'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(events, 1);
    }

    /// The feed re-syncs on demand and its payload covers every month at
    /// once, so an unchanged payload must leave every month alone. A month
    /// waiting for review holds a pending entry, and a month already reviewed
    /// holds an imported one: both settle it.
    #[test]
    fn an_unchanged_feed_month_is_a_no_op() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let month = feed_draft(
            "2026-10",
            "payload-hash",
            "acct-1",
            vec![line("Dividend", 12.0, day, "dividend")],
        );

        let first = save(&pool, vec![month.clone()]);
        assert_eq!(first[0].inserted_lines, 1);

        let again = save(&pool, vec![month]);
        assert!(
            again[0].skipped_reason.is_some(),
            "an unchanged feed month is already ingested"
        );
        assert_eq!(again[0].inserted_lines, 0);
        assert_eq!(again[0].pending_lines, 1);
    }

    /// The cost of the literal rule, kept visible: a month whose entries are
    /// all informational -- a month of trades and nothing else -- holds no
    /// entry the user can act on, so it is read again on every sync. Nothing
    /// is lost (the entries come back with the same ids), but the statement is
    /// touched.
    #[test]
    fn an_informational_only_feed_month_is_read_again() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 1);
        let month = feed_draft(
            "2026-10",
            "payload-hash",
            "acct-1",
            vec![trade_line("Bought 7 VOO", day, "vovo")],
        );

        let first = save(&pool, vec![month.clone()]);
        assert_eq!(
            first[0].inserted_lines, 0,
            "a trade is not an importable line"
        );
        assert_eq!(
            line_states(&pool, &first[0].statement_id),
            vec![("informational".to_string(), None)],
        );

        let again = save(&pool, vec![month]);
        assert!(
            again[0].skipped_reason.is_none(),
            "no entry the user can act on means the month is read again"
        );
        assert_eq!(
            line_states(&pool, &first[0].statement_id),
            vec![("informational".to_string(), None)],
            "and it comes back the same"
        );
    }

    #[test]
    fn high_confidence_pair_imports_as_one_transfer() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 16);
        let debit = draft(
            "credit_agricole:111:hash-out",
            "hash-out",
            "111",
            vec![line(
                "Virement émis VIR INST vers Trading 212 36873033",
                -1000.0,
                day,
                "out",
            )],
        );
        let credit = draft(
            "credit_agricole:222:hash-in",
            "hash-in",
            "222",
            vec![line(
                "Virement en votre faveur DE MONSIEUR MONTES",
                1000.0,
                day,
                "in",
            )],
        );

        let outcomes = save(&pool, vec![debit, credit]);
        {
            let conn = pool.get().unwrap();
            let (status, confidence): (String, f64) = conn
                .query_row("SELECT status, confidence FROM transfer_matches", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .unwrap();
            assert_eq!(status, "auto");
            assert!(confidence >= 0.95, "confidence was {confidence}");
        }

        // Selecting only the debit side expands to its counterpart.
        let outcome = import(&pool, &outcomes[0].statement_id, empty_request());
        assert_eq!(outcome.created, 1, "{:?}", outcome.lines);
        assert_eq!(outcome.lines.len(), 2);

        let transaction_id = outcome.lines[0].transaction_id.clone().unwrap();
        assert_eq!(
            outcome.lines[1].transaction_id.as_deref(),
            Some(transaction_id.as_str())
        );

        let conn = pool.get().unwrap();
        let (type_, amount, from, to): (String, f64, String, String) = conn
            .query_row(
                "SELECT type, amount, account_id, to_account_id FROM transactions WHERE id=?1",
                rusqlite::params![transaction_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(type_, "transfer");
        assert_eq!(amount, 1000.0);
        assert_ne!(from, to, "a transfer must have two distinct accounts");

        let imported: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM bank_statement_lines
                 WHERE status='imported' AND transaction_id=?1",
                rusqlite::params![transaction_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(imported, 2);

        // One transfer added, one import; both events of the import.
        let events: Vec<(String, String)> = conn
            .prepare("SELECT kind, subject_id FROM events ORDER BY seq")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            events,
            [
                ("transaction.added".to_string(), transaction_id),
                (
                    "statement.imported".to_string(),
                    outcomes[0].statement_id.clone()
                ),
            ]
        );
    }

    /// A failed import leaves both sides of a transfer in `error`. Retrying
    /// them must book the transfer as one row again, not as two separate
    /// entries: the money moved between two of the user's own accounts, and
    /// booking it as an expense and an income would misread it.
    #[test]
    fn a_failed_transfer_pair_is_retried_as_one_transfer() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 16);
        let mut out = line("Virement émis VIR", -1000.0, day, "out");
        out.currency_code = "USD".to_string();
        let mut inn = line("Virement en votre faveur", 1000.0, day, "in");
        inn.currency_code = "USD".to_string();

        let debit = draft("credit_agricole:111:hash-out", "hash-out", "111", vec![out]);
        let credit = draft("credit_agricole:222:hash-in", "hash-in", "222", vec![inn]);
        let outcomes = save(&pool, vec![debit, credit]);

        // No USD/EUR rate is seeded, so the import cannot book either side.
        let failed = import(&pool, &outcomes[0].statement_id, empty_request());
        assert_eq!(failed.created, 0);
        assert_eq!(failed.errors, 1, "the pair is one thing that failed");
        assert_eq!(
            line_states(&pool, &outcomes[0].statement_id),
            vec![("error".to_string(), None)],
        );
        assert_eq!(
            line_states(&pool, &outcomes[1].statement_id),
            vec![("error".to_string(), None)],
            "the counterpart failed with it"
        );

        // The retry: the user ticks both entries again. The rate that was
        // missing has arrived by now.
        {
            let conn = pool.get().unwrap();
            conn.execute(
                "INSERT INTO fx_rates (code, base_code, rate_date, rate_to_base, updated_at)
                 VALUES ('USD', 'EUR', '2026-10-16', 0.92, 1)",
                [],
            )
            .unwrap();
        }
        let out_id = line_ids(&pool, &outcomes[0].statement_id)[0].clone();
        let in_id = line_ids(&pool, &outcomes[1].statement_id)[0].clone();
        let retry = import(
            &pool,
            &outcomes[0].statement_id,
            ImportRequest {
                lines: vec![
                    ImportLine {
                        id: out_id,
                        action: store::ImportAction::Import,
                        type_: None,
                        category: None,
                        counterpart_account_id: None,
                    },
                    ImportLine {
                        id: in_id,
                        action: store::ImportAction::Import,
                        type_: None,
                        category: None,
                        counterpart_account_id: None,
                    },
                ],
                root_id: None,
                counterpart_account_id: None,
                auto_link: Some(true),
            },
        );
        assert_eq!(retry.created, 1, "the pair is one transfer, not two rows");

        let conn = pool.get().unwrap();
        let transactions: i64 = conn
            .query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(transactions, 1, "one transfer, not two entries");
        let (type_,): (String,) = conn
            .query_row("SELECT type FROM transactions", [], |r| Ok((r.get(0)?,)))
            .unwrap();
        assert_eq!(type_, "transfer");
    }

    /// Importing one side on its own must not later be "upgraded" into a pair:
    /// the pair would be a second transaction for the same money and would
    /// repoint the first line at it.
    #[test]
    fn a_pair_whose_other_side_is_already_imported_is_not_created() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 16);
        let debit = draft(
            "credit_agricole:111:hash-out",
            "hash-out",
            "111",
            vec![line(
                "Virement émis VIR INST vers Trading 212 36873033",
                -1000.0,
                day,
                "out",
            )],
        );
        let credit = draft(
            "credit_agricole:222:hash-in",
            "hash-in",
            "222",
            vec![line(
                "Virement en votre faveur DE MONSIEUR MONTES",
                1000.0,
                day,
                "in",
            )],
        );
        let outcomes = save(&pool, vec![debit, credit]);

        let debit_line_id: String = {
            let conn = pool.get().unwrap();
            conn.query_row(
                "SELECT id FROM bank_statement_lines WHERE statement_id=?1",
                rusqlite::params![outcomes[0].statement_id],
                |r| r.get(0),
            )
            .unwrap()
        };
        let request = ImportRequest {
            lines: vec![ImportLine {
                id: debit_line_id,
                action: store::ImportAction::Import,
                type_: None,
                category: None,
                counterpart_account_id: None,
            }],
            root_id: None,
            counterpart_account_id: None,
            auto_link: Some(false),
        };
        let first = import(&pool, &outcomes[0].statement_id, request);
        assert_eq!(first.created, 1, "{:?}", first.lines);
        let first_transaction = first.lines[0].transaction_id.clone().unwrap();

        // The other side is still pending, but its counterpart is already
        // booked, so it imports alone instead of forming a transfer.
        let second = import(&pool, &outcomes[1].statement_id, empty_request());
        assert_eq!(second.created, 1, "{:?}", second.lines);
        assert_ne!(
            second.lines[0].transaction_id.as_deref(),
            Some(first_transaction.as_str())
        );

        let conn = pool.get().unwrap();
        let transactions: i64 = conn
            .query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(transactions, 2, "one transaction per imported line");
        let status: String = conn
            .query_row("SELECT status FROM transfer_matches", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "dismissed");
    }

    /// The two sides of a CA transfer live in different account sections, so
    /// the review screen only has one of them in its own line list. The detail
    /// response has to carry the counterpart, or the transfer group would be
    /// invisible exactly when it matters.
    #[tokio::test]
    async fn detail_includes_a_counterpart_from_another_statement() {
        let pool = db::init_memory().unwrap();
        let day = ms(2026, 10, 16);
        let debit = draft(
            "credit_agricole:111:hash-out",
            "hash-out",
            "111",
            vec![line(
                "Virement émis VIR INST vers Trading 212 36873033",
                -1000.0,
                day,
                "out",
            )],
        );
        let credit = draft(
            "credit_agricole:222:hash-in",
            "hash-in",
            "222",
            vec![line(
                "Virement en votre faveur DE MONSIEUR MONTES",
                1000.0,
                day,
                "in",
            )],
        );
        let outcomes = save(&pool, vec![debit, credit]);

        let (port, handle) = crate::server::start_test_server_with_db(pool).await;
        let body: serde_json::Value = reqwest::Client::new()
            .get(format!(
                "http://127.0.0.1:{port}/statements/{}",
                outcomes[0].statement_id
            ))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        let matches = body["matches"].as_array().unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0]["status"], "auto");
        assert!(
            matches[0]["debit"]["description"]
                .as_str()
                .unwrap()
                .contains("Trading 212"),
            "the debit side is missing: {matches:?}"
        );
        assert!(
            matches[0]["credit"]["description"]
                .as_str()
                .unwrap()
                .contains("MONTES"),
            "the counterpart from the other statement is missing: {matches:?}"
        );
        handle.abort();
    }

    #[test]
    fn a_tombstoned_transaction_is_never_resurrected() {
        let pool = db::init_memory().unwrap();
        let statement = draft(
            "credit_agricole:333:hash",
            "hash",
            "333",
            vec![line("Coffee", -3.5, ms(2026, 10, 2), "solo")],
        );
        let outcomes = save(&pool, vec![statement]);
        let statement_id = outcomes[0].statement_id.clone();

        let first = import(&pool, &statement_id, empty_request());
        assert_eq!(first.created, 1);
        let transaction_id = first.lines[0].transaction_id.clone().unwrap();

        {
            let conn = pool.get().unwrap();
            conn.execute(
                "UPDATE transactions SET deleted_at=?1 WHERE id=?2",
                rusqlite::params![ms(2026, 10, 3), transaction_id],
            )
            .unwrap();
            // Put the line back in the state a user would see if they deleted
            // the transaction and asked for the statement again.
            conn.execute(
                "UPDATE bank_statement_lines SET status='pending', transaction_id=NULL WHERE statement_id=?1",
                rusqlite::params![statement_id],
            )
            .unwrap();
        }

        let second = import(&pool, &statement_id, empty_request());
        assert_eq!(second.created, 0);
        assert_eq!(second.errors, 1);
        let error = second.lines[0].error.as_deref().unwrap_or_default();
        assert!(
            error.contains("deleted"),
            "unexpected import error: {error}"
        );

        let conn = pool.get().unwrap();
        let deleted: Option<i64> = conn
            .query_row(
                "SELECT deleted_at FROM transactions WHERE id=?1",
                rusqlite::params![transaction_id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(deleted.is_some(), "the tombstone must survive the import");
    }

    #[test]
    fn import_uses_the_latest_fx_snapshot_on_or_before_the_line() {
        let pool = db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            for (date, rate) in [
                ("2026-10-01", 0.90),
                ("2026-10-05", 0.95),
                ("2026-10-10", 0.99),
            ] {
                conn.execute(
                    "INSERT INTO fx_rates (code, base_code, rate_date, rate_to_base, updated_at)
                     VALUES ('USD', 'EUR', ?1, ?2, 1)",
                    rusqlite::params![date, rate],
                )
                .unwrap();
            }
        }

        let mut usd_line = line("Broker fee", -10.0, ms(2026, 10, 7), "usd-line");
        usd_line.currency_code = "USD".to_string();
        let mut statement = draft("firstrade:acct:hash", "hash", "acct", vec![usd_line]);
        statement.source = SourceId::Firstrade;
        statement.currency_code = "USD".to_string();

        let outcomes = save(&pool, vec![statement]);
        let outcome = import(&pool, &outcomes[0].statement_id, empty_request());
        assert_eq!(outcome.created, 1, "{:?}", outcome.lines);

        let conn = pool.get().unwrap();
        let (rate, amount_base): (f64, f64) = conn
            .query_row(
                "SELECT rate_used, amount_base FROM transactions WHERE id=?1",
                rusqlite::params![outcome.lines[0].transaction_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(rate, 0.95, "must pick 2026-10-05, not a later snapshot");
        assert!((amount_base - 9.5).abs() < 1e-9);
    }

    #[tokio::test]
    async fn pull_fx_rates_falls_back_to_the_previous_snapshot() {
        let pool = db::init_memory().unwrap();
        {
            let conn = pool.get().unwrap();
            for (code, date, rate) in [
                ("USD", "2026-10-01", 0.90),
                ("USD", "2026-10-05", 0.95),
                ("USD", "2026-10-10", 0.99),
                ("GBP", "2026-10-10", 1.20),
            ] {
                conn.execute(
                    "INSERT INTO fx_rates (code, base_code, rate_date, rate_to_base, updated_at)
                     VALUES (?1, 'EUR', ?2, ?3, 1)",
                    rusqlite::params![code, date, rate],
                )
                .unwrap();
            }
        }

        let (port, handle) = crate::server::start_test_server_with_db(pool).await;
        let body: serde_json::Value = reqwest::Client::new()
            .get(format!(
                "http://127.0.0.1:{port}/fx-rates?base=EUR&date=2026-10-07&since=0"
            ))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        let items = body["items"].as_array().unwrap();
        assert_eq!(
            items.len(),
            1,
            "only USD has a snapshot on or before the date"
        );
        assert_eq!(items[0]["code"], "USD");
        assert_eq!(items[0]["rateToBase"], 0.95);
        assert_eq!(items[0]["date"], "2026-10-05");
        handle.abort();
    }

    /// A file-backed db, unlike `start_test_server`'s `:memory:` default:
    /// note audio bytes live at `<db_dir>/note_audio/<id>.mp3`, so the test
    /// needs a real directory for that path to resolve into.
    async fn start_notes_test_server() -> (u16, tokio::task::JoinHandle<()>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("maia-test-notes-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string())
            .with_bind_addr("0.0.0.0:0");
        let pool = crate::db::init_db(&config.db_path).unwrap();
        let (port, handle) = crate::server::start_test_server_with_config(config, pool).await;
        (port, handle, dir)
    }

    /// Same as [start_notes_test_server], but with the markdown mirror
    /// configured against [notes_dir] — the push handler only reconciles
    /// the mirror when `notes_dir` is set.
    async fn start_notes_test_server_with_mirror(
        notes_dir: &std::path::Path,
    ) -> (u16, tokio::task::JoinHandle<()>, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("maia-test-notes-mirror-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string())
            .with_bind_addr("0.0.0.0:0");
        config.notes_dir = Some(notes_dir.to_path_buf());
        let pool = crate::db::init_db(&config.db_path).unwrap();
        let (port, handle) = crate::server::start_test_server_with_config(config, pool).await;
        (port, handle, dir)
    }

    #[tokio::test]
    async fn pushing_a_note_writes_its_markdown_file_immediately_and_delete_removes_it() {
        let notes_root = std::env::temp_dir().join(format!(
            "maia-test-notes-mirror-dir-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&notes_root).unwrap();
        let (port, handle, db_dir) = start_notes_test_server_with_mirror(&notes_root).await;
        let client = reqwest::Client::new();
        let base = format!("http://127.0.0.1:{port}");

        let resp = client
            .post(format!("{base}/notes"))
            .header("Authorization", "Bearer test-key")
            .json(&serde_json::json!({
                "notes": [{
                    "id": "note-mirror-1",
                    "title": "Pushed From Phone",
                    "body": "hello\n",
                    "updatedAt": 1000,
                    "createdAt": 1000,
                }],
                "noteTags": [],
                "noteAudio": [],
                "deleted": [],
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);

        // No watcher sweep or debounce wait needed: the push handler itself
        // reconciles the mirror synchronously before responding.
        let files: Vec<_> = std::fs::read_dir(&notes_root)
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(
            files.len(),
            1,
            "note must be mirrored to disk immediately after the push"
        );
        let content = std::fs::read_to_string(files[0].path()).unwrap();
        assert!(content.contains("id: note-mirror-1"));
        assert!(content.contains("hello"));

        // Deleting from the phone removes the file — and it must not come back.
        let resp = client
            .post(format!("{base}/notes"))
            .header("Authorization", "Bearer test-key")
            .json(&serde_json::json!({
                "notes": [],
                "noteTags": [],
                "noteAudio": [],
                "deleted": ["note-mirror-1"],
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(
            std::fs::read_dir(&notes_root).unwrap().count(),
            0,
            "delete must remove the file, not recreate it"
        );

        handle.abort();
        let _ = std::fs::remove_dir_all(&db_dir);
        let _ = std::fs::remove_dir_all(&notes_root);
    }

    #[tokio::test]
    async fn pull_notes_includes_note_audio_and_the_clip_is_served_byte_for_byte() {
        let (port, handle, dir) = start_notes_test_server().await;
        let client = reqwest::Client::new();
        let base = format!("http://127.0.0.1:{port}");

        let resp = client
            .post(format!("{base}/notes"))
            .header("Authorization", "Bearer test-key")
            .json(&serde_json::json!({
                "notes": [{
                    "id": "note-1",
                    "title": "Grocery List",
                    "body": "milk\neggs\n",
                    "updatedAt": 1000,
                    "createdAt": 1000,
                }],
                "noteTags": [],
                "noteAudio": [],
                "deleted": [],
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);

        let clip_bytes = b"\x49\x44\x33fake-mp3-bytes";
        let form = reqwest::multipart::Form::new()
            .text(
                "noteAudio",
                serde_json::json!({
                    "id": "clip-1",
                    "noteId": "note-1",
                    "audioPath": "ignored-by-the-server",
                    "durationMs": 4200,
                    "position": 0,
                    "createdAt": 1500,
                })
                .to_string(),
            )
            .part(
                "audio",
                reqwest::multipart::Part::bytes(clip_bytes.to_vec())
                    .file_name("clip-1.mp3")
                    .mime_str("audio/mpeg")
                    .unwrap(),
            );
        let resp = client
            .post(format!("{base}/notes"))
            .header("Authorization", "Bearer test-key")
            .multipart(form)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);

        let pulled: serde_json::Value = client
            .get(format!("{base}/notes?since=0"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let note_audio = pulled["noteAudio"].as_array().unwrap();
        assert_eq!(note_audio.len(), 1);
        assert_eq!(note_audio[0]["id"], "clip-1");
        assert_eq!(note_audio[0]["noteId"], "note-1");
        assert_eq!(note_audio[0]["durationMs"], 4200);
        assert!(
            note_audio[0].get("audioPath").is_none(),
            "bytes stay server-side"
        );

        // The clip is served back byte-for-byte.
        let resp = client
            .get(format!("{base}/notes/audio/clip-1"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(
            resp.headers()["content-type"].to_str().unwrap(),
            "audio/mpeg"
        );
        assert_eq!(resp.bytes().await.unwrap().as_ref(), clip_bytes);

        // A missing/wrong id 404s rather than erroring.
        let resp = client
            .get(format!("{base}/notes/audio/no-such-clip"))
            .header("Authorization", "Bearer test-key")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 404);

        // No Bearer key, no bytes.
        let resp = client
            .get(format!("{base}/notes/audio/clip-1"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 401);

        handle.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
