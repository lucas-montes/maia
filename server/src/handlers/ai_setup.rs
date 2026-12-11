//! Settings › Models & pipelines: the models, each task's routes and field
//! trust, read and changed (`crate::ai_setup`). Every change is applied at
//! once (`AppState::reload_ai`).
//!
//! Only from this computer: a model's address decides where its API key is
//! sent, so nobody on the network may change it.

use std::{collections::BTreeMap, net::SocketAddr};

use axum::{
    Json, Router,
    extract::{ConnectInfo, Path, Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use maia_read::{
    ai_setup::{self, Route},
    config::Task,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    ai_setup::{ModelInput, Refusal},
    db,
    error::ErrorBody,
    server::AppState,
};

type ApiError = (StatusCode, Json<ErrorBody>);

fn error(status: StatusCode, message: impl Into<String>) -> ApiError {
    (
        status,
        Json(ErrorBody {
            message: message.into(),
        }),
    )
}

fn internal(e: impl std::fmt::Display) -> ApiError {
    error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

fn refused(r: Refusal) -> ApiError {
    match r {
        Refusal::NotFound(m) => error(StatusCode::NOT_FOUND, m),
        Refusal::Conflict(m) => error(StatusCode::CONFLICT, m),
        Refusal::Invalid(m) => error(StatusCode::BAD_REQUEST, m),
    }
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/ai/models", get(list_models).post(add_model))
        .route(
            "/ai/models/:id",
            axum::routing::patch(update_model).delete(delete_model),
        )
        .route("/ai/models/:id/test", post(test_model))
        .route("/ai/pipelines", get(list_pipelines))
        .route("/ai/pipelines/:task", get(get_pipeline).put(put_pipeline))
        .route("/ai/trust/:task", get(get_trust).put(put_trust))
        .route_layer(middleware::from_fn(this_machine_only))
}

async fn this_machine_only(request: Request, next: Next) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip().to_canonical());
    if peer.is_some_and(|ip| ip.is_loopback()) {
        return next.run(request).await;
    }
    error(
        StatusCode::FORBIDDEN,
        "models are only changed on the computer maia runs on",
    )
    .into_response()
}

fn task(name: &str) -> Result<Task, ApiError> {
    Task::parse(name).ok_or_else(|| {
        error(
            StatusCode::NOT_FOUND,
            format!(
                "no task {name}: {}",
                Task::ALL.map(|t| t.api_name()).join(", ")
            ),
        )
    })
}

/// Applies a change to the running server. The change is saved either way;
/// a failure to apply it is logged and shows at the next start.
fn apply(state: &AppState) {
    if let Err(e) = state.reload_ai() {
        tracing::error!(error = %e, "a model change was saved but could not be applied");
    }
}

/// `GET /ai/models`: every model, whether its key is set (never the key) and
/// the pipelines it is in.
async fn list_models(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let setup = ai_setup::load(&*state.db.get().map_err(internal)?).map_err(internal)?;
    let keys = crate::ai_setup::keys(&state.config);
    let models: Vec<Value> = setup
        .models
        .iter()
        .map(|m| {
            let mut v = serde_json::to_value(m).unwrap_or_default();
            v["keySet"] = json!(keys.get(&m.id).is_some_and(|k| !k.is_empty()));
            v["tasks"] = json!(
                Task::ALL
                    .into_iter()
                    .filter(|t| setup.tasks_of(&m.id).contains(&t.key()))
                    .map(|t| t.api_name())
                    .collect::<Vec<_>>()
            );
            v
        })
        .collect();
    Ok(Json(json!({
        "models": models,
        "secretsFile": state.config.secrets_file.display().to_string(),
    })))
}

/// `POST /ai/models`: adds one (`201`).
async fn add_model(
    State(state): State<AppState>,
    Json(input): Json<ModelInput>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let id = crate::ai_setup::add_model(
        &*state.db.get().map_err(internal)?,
        input,
        db::server_time_ms(),
    )
    .map_err(refused)?;
    apply(&state);
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

/// `PATCH /ai/models/:id`: the fields sent change; `null` clears one.
async fn update_model(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<ModelInput>,
) -> Result<StatusCode, ApiError> {
    crate::ai_setup::update_model(
        &*state.db.get().map_err(internal)?,
        &id,
        input,
        db::server_time_ms(),
    )
    .map_err(refused)?;
    apply(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /ai/models/:id`: `409` naming the pipelines that use it.
async fn delete_model(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    crate::ai_setup::delete_model(&*state.db.get().map_err(internal)?, &id).map_err(refused)?;
    apply(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /ai/models/:id/test`: one tiny structured request, with its key,
/// and how long it took or why it failed. A disabled model can be tested.
async fn test_model(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let setup = ai_setup::load(&*state.db.get().map_err(internal)?).map_err(internal)?;
    let Some(row) = setup.models.iter().find(|m| m.id == id) else {
        return Err(error(StatusCode::NOT_FOUND, format!("no model {id}")));
    };
    let keys = crate::ai_setup::keys(&state.config);
    let Some(spec) = row.spec(keys.get(&id).map(String::as_str).unwrap_or_default()) else {
        return Err(error(
            StatusCode::BAD_REQUEST,
            format!("unknown provider {}", row.provider),
        ));
    };
    let model = ai::Model::from_spec(&spec);
    let started = std::time::Instant::now();
    let answer = model
        .generate_json(
            "You are a connectivity check.".into(),
            "Answer with {\"ok\": true}.".into(),
            json!({ "type": "object", "properties": { "ok": { "type": "boolean" } }, "required": ["ok"] }),
        )
        .await;
    let latency_ms = started.elapsed().as_millis() as u64;
    Ok(Json(match answer {
        Ok(Some(_)) => json!({ "ok": true, "latencyMs": latency_ms }),
        Ok(None) => json!({
            "ok": false, "latencyMs": latency_ms,
            "error": "it answered, but not with JSON: it may not support structured output",
        }),
        Err(e) => json!({ "ok": false, "latencyMs": latency_ms, "error": e.to_string() }),
    }))
}

/// `GET /ai/pipelines`: every task's routes, in order.
async fn list_pipelines(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let setup = ai_setup::load(&*state.db.get().map_err(internal)?).map_err(internal)?;
    let pipelines: serde_json::Map<String, Value> = Task::ALL
        .into_iter()
        .map(|t| {
            let routes = setup.routes.get(t.key()).cloned().unwrap_or_default();
            (t.api_name().to_string(), json!(routes))
        })
        .collect();
    Ok(Json(json!({ "pipelines": pipelines })))
}

async fn get_pipeline(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let t = task(&name)?;
    let setup = ai_setup::load(&*state.db.get().map_err(internal)?).map_err(internal)?;
    let routes = setup.routes.get(t.key()).cloned().unwrap_or_default();
    Ok(Json(json!({ "task": t.api_name(), "routes": routes })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Routes {
    routes: Vec<Route>,
}

/// `PUT /ai/pipelines/:task {routes}`: replaces its routes, in order.
async fn put_pipeline(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(body): Json<Routes>,
) -> Result<StatusCode, ApiError> {
    let t = task(&name)?;
    crate::ai_setup::set_routes(&*state.db.get().map_err(internal)?, t, &body.routes)
        .map_err(refused)?;
    apply(&state);
    Ok(StatusCode::NO_CONTENT)
}

async fn get_trust(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let t = task(&name)?;
    let groups = ai_setup::trust(&*state.db.get().map_err(internal)?, t).map_err(internal)?;
    Ok(Json(json!({
        "task": t.api_name(),
        "fieldGroups": ai_setup::FIELD_GROUPS,
        "groups": groups,
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trust {
    groups: BTreeMap<String, Vec<String>>,
}

/// `PUT /ai/trust/:task {groups}`: replaces its field trust.
async fn put_trust(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(body): Json<Trust>,
) -> Result<StatusCode, ApiError> {
    let t = task(&name)?;
    crate::ai_setup::set_trust(&*state.db.get().map_err(internal)?, t, &body.groups)
        .map_err(refused)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    struct Api {
        base: String,
        client: reqwest::Client,
    }

    impl Api {
        async fn send(
            &self,
            method: reqwest::Method,
            path: &str,
            body: Option<Value>,
        ) -> (u16, Value) {
            let mut req = self
                .client
                .request(method, format!("{}{path}", self.base))
                .header("Authorization", "Bearer test-key");
            if let Some(body) = body {
                req = req.json(&body);
            }
            let resp = req.send().await.unwrap();
            let status = resp.status().as_u16();
            (status, resp.json().await.unwrap_or(Value::Null))
        }
    }

    async fn api() -> Api {
        let pool = crate::db::init_memory().unwrap();
        let (port, _) =
            crate::server::start_test_server_with_config(Default::default(), pool).await;
        Api {
            base: format!("http://127.0.0.1:{port}"),
            client: reqwest::Client::new(),
        }
    }

    use reqwest::Method as M;

    #[tokio::test]
    async fn models_and_pipelines_are_changed_and_applied_at_once() {
        let api = api().await;
        let local = json!({"id": "local", "provider": "openai", "model": "gemma4:e2b",
                           "baseUrl": "http://127.0.0.1:9/v1/", "vision": true});
        assert_eq!(
            api.send(M::POST, "/ai/models", Some(local.clone())).await.0,
            201
        );
        assert_eq!(api.send(M::POST, "/ai/models", Some(local)).await.0, 409);
        let (status, body) = api
            .send(
                M::POST,
                "/ai/models",
                Some(json!({"id": "x", "provider": "acme", "model": "m"})),
            )
            .await;
        assert_eq!(status, 400, "{body}");
        let text = json!({"id": "text", "provider": "openai", "model": "qwen3.5:9b",
                          "baseUrl": "http://127.0.0.1:9/v1"});
        assert_eq!(api.send(M::POST, "/ai/models", Some(text)).await.0, 201);

        // A text model cannot read pictures, alone or as a step that gets one.
        let put = |routes: Value| {
            api.send(
                M::PUT,
                "/ai/pipelines/receiptOcr",
                Some(json!({"routes": routes})),
            )
        };
        assert_eq!(put(json!([{"modelId": "text"}])).await.0, 400);
        assert_eq!(
            put(json!([{"ocrModelId": "local", "modelId": "text"}]))
                .await
                .0,
            400
        );
        assert_eq!(
            put(json!([{"modelId": "local"}, {"ocrModelId": "local", "modelId": "text", "withPicture": false}]))
                .await
                .0,
            204
        );
        let (_, all) = api.send(M::GET, "/ai/pipelines", None).await;
        assert_eq!(all["pipelines"]["receiptOcr"][0]["modelId"], "local");
        assert_eq!(all["pipelines"]["receiptOcr"][1]["ocrModelId"], "local");

        // Applied without a restart: the running models know their pipelines.
        let (_, health) = api.send(M::GET, "/models/health", None).await;
        let local_health = health["models"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["modelId"] == "local")
            .cloned()
            .unwrap();
        assert_eq!(local_health["tasks"], json!(["receiptOcr"]));

        let (_, models) = api.send(M::GET, "/ai/models", None).await;
        let row = &models["models"][0];
        assert_eq!(
            (row["id"].clone(), row["baseUrl"].clone()),
            (json!("local"), json!("http://127.0.0.1:9/v1"))
        );
        assert_eq!(
            (row["keySet"].clone(), row["origin"].clone()),
            (json!(false), json!("user"))
        );

        // A model a pipeline needs keeps its vision and stays.
        assert_eq!(
            api.send(M::PATCH, "/ai/models/local", Some(json!({"vision": false})))
                .await
                .0,
            409
        );
        let (status, body) = api.send(M::DELETE, "/ai/models/local", None).await;
        assert_eq!(status, 409);
        assert!(
            body["message"].as_str().unwrap().contains("receipt_ocr"),
            "{body}"
        );
        assert_eq!(put(json!([])).await.0, 204);
        assert_eq!(
            api.send(M::PATCH, "/ai/models/local", Some(json!({"baseUrl": null})))
                .await
                .0,
            204
        );
        let (_, models) = api.send(M::GET, "/ai/models", None).await;
        assert_eq!(models["models"][0]["baseUrl"], Value::Null);
        assert_eq!(api.send(M::DELETE, "/ai/models/local", None).await.0, 204);
        assert_eq!(api.send(M::DELETE, "/ai/models/local", None).await.0, 404);
        assert_eq!(api.send(M::GET, "/ai/pipelines/nothing", None).await.0, 404);
    }

    #[tokio::test]
    async fn field_trust_is_kept_per_task_and_group() {
        let api = api().await;
        let m =
            json!({"id": "g", "provider": "gemini", "model": "gemini-3.6-flash", "vision": true});
        assert_eq!(api.send(M::POST, "/ai/models", Some(m)).await.0, 201);
        let put = |groups: Value| {
            api.send(
                M::PUT,
                "/ai/trust/receiptOcr",
                Some(json!({"groups": groups})),
            )
        };
        assert_eq!(put(json!({"weather": ["g"]})).await.0, 400);
        assert_eq!(put(json!({"date": ["nobody"]})).await.0, 400);
        assert_eq!(
            put(json!({"date": ["g", "g"], "lines": ["g"]})).await.0,
            204
        );
        let (_, trust) = api.send(M::GET, "/ai/trust/receipt_ocr", None).await;
        assert_eq!(trust["groups"], json!({"date": ["g"], "lines": ["g"]}));
        // Deleting the model takes its trust with it.
        assert_eq!(api.send(M::DELETE, "/ai/models/g", None).await.0, 204);
        let (_, trust) = api.send(M::GET, "/ai/trust/receiptOcr", None).await;
        assert_eq!(trust["groups"], json!({}));
    }
}
