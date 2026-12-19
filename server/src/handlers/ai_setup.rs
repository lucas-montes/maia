//! The AI pages (Strategies, Scheduled reading, Models, Field trust, Model
//! errors): the models, each task's routes and field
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
    routing::{get, post, put},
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
        .route("/ai/reading", get(get_reading).put(put_reading))
        .route("/ai/local", get(get_local).put(put_local))
        .route("/ai/strategies", get(list_strategies).post(add_strategy))
        .route(
            "/ai/strategies/:id",
            axum::routing::put(update_strategy).delete(delete_strategy),
        )
        .route("/ai/automatic", axum::routing::put(put_automatic))
        .route("/ai/schedule", get(get_schedule).put(put_schedule))
        .route("/ai/schedule/run", post(run_schedule))
        .route("/ai/schedule/runs", get(list_runs))
        .route("/ai/services/:service", put(put_service))
        .route("/ai/errors", get(list_errors))
        .route(
            "/ai/errors/retention",
            get(get_retention).put(put_retention),
        )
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

/// `GET /ai/models`: every model, whether its key is set (never the key), its
/// figures over the error retention window (`model_errors::figures`) and
/// the pipelines it is in.
async fn list_models(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let setup = ai_setup::load(&conn).map_err(internal)?;
    let figures = crate::model_errors::figures(&conn, db::server_time_ms()).map_err(internal)?;
    let retention_days = crate::model_errors::retention_days(&conn).map_err(internal)?;
    drop(conn);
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
            v["strategies"] = json!(setup.strategies_of(&m.id));
            v["figures"] = json!(figures.get(&m.id).cloned().unwrap_or_default());
            if let Some((service, local)) = m.service() {
                v["service"] = json!(service);
                v["local"] = json!(local);
            }
            v
        })
        .collect();
    Ok(Json(json!({
        "models": models,
        "retentionDays": retention_days,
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
    // A cloud model's test is a call like any other: it counts against the
    // day's budget, and is not made once the budget is used up.
    let budget = state.ai().budget.clone();
    let model = ai::ModelSet::new(std::slice::from_ref(&spec)).with_budget(budget);
    let model = model.get(&id).expect("built from this spec").clone();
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
    // Only matching has a pipeline; documents are read by strategies.
    let pipelines: serde_json::Map<String, Value> = [Task::ReceiptMatching]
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

/// `GET /ai/reading`: `{escalate: auto|button|off, minMissing}`, whether and
/// when a receipt is read again with the `receiptOcrBetter` pipeline.
async fn get_reading(State(state): State<AppState>) -> Json<ai_setup::ReceiptReading> {
    Json(state.ai().setup.reading)
}

/// `PUT /ai/reading {escalate, minMissing}`: applied at once.
async fn put_reading(
    State(state): State<AppState>,
    Json(body): Json<ai_setup::ReceiptReading>,
) -> Result<StatusCode, ApiError> {
    crate::ai_setup::set_receipt_reading(&*state.db.get().map_err(internal)?, body)
        .map_err(refused)?;
    apply(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /ai/strategies`: every strategy with its steps and whether one of
/// them can run now (`available`), and which reads new documents of each
/// kind (`automatic`: `{receipt, statement}`, ids).
async fn list_strategies(State(state): State<AppState>) -> Json<Value> {
    let ai = state.ai();
    let strategies: Vec<Value> = ai
        .setup
        .strategies
        .iter()
        .map(|s| {
            let mut v = serde_json::to_value(s).unwrap_or_default();
            v["available"] = json!(ai.can_run(s));
            v
        })
        .collect();
    Json(json!({ "strategies": strategies, "automatic": ai.setup.automatic }))
}

/// `POST /ai/strategies {kind, name, logic, steps}`: `201 {id}`. The first
/// of a kind reads new documents of it.
async fn add_strategy(
    State(state): State<AppState>,
    Json(body): Json<crate::ai_setup::StrategyInput>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let id = crate::ai_setup::add_strategy(
        &*state.db.get().map_err(internal)?,
        body,
        db::server_time_ms(),
    )
    .map_err(refused)?;
    apply(&state);
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

/// `PUT /ai/strategies/:id {name, logic, steps}`: a read under way keeps the
/// steps it started with.
async fn update_strategy(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<crate::ai_setup::StrategyInput>,
) -> Result<StatusCode, ApiError> {
    crate::ai_setup::update_strategy(
        &*state.db.get().map_err(internal)?,
        &id,
        body,
        db::server_time_ms(),
    )
    .map_err(refused)?;
    apply(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /ai/strategies/:id`: `409` for the one that reads new documents.
async fn delete_strategy(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    crate::ai_setup::delete_strategy(&*state.db.get().map_err(internal)?, &id).map_err(refused)?;
    apply(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /ai/automatic {receipt, statement}`: the strategy that reads new
/// documents of each kind; `null` reads none until one is chosen.
async fn put_automatic(
    State(state): State<AppState>,
    Json(body): Json<ai_setup::Automatic>,
) -> Result<StatusCode, ApiError> {
    crate::ai_setup::set_automatic(&*state.db.get().map_err(internal)?, &body).map_err(refused)?;
    apply(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /ai/local`: `{unloadAfterSecs}`, how long a local model sits idle
/// before it is unloaded; 0 keeps it loaded.
async fn get_local(State(state): State<AppState>) -> Json<ai_setup::LocalModels> {
    Json(state.ai().setup.local)
}

/// `PUT /ai/local {unloadAfterSecs}`: 0 to 3600, applied at once.
async fn put_local(
    State(state): State<AppState>,
    Json(body): Json<ai_setup::LocalModels>,
) -> Result<StatusCode, ApiError> {
    crate::ai_setup::set_local_models(&*state.db.get().map_err(internal)?, body)
        .map_err(refused)?;
    apply(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// The day's cloud calls: `{day, total, services: [{service, used, limit,
/// set, models: [{id, used, limit}]}]}`, a service for each host a cloud
/// model is called at or was called at today. `limit` null is no limit; `set`
/// false: the default of 20.
fn budget_json(ai: &crate::ai_setup::Ai) -> Value {
    let counts = ai.budget.counts();
    let limits = ai.budget.limits();
    let mut services = ai.setup.cloud_services();
    for service in counts.services.keys().filter(|s| !s.is_empty()) {
        services.entry(service.clone()).or_default();
    }
    let used = |map: &std::collections::BTreeMap<String, u32>, key: &str| {
        map.get(key).copied().unwrap_or(0)
    };
    let services: Vec<Value> = services
        .into_iter()
        .map(|(service, models)| {
            json!({
                "service": service,
                "used": used(&counts.services, &service),
                "limit": limits.service(&service),
                "set": ai.setup.services.contains_key(&service),
                "models": models.iter().map(|id| json!({
                    "id": id,
                    "used": used(&counts.models, id),
                    "limit": limits.model(id),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({ "day": counts.day, "total": counts.total(), "services": services })
}

/// `GET /ai/schedule`: the scheduled reading as set (`schedule`), the day's
/// cloud calls and limits (`budget`, [budget_json]), the run going now
/// (`running`), and the last run (`lastRun`).
async fn get_schedule(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let ai = state.ai();
    let conn = state.db.get().map_err(internal)?;
    let (last, _) = crate::scheduled_reading::runs(&conn, 0, 1).map_err(internal)?;
    Ok(Json(json!({
        "schedule": ai.setup.schedule,
        "budget": budget_json(&ai),
        "running": state.scheduled.now(),
        "lastRun": last.into_iter().next(),
        "now": db::server_time_ms(),
    })))
}

/// `PUT /ai/schedule {receipt, statement, start, end, maxTries}`: a strategy
/// of its kind or null; `HH:MM` times; 1 to 20 tries. Applied at once.
async fn put_schedule(
    State(state): State<AppState>,
    Json(body): Json<ai_setup::Schedule>,
) -> Result<StatusCode, ApiError> {
    crate::ai_setup::set_schedule(&*state.db.get().map_err(internal)?, &body).map_err(refused)?;
    apply(&state);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ServiceLimit {
    calls_per_day: Option<u32>,
}

/// `PUT /ai/services/:service {callsPerDay}`: a cloud service's calls a day
/// (a host such as `openrouter.ai`), or null for no limit. Applied at once.
async fn put_service(
    State(state): State<AppState>,
    Path(service): Path<String>,
    Json(body): Json<ServiceLimit>,
) -> Result<StatusCode, ApiError> {
    crate::ai_setup::set_service_limit(
        &*state.db.get().map_err(internal)?,
        &service,
        body.calls_per_day,
    )
    .map_err(refused)?;
    apply(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /ai/schedule/run`: Run now, outside the window, under the same
/// rules and budget. `202 {id}`; `409` while a run is going; `503` when no
/// scheduled strategy is chosen.
async fn run_schedule(
    State(state): State<AppState>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let schedule = state.ai().setup.schedule.clone();
    if schedule.receipt.is_none() && schedule.statement.is_none() {
        return Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "no scheduled strategy: choose one for receipts or statements first",
        ));
    }
    let options = crate::scheduled_reading::Options {
        keep_going: Box::new(|| true),
        notify: !cfg!(test),
    };
    match crate::scheduled_reading::start(
        &state,
        crate::scheduled_reading::Trigger::Manual,
        options,
    ) {
        Some(id) => Ok((StatusCode::ACCEPTED, Json(json!({ "id": id })))),
        None => Err(error(
            StatusCode::CONFLICT,
            "a scheduled reading is already going",
        )),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RunsPage {
    /// From 1.
    page: Option<u32>,
    per_page: Option<u32>,
}

/// `GET /ai/schedule/runs?page&perPage`: the runs, newest first (`page` from
/// 1, `perPage` 1 to 100, 20 unless set), with `total`.
async fn list_runs(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<RunsPage>,
) -> Result<Json<Value>, ApiError> {
    let per_page = q.per_page.unwrap_or(20).clamp(1, 100);
    let page = q.page.unwrap_or(1).max(1) - 1;
    let (runs, total) =
        crate::scheduled_reading::runs(&*state.db.get().map_err(internal)?, page, per_page)
            .map_err(internal)?;
    Ok(Json(json!({ "runs": runs, "total": total })))
}

/// `GET /ai/errors?model&task&kind&field&page&perPage`: the error log, newest
/// first, with the counts of everything kept and the retention.
async fn list_errors(
    State(state): State<AppState>,
    axum::extract::Query(mut filter): axum::extract::Query<crate::model_errors::Filter>,
) -> Result<Json<crate::model_errors::Page>, ApiError> {
    if let Some(name) = filter.task.take() {
        filter.task = Some(task(&name)?.key().to_string());
    }
    let page = crate::model_errors::list(&*state.db.get().map_err(internal)?, &filter)
        .map_err(internal)?;
    Ok(Json(page))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Retention {
    days: i64,
}

/// `GET /ai/errors/retention`: `{days}`.
async fn get_retention(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let days = crate::model_errors::retention_days(&*state.db.get().map_err(internal)?)
        .map_err(internal)?;
    Ok(Json(json!({ "days": days })))
}

/// `PUT /ai/errors/retention {days}`: 1 to 365; what is older is deleted at
/// once, the failed reading attempts with it.
async fn put_retention(
    State(state): State<AppState>,
    Json(body): Json<Retention>,
) -> Result<Json<crate::model_errors::Pruned>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    if !crate::model_errors::set_retention_days(&conn, body.days).map_err(internal)? {
        return Err(error(
            StatusCode::BAD_REQUEST,
            format!(
                "keep errors 1 to {} days",
                crate::model_errors::MAX_RETENTION_DAYS
            ),
        ));
    }
    let pruned = crate::model_errors::prune(&conn, db::server_time_ms()).map_err(internal)?;
    Ok(Json(pruned))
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

        // Reading is done by strategies, not pipelines.
        assert_eq!(
            api.send(
                M::PUT,
                "/ai/pipelines/receiptOcr",
                Some(json!({"routes": [{"modelId": "local"}]}))
            )
            .await
            .0,
            400
        );
        // A text model cannot read pictures, alone or as a step that gets one.
        let add = |steps: Value| {
            api.send(
                M::POST,
                "/ai/strategies",
                Some(json!({"kind": "receipt", "name": "Local", "logic": "first", "steps": steps})),
            )
        };
        assert_eq!(add(json!([{"modelId": "text"}])).await.0, 400);
        assert_eq!(
            add(json!([{"ocrModelId": "local", "modelId": "text"}]))
                .await
                .0,
            400
        );
        let (status, made) = add(json!([{"modelId": "local"}, {"ocrModelId": "local", "modelId": "text", "withPicture": false}])).await;
        assert_eq!(status, 201, "{made}");
        let id = made["id"].as_str().unwrap().to_string();
        assert_eq!(
            add(json!([{"modelId": "local"}])).await.0,
            409,
            "names are unique"
        );
        let (_, all) = api.send(M::GET, "/ai/strategies", None).await;
        let strategy = &all["strategies"][0];
        assert_eq!(strategy["steps"][0]["modelId"], "local");
        assert_eq!(strategy["steps"][1]["ocrModelId"], "local");
        assert_eq!(
            all["automatic"],
            json!({"receipt": id, "statement": null}),
            "the first of a kind reads new receipts"
        );
        let path = format!("/ai/strategies/{id}");
        let put = |steps: Value| {
            api.send(
                M::PUT,
                &path,
                Some(json!({"name": "Local", "logic": "untilComplete", "steps": steps})),
            )
        };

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
            body["message"].as_str().unwrap().contains("strategy Local"),
            "{body}"
        );
        assert_eq!(put(json!([])).await.0, 400, "a strategy needs a step");
        assert_eq!(put(json!([{"modelId": "local"}])).await.0, 204);
        let strategy = format!("/ai/strategies/{id}");
        assert_eq!(
            api.send(M::DELETE, &strategy, None).await.0,
            409,
            "it reads new receipts"
        );
        assert_eq!(
            api.send(
                M::PUT,
                "/ai/automatic",
                Some(json!({"receipt": null, "statement": null}))
            )
            .await
            .0,
            204
        );
        assert_eq!(api.send(M::DELETE, &strategy, None).await.0, 204);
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

    /// How much a reading may miss is set here, not in Nix: the default, a
    /// change applied at once, a count out of range refused.
    #[tokio::test]
    async fn how_much_a_reading_may_miss_is_set_from_settings() {
        let api = api().await;
        let (_, reading) = api.send(M::GET, "/ai/reading", None).await;
        assert_eq!(reading, json!({"minMissing": 3}));
        let set = json!({"minMissing": 5});
        assert_eq!(
            api.send(M::PUT, "/ai/reading", Some(set.clone())).await.0,
            204
        );
        assert_eq!(api.send(M::GET, "/ai/reading", None).await.1, set);
        for bad in [
            json!({"minMissing": 0}),
            json!({"escalate": "auto", "minMissing": 3}),
        ] {
            assert!(api.send(M::PUT, "/ai/reading", Some(bad)).await.0 >= 400);
        }
        assert_eq!(api.send(M::GET, "/ai/reading", None).await.1, set);
    }

    /// The scheduled reading is set from AI › Scheduled reading: a strategy of
    /// its kind, `HH:MM` times, 1 to 20 tries; Run now needs a strategy; a
    /// scheduled strategy cannot be deleted. The budget lists each cloud
    /// service with its limit, set from here, and its models.
    #[tokio::test]
    async fn the_scheduled_reading_is_set_and_run_from_the_desktop() {
        let api = api().await;
        let (status, got) = api.send(M::GET, "/ai/schedule", None).await;
        assert_eq!(status, 200);
        assert_eq!(
            got["schedule"],
            json!({"receipt": null, "statement": null, "start": "02:00", "end": "06:00",
                   "maxTries": 3})
        );
        assert_eq!(got["budget"]["total"], 0);
        assert_eq!(got["budget"]["services"], json!([]), "no cloud model yet");
        assert_eq!(got["running"], Value::Null);
        assert_eq!(
            api.send(M::POST, "/ai/schedule/run", None).await.0,
            503,
            "nothing is chosen to read"
        );

        let local = json!({"id": "local", "provider": "openai", "model": "m",
                           "baseUrl": "http://127.0.0.1:9/v1", "vision": true});
        assert_eq!(api.send(M::POST, "/ai/models", Some(local)).await.0, 201);
        let strategy = |kind: &str, name: &str| {
            api.send(
                M::POST,
                "/ai/strategies",
                Some(json!({"kind": kind, "name": name, "logic": "first", "steps": [{"modelId": "local"}]})),
            )
        };
        let usual = strategy("receipt", "Usual").await.1["id"].clone();
        let night = strategy("receipt", "Night").await.1["id"].clone();
        let pdf = strategy("statement", "Pdf").await.1["id"].clone();

        let set = json!({"receipt": night, "statement": null, "start": "23:30", "end": "01:00",
                         "maxTries": 5});
        assert_eq!(
            api.send(M::PUT, "/ai/schedule", Some(set.clone())).await.0,
            204
        );
        let (_, got) = api.send(M::GET, "/ai/schedule", None).await;
        assert_eq!(got["schedule"], set);

        let cloud = json!({"id": "free", "provider": "openrouter", "model": "x:free",
                           "vision": true, "callsPerDay": 5});
        assert_eq!(api.send(M::POST, "/ai/models", Some(cloud)).await.0, 201);
        let (_, models) = api.send(M::GET, "/ai/models", None).await;
        let free = models["models"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == "free")
            .unwrap()
            .clone();
        assert_eq!(
            (
                free["service"].as_str(),
                free["local"].as_bool(),
                free["callsPerDay"].as_u64()
            ),
            (Some("openrouter.ai"), Some(false), Some(5))
        );
        let services = |got: &Value| got["budget"]["services"].clone();
        let (_, got) = api.send(M::GET, "/ai/schedule", None).await;
        assert_eq!(
            services(&got),
            json!([{"service": "openrouter.ai", "used": 0, "limit": 20, "set": false,
                    "models": [{"id": "free", "used": 0, "limit": 5}]}])
        );
        let limit = |n: Value| {
            api.send(
                M::PUT,
                "/ai/services/openrouter.ai",
                Some(json!({"callsPerDay": n})),
            )
        };
        assert_eq!(limit(json!(50)).await.0, 204);
        let (_, got) = api.send(M::GET, "/ai/schedule", None).await;
        assert_eq!(
            (
                services(&got)[0]["limit"].clone(),
                services(&got)[0]["set"].clone()
            ),
            (json!(50), json!(true))
        );
        assert_eq!(limit(Value::Null).await.0, 204);
        let (_, got) = api.send(M::GET, "/ai/schedule", None).await;
        assert_eq!(services(&got)[0]["limit"], Value::Null, "no limit");
        let patch = json!({"callsPerDay": null});
        assert_eq!(
            api.send(M::PATCH, "/ai/models/free", Some(patch)).await.0,
            204
        );
        let (_, got) = api.send(M::GET, "/ai/schedule", None).await;
        assert_eq!(services(&got)[0]["models"][0]["limit"], Value::Null);
        for bad in [
            json!({"receipt": pdf, "statement": null, "start": "02:00", "end": "06:00", "maxTries": 3}),
            json!({"receipt": null, "statement": null, "start": "2am", "end": "06:00", "maxTries": 3}),
            json!({"receipt": null, "statement": null, "start": "02:00", "end": "06:00", "maxTries": 0}),
            json!({"receipt": null, "statement": null, "start": "02:00", "end": "06:00", "maxTries": 3, "cloudCallsPerDay": 20}),
        ] {
            assert!(api.send(M::PUT, "/ai/schedule", Some(bad)).await.0 >= 400);
        }
        assert_eq!(
            api.send(M::GET, "/ai/schedule", None).await.1["schedule"],
            set
        );

        let gone = format!("/ai/strategies/{}", night.as_str().unwrap());
        assert_eq!(api.send(M::DELETE, &gone, None).await.0, 409);
        assert_ne!(usual, night);

        let (status, started) = api.send(M::POST, "/ai/schedule/run", None).await;
        assert_eq!(status, 202, "{started}");
        let mut runs = Value::Null;
        for _ in 0..100 {
            runs = api
                .send(M::GET, "/ai/schedule/runs?page=1&perPage=5", None)
                .await
                .1;
            if runs["runs"][0]["endedAt"].is_number() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(runs["total"], 1);
        assert_eq!(runs["runs"][0]["id"], started["id"]);
        assert_eq!(runs["runs"][0]["trigger"], "manual");
        assert_eq!(runs["runs"][0]["summary"]["receipts"]["chosen"], 0);
    }

    /// How long an idle local model stays loaded: 5 s by default, 0 keeps it,
    /// over an hour refused.
    #[tokio::test]
    async fn the_unload_pause_is_set_from_settings() {
        let api = api().await;
        let (_, local) = api.send(M::GET, "/ai/local", None).await;
        assert_eq!(local, json!({"unloadAfterSecs": 5}));
        for secs in [0, 120] {
            let set = json!({ "unloadAfterSecs": secs });
            assert_eq!(
                api.send(M::PUT, "/ai/local", Some(set.clone())).await.0,
                204
            );
            assert_eq!(api.send(M::GET, "/ai/local", None).await.1, set);
        }
        assert!(
            api.send(M::PUT, "/ai/local", Some(json!({"unloadAfterSecs": 3601})))
                .await
                .0
                >= 400
        );
        assert_eq!(
            api.send(M::GET, "/ai/local", None).await.1,
            json!({"unloadAfterSecs": 120})
        );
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

    /// A two-step route: the OCR model is asked for plain text (no schema),
    /// the second model fills the schema from that text and sees the picture;
    /// both are kept as one run, `ocr` then `extract`.
    #[tokio::test]
    async fn a_two_step_route_transcribes_then_fills_the_schema() {
        use std::sync::{Arc, Mutex};
        type Seen = Arc<Mutex<Vec<Value>>>;
        async fn model(
            axum::extract::State(seen): axum::extract::State<Seen>,
            axum::Json(body): axum::Json<Value>,
        ) -> axum::Json<Value> {
            let plain = body.get("response_format").is_none();
            seen.lock().unwrap().push(body);
            let content = if plain {
                "LIDL\n18.09.26 20:37\nPAIN 3,50 A\nTOTAL 3,50".to_string()
            } else {
                json!({"merchant": "Lidl", "date": "18.09.26 20:37", "total": 3.5,
                       "currency": "EUR", "items": [{"name": "PAIN", "price": 3.5}]})
                .to_string()
            };
            axum::Json(json!({"choices": [{"message": {"role": "assistant", "content": content}}]}))
        }
        let seen: Seen = Default::default();
        let app = axum::Router::new()
            .fallback(axum::routing::post(model))
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let stub_url = format!(
            "http://127.0.0.1:{}/v1",
            listener.local_addr().unwrap().port()
        );
        let stub = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let dir = std::env::temp_dir().join(format!("maia-test-two-step-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string())
            .with_bind_addr("127.0.0.1:0");
        let pool = crate::db::init_db(&config.db_path).unwrap();
        let (port, server) = crate::server::start_test_server_with_config(config, pool).await;
        let api = Api {
            base: format!("http://127.0.0.1:{port}"),
            client: reqwest::Client::new(),
        };
        for id in ["ocr", "extract"] {
            let (status, body) = api
                .send(
                    M::POST,
                    "/ai/models",
                    Some(
                        json!({"id": id, "provider": "openai", "model": format!("{id}-model"),
                                "baseUrl": stub_url, "vision": true}),
                    ),
                )
                .await;
            assert_eq!(status, 201, "{id}: {body}");
        }
        let (status, body) = api
            .send(
                M::POST,
                "/ai/strategies",
                Some(
                    json!({"kind": "receipt", "name": "Two steps", "logic": "first",
                            "steps": [{"modelId": "extract", "ocrModelId": "ocr"}]}),
                ),
            )
            .await;
        assert_eq!(status, 201, "{body}");

        let part = reqwest::multipart::Part::bytes(b"\xff\xd8\xff".to_vec())
            .file_name("r1.jpg")
            .mime_str("image/jpeg")
            .unwrap();
        let form = reqwest::multipart::Form::new()
            .text("receiptId", "r1")
            .part("picture", part);
        let resp = api
            .client
            .post(format!("{}/receipt-pictures/upload", api.base))
            .header("Authorization", "Bearer test-key")
            .multipart(form)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 202);

        let mut readings = Value::Null;
        for _ in 0..100 {
            let (_, page) = api
                .send(M::GET, "/receipt-pictures/r1/readings", None)
                .await;
            if page["readings"].as_array().is_some_and(|r| r.len() == 2) {
                readings = page["readings"].clone();
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let (first, second) = (&readings[0], &readings[1]);
        assert_eq!(first["step"], "ocr", "{readings}");
        assert_eq!(first["modelId"], "ocr");
        assert_eq!(first["outcome"], "ok");
        assert!(first["rawText"].as_str().unwrap().contains("PAIN 3,50"));
        assert_eq!(second["step"], "extract");
        assert_eq!(second["modelId"], "extract");
        assert_eq!(
            second["parsed"]["date"], "2026-09-18T20:37:00",
            "cleaned like any reading"
        );
        assert_eq!(first["runId"], second["runId"]);
        assert_eq!(
            (first["position"].as_i64(), second["position"].as_i64()),
            (Some(0), Some(1))
        );

        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 2);
        let (ocr, extract) = (&seen[0], &seen[1]);
        assert!(
            ocr.get("response_format").is_none(),
            "the OCR model gets no schema"
        );
        assert!(extract["response_format"]["json_schema"].is_object());
        let content = &extract["messages"][0]["content"];
        assert!(
            content[0]["text"].as_str().unwrap().contains("PAIN 3,50 A"),
            "{content}"
        );
        assert!(
            content[1]["image_url"].is_object(),
            "the second step sees the picture"
        );

        server.abort();
        stub.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// With field trust set, a better model's reading is merged with the first
    /// one: the date from `b`, the lines from `a`. The merge is a reading of its
    /// own, current, saying where each group came from.
    #[tokio::test]
    async fn readings_are_merged_by_field_trust() {
        async fn model(axum::Json(body): axum::Json<Value>) -> axum::Json<Value> {
            let reading = if body["model"] == "a-model" {
                json!({"merchant": "Lidl", "date": "1809-09-20", "total": 4.5, "currency": "EUR",
                       "items": [{"name": "PAIN", "price": 3.5}, {"name": "LAIT", "price": 1.0}]})
            } else {
                json!({"merchant": "Lidl", "date": "18.09.26 20:37", "total": 4.5, "currency": "EUR",
                       "items": [{"name": "ALL", "price": 9.0}]})
            };
            axum::Json(
                json!({"choices": [{"message": {"role": "assistant", "content": reading.to_string()}}]}),
            )
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let stub_url = format!(
            "http://127.0.0.1:{}/v1",
            listener.local_addr().unwrap().port()
        );
        let stub = tokio::spawn(async move {
            let app = axum::Router::new().fallback(axum::routing::post(model));
            let _ = axum::serve(listener, app).await;
        });

        let dir = std::env::temp_dir().join(format!("maia-test-merge-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = crate::config::Config::new(dir.join("maia.db"), "test-key".to_string())
            .with_bind_addr("127.0.0.1:0");
        let pool = crate::db::init_db(&config.db_path).unwrap();
        let (port, server) =
            crate::server::start_test_server_with_config(config, pool.clone()).await;
        let api = Api {
            base: format!("http://127.0.0.1:{port}"),
            client: reqwest::Client::new(),
        };
        for id in ["a", "b"] {
            let (status, body) = api
                .send(
                    M::POST,
                    "/ai/models",
                    Some(
                        json!({"id": id, "provider": "openai", "model": format!("{id}-model"),
                                "baseUrl": stub_url, "vision": true}),
                    ),
                )
                .await;
            assert_eq!(status, 201, "{id}: {body}");
        }
        let (status, answer) = api
            .send(
                M::POST,
                "/ai/strategies",
                Some(
                    json!({"kind": "receipt", "name": "Then b", "logic": "untilComplete",
                            "steps": [{"modelId": "a"}, {"modelId": "b"}]}),
                ),
            )
            .await;
        assert_eq!(status, 201, "{answer}");
        let (status, answer) = api
            .send(
                M::PUT,
                "/ai/trust/receiptOcr",
                Some(json!({"groups": {"date": ["b"], "lines": ["a"]}})),
            )
            .await;
        assert_eq!(status, 204, "{answer}");

        let part = reqwest::multipart::Part::bytes(b"\xff\xd8\xff".to_vec())
            .file_name("r1.jpg")
            .mime_str("image/jpeg")
            .unwrap();
        let form = reqwest::multipart::Form::new()
            .text("receiptId", "r1")
            .part("picture", part);
        let resp = api
            .client
            .post(format!("{}/receipt-pictures/upload", api.base))
            .header("Authorization", "Bearer test-key")
            .multipart(form)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 202);

        let mut readings = Value::Null;
        for _ in 0..100 {
            let (_, page) = api
                .send(M::GET, "/receipt-pictures/r1/readings", None)
                .await;
            if page["readings"].as_array().is_some_and(|r| r.len() == 3) {
                readings = page["readings"].clone();
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let merged = readings
            .as_array()
            .unwrap_or_else(|| panic!("never saw 3 readings"))
            .iter()
            .find(|r| r["modelId"] == "merged")
            .unwrap_or_else(|| panic!("no merged reading: {readings}"))
            .clone();
        assert_eq!(merged["cause"], "merge");
        assert_eq!(merged["parsed"]["date"], "2026-09-18T20:37:00");
        assert_eq!(merged["parsed"]["items"].as_array().unwrap().len(), 2);
        let sources: Value = serde_json::from_str(merged["rawText"].as_str().unwrap()).unwrap();
        let from = |group: &str| sources["groups"][group]["modelId"].clone();
        assert_eq!(
            (from("date"), from("lines")),
            (json!("b"), json!("a")),
            "{sources}"
        );

        let (current, parsed_model): (String, String) = pool
            .get()
            .unwrap()
            .query_row(
                "SELECT parsed_json, parsed_model FROM receipts WHERE id = 'r1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let current: Value = serde_json::from_str(&current).unwrap();
        assert_eq!(current, merged["parsed"], "the merge is current");
        assert_eq!(parsed_model, "merged (by field trust)");

        let (_, errors) = api
            .send(M::GET, "/ai/errors?model=a&kind=check&field=date", None)
            .await;
        assert_eq!(errors["total"], 1, "{errors}");
        assert_eq!(errors["rows"][0]["task"], "receipt_ocr");
        assert_eq!(errors["rows"][0]["source"], "receipt:r1");
        let (_, by_task) = api
            .send(
                M::GET,
                "/ai/errors?task=receiptOcr&model=b&kind=check",
                None,
            )
            .await;
        assert_eq!(
            by_task["rows"][0]["modelId"], "b",
            "b's lines fail: {by_task}"
        );
        let (status, _) = api
            .send(M::PUT, "/ai/errors/retention", Some(json!({"days": 0})))
            .await;
        assert_eq!(status, 400);
        let (status, pruned) = api
            .send(M::PUT, "/ai/errors/retention", Some(json!({"days": 7})))
            .await;
        assert_eq!((status, &pruned["errors"]), (200, &json!(0)), "{pruned}");
        assert_eq!(
            api.send(M::GET, "/ai/errors/retention", None).await.1["days"],
            7
        );

        server.abort();
        stub.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
