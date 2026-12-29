//! `/workflows`: make, change, delete and run workflows, and read them and
//! their runs; `/workflow-steps`: the steps there are. The reads are
//! [`maia_read::workflows`]; the engine is `crate::workflows`.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use maia_read::workflows::{self as read, Page, Paging, Run};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::matching::{ApiError, bad, error, internal};
use crate::server::AppState;
use crate::workflows::{self, Workflow, check};

/// A workflow as it is sent: every field but `name` may be left out.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Body {
    name: String,
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default)]
    triggers: Value,
    #[serde(default)]
    conditions: Value,
    #[serde(default)]
    steps: Value,
    #[serde(default)]
    settings: Value,
}

fn yes() -> bool {
    true
}

/// A list left out is empty; settings left out are none.
fn or(v: Value, empty: Value) -> Value {
    if v.is_null() { empty } else { v }
}

/// The list [name] of a body; empty when left out.
fn part<T: serde::de::DeserializeOwned>(name: &str, v: Value) -> Result<Vec<T>, ApiError> {
    serde_json::from_value(or(v, json!([]))).map_err(|e| bad(format!("{name}: {e}")))
}

/// [body] as workflow [id], checked.
fn workflow(
    state: &AppState,
    conn: &rusqlite::Connection,
    id: &str,
    seeded: bool,
    body: Value,
) -> Result<Workflow, ApiError> {
    let body: Body = serde_json::from_value(body).map_err(bad)?;
    let mut w = Workflow {
        id: id.to_string(),
        name: body.name.trim().to_string(),
        enabled: body.enabled,
        triggers: part("triggers", body.triggers)?,
        conditions: part("conditions", body.conditions)?,
        steps: part("steps", body.steps)?,
        settings: or(body.settings, json!({})),
        seeded,
    };
    for call in &mut w.steps {
        if call.settings.is_null() {
            call.settings = json!({});
        }
    }
    check::workflow(state.workflows.registry(), conn, &w).map_err(bad)?;
    Ok(w)
}

fn not_found(id: &str) -> ApiError {
    error(StatusCode::NOT_FOUND, format!("there is no workflow {id}"))
}

fn read_one(conn: &rusqlite::Connection, id: &str) -> Result<read::Workflow, ApiError> {
    read::get(conn, id)
        .map_err(internal)?
        .ok_or_else(|| not_found(id))
}

/// `GET /workflows?page&perPage`: the workflows by name, each with its last run.
pub async fn list(
    State(state): State<AppState>,
    Query(paging): Query<Paging>,
) -> Result<Json<Page<read::Workflow>>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    Ok(Json(read::list(&conn, &paging).map_err(internal)?))
}

/// `GET /workflows/:id`.
pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<read::Workflow>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    Ok(Json(read_one(&conn, &id)?))
}

/// `POST /workflows` `{name, enabled?, triggers?, conditions?, steps,
/// settings?}`: `201` with the workflow. It starts from the events after now.
pub async fn create(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<read::Workflow>), ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let id = uuid::Uuid::now_v7().to_string();
    let w = workflow(&state, &conn, &id, false, body)?;
    workflows::save(&conn, &w, crate::db::server_time_ms()).map_err(internal)?;
    Ok((StatusCode::CREATED, Json(read_one(&conn, &id)?)))
}

/// `PUT /workflows/:id`, the same body: replaces it all. A run going keeps
/// what it started with.
pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<read::Workflow>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let seeded = read_one(&conn, &id)?.seeded;
    let w = workflow(&state, &conn, &id, seeded, body)?;
    workflows::save(&conn, &w, crate::db::server_time_ms()).map_err(internal)?;
    Ok(Json(read_one(&conn, &id)?))
}

/// `DELETE /workflows/:id`, with its runs: `204`. `409` for one the server
/// made (turn it off instead), one with a run going, or one another follows.
pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let w = read_one(&conn, &id)?;
    if w.seeded {
        return Err(error(
            StatusCode::CONFLICT,
            format!("“{}” is the server's own: turn it off instead", w.name),
        ));
    }
    if state.workflows.running(&id) {
        return Err(error(
            StatusCode::CONFLICT,
            format!("“{}” is running; delete it once the run ends", w.name),
        ));
    }
    let followers: Vec<String> = workflows::all(&conn)
        .map_err(internal)?
        .into_iter()
        .filter(|f| {
            f.triggers.iter().any(
                |t| matches!(t, workflows::Trigger::Workflow { workflow, .. } if *workflow == id),
            )
        })
        .map(|f| format!("“{}”", f.name))
        .collect();
    if !followers.is_empty() {
        return Err(error(
            StatusCode::CONFLICT,
            format!("{} runs after “{}”", followers.join(", "), w.name),
        ));
    }
    workflows::delete(&conn, &id).map_err(internal)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /workflows/:id/run`: Run now, whatever its triggers and conditions
/// say: `202`. `409` while a run of it is going or already asked for.
pub async fn run_now(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let w = read_one(&conn, &id)?;
    if !state.workflows.request(&id) {
        return Err(error(
            StatusCode::CONFLICT,
            format!("“{}” is running or about to", w.name),
        ));
    }
    Ok((StatusCode::ACCEPTED, Json(json!({ "requested": true }))))
}

/// `GET /workflows/:id/runs?page&perPage`: newest first.
pub async fn runs(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(paging): Query<Paging>,
) -> Result<Json<Page<Run>>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    read_one(&conn, &id)?;
    Ok(Json(read::runs(&conn, &id, &paging).map_err(internal)?))
}

/// A step there is.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepInfo {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub settings_schema: Value,
}

/// What steps and settings a workflow may have.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Steps {
    pub steps: Vec<StepInfo>,
    /// The schema of a workflow's own settings (`maxTries`).
    pub workflow_settings_schema: Value,
}

/// `GET /workflow-steps`: every step, by name, with its settings' schema.
pub async fn steps(State(state): State<AppState>) -> Result<Json<Steps>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    Ok(Json(Steps {
        steps: state
            .workflows
            .registry()
            .steps()
            .map(|s| StepInfo {
                name: s.name(),
                title: s.title(),
                description: s.description(),
                settings_schema: s.settings_schema_for(&conn),
            })
            .collect(),
        workflow_settings_schema: check::own_settings_schema(),
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::extract::{Path, Query, State};
    use serde_json::{Value, json};

    use super::*;
    use crate::workflows::{Ctx, Engine, Limits, Outcome, Registry, Step, StepFuture};
    use crate::{Config, db};

    /// Takes `{"limit": 1..=10}`; waits for a permit when `hold`.
    struct Count(Arc<tokio::sync::Semaphore>);

    impl Step for Count {
        fn name(&self) -> &'static str {
            "count"
        }
        fn title(&self) -> &'static str {
            "Count"
        }
        fn settings_schema(&self) -> Value {
            json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 10 },
                    "hold": { "type": "boolean" },
                },
                "additionalProperties": false,
            })
        }
        fn run(&self, _ctx: Ctx, settings: Value) -> StepFuture {
            let gate = self.0.clone();
            Box::pin(async move {
                if settings["hold"] == true {
                    gate.acquire().await?.forget();
                }
                Ok(Outcome::default())
            })
        }
    }

    fn state() -> (AppState, Arc<tokio::sync::Semaphore>) {
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        let mut state = AppState::new(Config::default(), db::init_memory().unwrap());
        // Without the seeded ones: these tests count what they make.
        state.db.get().unwrap().execute("DELETE FROM workflows", []).unwrap();
        state.workflows = Engine::new(
            Registry::with(vec![Arc::new(Count(gate.clone()))]),
            Limits::default(),
        );
        (state, gate)
    }

    async fn make(state: &AppState, body: Value) -> Result<read::Workflow, ApiError> {
        create(State(state.clone()), Json(body))
            .await
            .map(|(status, Json(w))| {
                assert_eq!(status, StatusCode::CREATED);
                w
            })
    }

    fn message(e: ApiError) -> (StatusCode, String) {
        (e.0, e.1.0.message)
    }

    #[tokio::test]
    async fn a_workflow_is_made_and_changed_with_checked_settings() {
        let (state, _) = state();
        let w = make(
            &state,
            json!({
                "name": " Count receipts ",
                "triggers": [{ "kind": "event", "kinds": ["receipt.read"] }],
                "steps": [{ "step": "count", "settings": { "limit": 3 } }],
            }),
        )
        .await
        .unwrap();
        assert_eq!(w.name, "Count receipts");
        assert!(w.enabled && !w.seeded);
        assert_eq!(w.conditions, json!([]));
        assert_eq!(w.settings, json!({}));
        let id = w.id.clone();

        let changed = update(
            State(state.clone()),
            Path(id.clone()),
            Json(json!({
                "name": "Count",
                "enabled": false,
                "triggers": [{ "kind": "every", "minutes": 30 }],
                "conditions": [{ "kind": "window", "start": "02:00", "end": "06:00" }],
                "steps": [{ "step": "count" }],
                "settings": { "maxTries": 5 },
            })),
        )
        .await
        .unwrap()
        .0;
        assert_eq!(changed.name, "Count");
        assert!(!changed.enabled);
        assert_eq!(
            changed.triggers,
            json!([{ "kind": "every", "minutes": 30 }])
        );
        assert_eq!(changed.steps, json!([{ "step": "count", "settings": {} }]));
        assert_eq!(changed.created_at, w.created_at);
        let got = get(State(state.clone()), Path(id.clone())).await.unwrap().0;
        assert_eq!(got, changed);
        let listed = list(State(state.clone()), Query(Paging::default()))
            .await
            .unwrap()
            .0;
        assert_eq!(listed.total, 1);

        let missing = update(
            State(state.clone()),
            Path("nope".into()),
            Json(json!({ "name": "x", "steps": [{ "step": "count" }] })),
        )
        .await
        .unwrap_err();
        assert_eq!(missing.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn what_cannot_work_is_refused_with_where() {
        let (state, _) = state();
        let step = json!([{ "step": "count" }]);
        let cases = [
            (
                json!({ "name": "x", "steps": [{ "step": "count", "settings": { "limit": 11 } }] }),
                "steps[0].settings.limit must be at most 10",
            ),
            (
                json!({ "name": "x", "steps": [{ "step": "count", "settings": { "other": 1 } }] }),
                "steps[0].settings.other is not a setting",
            ),
            (
                json!({ "name": "x", "steps": [{ "step": "read_minds" }] }),
                "steps[0]: there is no step read_minds",
            ),
            (json!({ "name": "x" }), "a workflow needs a step"),
            (
                json!({ "name": " ", "steps": step }),
                "a workflow needs a name",
            ),
            (
                json!({ "name": "x", "steps": step, "triggers": [{ "kind": "daily", "start": "25:00", "end": "06:00" }] }),
                "triggers[0].start must be a time, HH:MM",
            ),
            (
                json!({ "name": "x", "steps": step, "triggers": [{ "kind": "every", "minutes": 0 }] }),
                "triggers[0].minutes must be at least 1",
            ),
            (
                json!({ "name": "x", "steps": step, "triggers": [{ "kind": "event", "kinds": ["read"] }] }),
                "triggers[0]: “read” is not a kind of event (subject.verb)",
            ),
            (
                json!({ "name": "x", "steps": step, "triggers": [{ "kind": "workflow", "workflow": "ghost" }] }),
                "triggers[0]: there is no workflow ghost",
            ),
            (
                json!({ "name": "x", "steps": step, "settings": { "maxTries": 0 } }),
                "settings.maxTries must be at least 1",
            ),
        ];
        for (body, why) in cases {
            let e = make(&state, body.clone()).await.unwrap_err();
            assert_eq!(
                message(e),
                (StatusCode::BAD_REQUEST, why.to_string()),
                "{body}"
            );
        }
        let e = make(
            &state,
            json!({ "name": "x", "steps": step, "triggers": [{ "kind": "hourly" }] }),
        )
        .await
        .unwrap_err();
        assert_eq!(e.0, StatusCode::BAD_REQUEST);
        assert!(
            e.1.0
                .message
                .starts_with("triggers: unknown variant `hourly`")
        );
        let e = make(
            &state,
            json!({ "name": "x", "steps": step, "colour": "red" }),
        )
        .await
        .unwrap_err();
        assert_eq!(e.0, StatusCode::BAD_REQUEST);
        assert_eq!(
            read::list(&state.db.get().unwrap(), &Paging::default())
                .unwrap()
                .total,
            0
        );
    }

    #[tokio::test]
    async fn a_seeded_one_or_one_followed_cannot_be_deleted_the_rest_go_with_their_runs() {
        let (state, _) = state();
        let step = json!([{ "step": "count" }]);
        let a = make(&state, json!({ "name": "A", "steps": step, "triggers": [{ "kind": "event", "kinds": ["receipt.read"] }] }))
            .await
            .unwrap();
        let b = make(
            &state,
            json!({ "name": "B", "steps": step, "triggers": [{ "kind": "workflow", "workflow": a.id }] }),
        )
        .await
        .unwrap();
        let e = delete(State(state.clone()), Path(a.id.clone()))
            .await
            .unwrap_err();
        assert_eq!(
            message(e),
            (StatusCode::CONFLICT, "“B” runs after “A”".into())
        );

        state.workflows.request(&b.id);
        for run in crate::workflows::engine::tick(&state, chrono::Local::now()).unwrap() {
            run.await.unwrap();
        }
        assert_eq!(
            delete(State(state.clone()), Path(b.id.clone()))
                .await
                .unwrap(),
            StatusCode::NO_CONTENT
        );
        let conn = state.db.get().unwrap();
        let runs_left: i64 = conn
            .query_row("SELECT count(*) FROM workflow_runs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(runs_left, 0);
        assert!(
            crate::events::cursor(&conn, &crate::workflows::consumer(&b.id))
                .unwrap()
                .is_none()
        );
        conn.execute("UPDATE workflows SET seeded = 1 WHERE id = ?1", [&a.id])
            .unwrap();
        drop(conn);
        let e = delete(State(state.clone()), Path(a.id.clone()))
            .await
            .unwrap_err();
        assert_eq!(
            message(e),
            (
                StatusCode::CONFLICT,
                "“A” is the server's own: turn it off instead".into()
            )
        );
        // A seeded one stays seeded when changed, and can be turned off.
        let off = update(
            State(state.clone()),
            Path(a.id.clone()),
            Json(json!({ "name": "A", "enabled": false, "steps": step })),
        )
        .await
        .unwrap()
        .0;
        assert!(off.seeded && !off.enabled);
        assert_eq!(
            delete(State(state.clone()), Path("nope".into()))
                .await
                .unwrap_err()
                .0,
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn run_now_is_accepted_once_and_refused_while_running() {
        let (state, gate) = state();
        let w = make(
            &state,
            json!({ "name": "Hold", "steps": [{ "step": "count", "settings": { "hold": true } }] }),
        )
        .await
        .unwrap();
        let (status, Json(body)) = run_now(State(state.clone()), Path(w.id.clone()))
            .await
            .unwrap();
        assert_eq!(
            (status, body),
            (StatusCode::ACCEPTED, json!({ "requested": true }))
        );
        assert_eq!(
            run_now(State(state.clone()), Path(w.id.clone()))
                .await
                .unwrap_err()
                .0,
            StatusCode::CONFLICT,
            "already asked for"
        );
        let started = crate::workflows::engine::tick(&state, chrono::Local::now()).unwrap();
        assert_eq!(started.len(), 1);
        let e = run_now(State(state.clone()), Path(w.id.clone()))
            .await
            .unwrap_err();
        assert_eq!(
            message(e),
            (StatusCode::CONFLICT, "“Hold” is running or about to".into())
        );
        assert_eq!(
            delete(State(state.clone()), Path(w.id.clone()))
                .await
                .unwrap_err()
                .0,
            StatusCode::CONFLICT
        );
        gate.add_permits(1);
        for run in started {
            run.await.unwrap();
        }
        assert_eq!(
            run_now(State(state.clone()), Path(w.id.clone()))
                .await
                .unwrap()
                .0,
            StatusCode::ACCEPTED
        );
        assert_eq!(
            run_now(State(state.clone()), Path("nope".into()))
                .await
                .unwrap_err()
                .0,
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn the_runs_are_listed_newest_first_and_paged() {
        let (state, _) = state();
        let w = make(
            &state,
            json!({ "name": "W", "steps": [{ "step": "count" }] }),
        )
        .await
        .unwrap();
        for _ in 0..3 {
            state.workflows.request(&w.id);
            for run in crate::workflows::engine::tick(&state, chrono::Local::now()).unwrap() {
                run.await.unwrap();
            }
        }
        let paging = |page| Paging {
            page: Some(page),
            per_page: Some(2),
        };
        let first = runs(State(state.clone()), Path(w.id.clone()), Query(paging(1)))
            .await
            .unwrap()
            .0;
        assert_eq!((first.total, first.rows.len()), (3, 2));
        assert!(first.rows[0].started_at >= first.rows[1].started_at);
        assert!(
            first
                .rows
                .iter()
                .all(|r| r.state == "done" && r.trigger == "manual")
        );
        let second = runs(State(state.clone()), Path(w.id.clone()), Query(paging(2)))
            .await
            .unwrap()
            .0;
        assert_eq!(second.rows.len(), 1);
        let got = get(State(state.clone()), Path(w.id.clone()))
            .await
            .unwrap()
            .0;
        assert_eq!(got.last_run.unwrap().id, first.rows[0].id);
        assert_eq!(
            runs(
                State(state.clone()),
                Path("nope".into()),
                Query(Paging::default())
            )
            .await
            .unwrap_err()
            .0,
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn the_steps_and_their_settings_schemas() {
        let (state, _) = state();
        let Ok(Json(s)) = steps(State(state)).await else {
            panic!("the steps are listed")
        };
        assert_eq!(s.steps.len(), 1);
        assert_eq!(s.steps[0].name, "count");
        assert_eq!((s.steps[0].title, s.steps[0].description), ("Count", ""));
        assert_eq!(
            s.steps[0].settings_schema["properties"]["limit"]["maximum"],
            10
        );
        assert_eq!(
            s.workflow_settings_schema["properties"]["maxTries"]["maximum"],
            crate::workflows::engine::MAX_TRIES
        );
    }
}
