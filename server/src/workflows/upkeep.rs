//! The server's own upkeep as steps and seeded workflows: FX rates, pruning
//! what is kept for a while, and the due-task notifications. Each step wraps
//! a module that keeps its logic (`fx`, `model_errors`, `events`, the
//! engine's runs, `notifier`).
//!
//! The workflows are seeded at start ([seed]), not by a migration: FX rates
//! take their interval and whether they are on from the config, which a
//! migration cannot see. Once made, the workflow is what counts; the config
//! keys only seed it.

use std::sync::Arc;

use rusqlite::Connection;
use serde_json::{Value, json};

use super::{Ctx, Outcome, Step, StepCall, StepFuture, Trigger, Workflow};
use crate::config::Config;

/// The seeded workflow that keeps the FX rates up to date.
pub const FX_RATES: &str = "fx-rates";
/// The seeded workflow that prunes what is kept for a while, once a day.
pub const HOUSEKEEPING: &str = "housekeeping";
/// The seeded workflow that says when a task falls due, every minute.
pub const DUE_TASKS: &str = "due-tasks";

pub fn steps() -> Vec<Arc<dyn Step>> {
    vec![
        Arc::new(FetchFxRates),
        Arc::new(PruneModelErrors),
        Arc::new(PruneEvents),
        Arc::new(PruneRuns),
        Arc::new(NotifyDueTasks),
    ]
}

/// The three workflows, made when missing; one already there is left as it
/// is. FX rates every `fx.interval_hours`, on when `fx.enabled`;
/// Housekeeping every day; Due tasks every minute. Each runs first when the
/// server starts, as the loops they replace did.
pub fn seed(conn: &Connection, config: &Config, now: i64) -> anyhow::Result<()> {
    let every = |minutes: u64| {
        vec![Trigger::Every {
            minutes: u32::try_from(minutes).unwrap_or(u32::MAX),
        }]
    };
    let call = |step: &str| StepCall {
        step: step.into(),
        settings: json!({}),
    };
    let seeded = [
        Workflow {
            id: FX_RATES.into(),
            name: "FX rates".into(),
            enabled: config.fx.enabled,
            triggers: every(config.fx.interval_hours.max(1) * 60),
            conditions: Vec::new(),
            steps: vec![call("fetch_fx_rates")],
            settings: json!({}),
            seeded: true,
        },
        Workflow {
            id: HOUSEKEEPING.into(),
            name: "Housekeeping".into(),
            enabled: true,
            triggers: every(24 * 60),
            conditions: Vec::new(),
            steps: vec![
                call("prune_model_errors"),
                call("prune_events"),
                call("prune_runs"),
            ],
            settings: json!({}),
            seeded: true,
        },
        Workflow {
            id: DUE_TASKS.into(),
            name: "Due tasks".into(),
            enabled: true,
            triggers: every(1),
            conditions: Vec::new(),
            steps: vec![call("notify_due_tasks")],
            settings: json!({}),
            seeded: true,
        },
    ];
    for w in seeded {
        if super::get(conn, &w.id)?.is_none() {
            super::save(conn, &w, now)?;
        }
    }
    Ok(())
}

/// A step with no settings.
pub(super) fn no_settings() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

pub(super) fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `fetch_fx_rates`: the rates the dated rows in a foreign currency still
/// lack (`fx::run_once`).
struct FetchFxRates;

impl Step for FetchFxRates {
    fn name(&self) -> &'static str {
        "fetch_fx_rates"
    }

    fn title(&self) -> &'static str {
        "Fetch FX rates"
    }

    fn description(&self) -> &'static str {
        "The ECB rates missing for every currency a transaction, statement line or price uses"
    }

    fn settings_schema(&self) -> Value {
        no_settings()
    }

    fn run(&self, ctx: Ctx, _settings: Value) -> StepFuture {
        Box::pin(async move {
            let written = crate::fx::run_once(&ctx.state).await?;
            Ok(Outcome {
                changed: written > 0,
                summary: json!({
                    "written": written,
                    "words": if written == 0 {
                        "No new rates".to_string()
                    } else {
                        format!("{} written", plural(written, "rate", "rates"))
                    },
                }),
            })
        })
    }
}

/// Runs [f] on a connection off the async threads.
pub(super) async fn with_conn<T: Send + 'static>(
    ctx: &Ctx,
    f: impl FnOnce(&Connection) -> anyhow::Result<T> + Send + 'static,
) -> anyhow::Result<T> {
    let db = ctx.state.db.clone();
    tokio::task::spawn_blocking(move || {
        let conn = db.get()?;
        f(&conn)
    })
    .await?
}

/// `prune_model_errors`: model errors and failed attempts past their
/// retention (`model_errors::prune`).
struct PruneModelErrors;

impl Step for PruneModelErrors {
    fn name(&self) -> &'static str {
        "prune_model_errors"
    }

    fn title(&self) -> &'static str {
        "Prune model errors"
    }

    fn description(&self) -> &'static str {
        "Model errors and failed readings older than their retention (AI › Models)"
    }

    fn settings_schema(&self) -> Value {
        no_settings()
    }

    fn run(&self, ctx: Ctx, _settings: Value) -> StepFuture {
        Box::pin(async move {
            let p = with_conn(&ctx, |conn| {
                Ok(crate::model_errors::prune(
                    conn,
                    crate::db::server_time_ms(),
                )?)
            })
            .await?;
            let attempts = p.receipt_attempts + p.statement_attempts;
            let mut summary = serde_json::to_value(&p)?;
            summary["words"] = json!(format!(
                "{} and {} deleted",
                plural(p.errors, "error", "errors"),
                plural(attempts, "failed reading", "failed readings")
            ));
            Ok(Outcome {
                changed: p.errors + attempts > 0,
                summary,
            })
        })
    }
}

/// `prune_events`: signals past their retention that every cursor has
/// passed (`events::prune`).
struct PruneEvents;

impl Step for PruneEvents {
    fn name(&self) -> &'static str {
        "prune_events"
    }

    fn title(&self) -> &'static str {
        "Prune what happened"
    }

    fn description(&self) -> &'static str {
        "Signals older than their retention that every workflow has seen; changes are kept"
    }

    fn settings_schema(&self) -> Value {
        no_settings()
    }

    fn run(&self, ctx: Ctx, _settings: Value) -> StepFuture {
        Box::pin(async move {
            let deleted = with_conn(&ctx, |conn| {
                Ok(crate::events::prune(conn, crate::db::server_time_ms())?)
            })
            .await?;
            Ok(Outcome {
                changed: deleted > 0,
                summary: json!({
                    "deleted": deleted,
                    "words": format!("{} deleted", plural(deleted, "signal", "signals")),
                }),
            })
        })
    }
}

/// `prune_runs`: runs past the signal retention that did nothing
/// (`engine::prune_runs`).
struct PruneRuns;

impl Step for PruneRuns {
    fn name(&self) -> &'static str {
        "prune_runs"
    }

    fn title(&self) -> &'static str {
        "Prune runs that did nothing"
    }

    fn description(&self) -> &'static str {
        "Runs older than the signals' retention that changed nothing and handled no events; each workflow's latest is kept"
    }

    fn settings_schema(&self) -> Value {
        no_settings()
    }

    fn run(&self, ctx: Ctx, _settings: Value) -> StepFuture {
        Box::pin(async move {
            let deleted = with_conn(&ctx, |conn| {
                Ok(super::engine::prune_runs(
                    conn,
                    crate::db::server_time_ms(),
                )?)
            })
            .await?;
            Ok(Outcome {
                changed: deleted > 0,
                summary: json!({
                    "deleted": deleted,
                    "words": format!("{} deleted", plural(deleted, "run", "runs")),
                }),
            })
        })
    }
}

/// `notify_due_tasks`: one desktop notification per task whose due time
/// has passed since the last, each marked so it fires once
/// (`notifier::select_and_mark_due_tasks`).
struct NotifyDueTasks;

impl Step for NotifyDueTasks {
    fn name(&self) -> &'static str {
        "notify_due_tasks"
    }

    fn title(&self) -> &'static str {
        "Notify due tasks"
    }

    fn description(&self) -> &'static str {
        "A desktop notification for each task whose due time has passed, once"
    }

    fn settings_schema(&self) -> Value {
        no_settings()
    }

    fn run(&self, ctx: Ctx, _settings: Value) -> StepFuture {
        Box::pin(async move {
            let due = with_conn(&ctx, |conn| {
                let due =
                    crate::notifier::select_and_mark_due_tasks(conn, crate::db::server_time_ms())?;
                if !cfg!(test) {
                    for task in &due {
                        crate::notifier::notify("Task due", &task.title);
                    }
                }
                Ok(due)
            })
            .await?;
            let titles: Vec<&str> = due.iter().map(|t| t.title.as_str()).collect();
            Ok(Outcome {
                changed: !due.is_empty(),
                summary: json!({
                    "tasks": titles,
                    "words": if due.is_empty() {
                        "No task fell due".to_string()
                    } else {
                        format!("{} due: {}", plural(due.len(), "task", "tasks"), titles.join(", "))
                    },
                }),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::events::{self, Event};
    use crate::server::AppState;
    use chrono::{Duration, Local};
    use rusqlite::params;

    const DAY_MS: i64 = 24 * 3600 * 1000;

    fn state_with(config: Config) -> AppState {
        let state = AppState::new(config, db::init_memory().unwrap());
        seed(
            &state.db.get().unwrap(),
            &state.config,
            db::server_time_ms(),
        )
        .unwrap();
        state
    }

    /// One pass at [now], waiting for the runs it started; how many started.
    async fn pass(state: &AppState, now: chrono::DateTime<Local>) -> usize {
        let started = super::super::engine::tick(state, now).unwrap();
        let n = started.len();
        for run in started {
            run.await.unwrap();
        }
        n
    }

    /// The summary of [id]'s latest run's first step, or its error.
    fn last(state: &AppState, id: &str) -> Value {
        let (summary, error): (Option<String>, Option<String>) = state
            .db
            .get()
            .unwrap()
            .query_row(
                "SELECT summary_json, error FROM workflow_runs WHERE workflow_id = ?1
                  ORDER BY rowid DESC LIMIT 1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let summary: Value =
            serde_json::from_str(&summary.unwrap_or_else(|| panic!("run failed: {error:?}")))
                .unwrap();
        summary["steps"][0]["summary"].clone()
    }

    fn runs(state: &AppState, id: &str) -> i64 {
        state
            .db
            .get()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM workflow_runs WHERE workflow_id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn only(state: &AppState, keep: &str) {
        state
            .db
            .get()
            .unwrap()
            .execute("UPDATE workflows SET enabled = (id = ?1)", [keep])
            .unwrap();
    }

    #[test]
    fn the_seeded_workflows_keep_todays_intervals_and_are_valid() {
        let mut config = Config::default();
        config.fx.enabled = true;
        config.fx.interval_hours = 6;
        let state = state_with(config);
        let conn = state.db.get().unwrap();
        let registry = super::super::Registry::builtin();
        for (id, minutes, on) in [
            (FX_RATES, 360, true),
            (HOUSEKEEPING, 1440, true),
            (DUE_TASKS, 1, true),
        ] {
            let w = super::super::get(&conn, id).unwrap().unwrap();
            assert!(w.seeded);
            assert_eq!(w.enabled, on, "{id}");
            assert_eq!(w.triggers, [Trigger::Every { minutes }], "{id}");
            super::super::check::workflow(&registry, &conn, &w).unwrap();
        }

        // A changed one is kept as it is when the server starts again.
        conn.execute(
            "UPDATE workflows SET enabled = 0 WHERE id = ?1",
            [DUE_TASKS],
        )
        .unwrap();
        seed(&conn, &state.config, 1).unwrap();
        assert!(
            !super::super::get(&conn, DUE_TASKS)
                .unwrap()
                .unwrap()
                .enabled
        );

        // With the puller turned off in the config, FX rates is seeded off.
        let mut config = Config::default();
        config.fx.enabled = false;
        let off = state_with(config);
        let w = super::super::get(&off.db.get().unwrap(), FX_RATES)
            .unwrap()
            .unwrap();
        assert!(!w.enabled);
    }

    /// `fx::tests::run_once_backfills_from_the_provider` through the step:
    /// the first run at start fills the history, the next after the interval
    /// finds nothing new.
    #[tokio::test]
    async fn fx_rates_fetch_through_the_step() {
        use axum::{Router, extract::Path, routing::get};
        async fn series(Path(range): Path<String>) -> String {
            let (start, end) = range.split_once("..").unwrap();
            format!(r#"{{"rates":{{"{start}":{{"EUR":0.85}},"{end}":{{"EUR":0.86}}}}}}"#)
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let stub = tokio::spawn(async move {
            axum::serve(listener, Router::new().route("/v1/:range", get(series)))
                .await
                .unwrap();
        });
        let mut config = Config::default();
        config.fx.base_url = format!("http://127.0.0.1:{port}/v1");
        let state = state_with(config);
        only(&state, FX_RATES);
        {
            let conn = state.db.get().unwrap();
            let year_ago = Local::now().date_naive() - Duration::days(400);
            let at = year_ago
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp_millis();
            conn.execute(
                "INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, date, created_at)
                 VALUES ('a', 'expense', 1.0, 'USD', 1.0, 1.0, ?1, 0)",
                params![at],
            )
            .unwrap();
        }

        let now = Local::now();
        assert_eq!(pass(&state, now).await, 1, "it runs at start");
        let first = last(&state, FX_RATES);
        assert!(first["written"].as_u64().unwrap() >= 3, "{first}");
        assert_eq!(
            pass(&state, now + Duration::hours(1)).await,
            0,
            "not before 6 hours"
        );
        assert_eq!(pass(&state, now + Duration::hours(6)).await, 1);
        assert_eq!(last(&state, FX_RATES)["words"], "No new rates");
        stub.abort();
    }

    /// The notifier's "once per crossing", through the step and across a
    /// restart: a task that fell due fires on the next minute's run, not
    /// again on the run after, nor after the server starts again.
    #[tokio::test]
    async fn a_due_task_is_notified_once_across_a_restart() {
        let state = state_with(Config::default());
        only(&state, DUE_TASKS);
        let now_ms = db::server_time_ms();
        let today = crate::handlers::agenda::local_day_start_ms(now_ms);
        {
            let conn = state.db.get().unwrap();
            for (id, title, day, minutes) in [
                ("due", "Pay rent", today - DAY_MS, Some(9 * 60)),
                ("later", "Next week", today + 7 * DAY_MS, None),
            ] {
                conn.execute(
                    "INSERT INTO tasks (id, date, title, done, carry_over, sort_order, due_date, due_time_minutes, created_at)
                     VALUES (?1, ?2, ?3, 0, 1, 0, ?2, ?4, 0)",
                    params![id, day, title, minutes],
                )
                .unwrap();
            }
        }
        let now = Local::now();
        assert_eq!(pass(&state, now).await, 1);
        let first = last(&state, DUE_TASKS);
        assert_eq!(first["tasks"], json!(["Pay rent"]));
        assert_eq!(first["words"], "1 task due: Pay rent");
        assert_eq!(
            pass(&state, now + Duration::seconds(30)).await,
            0,
            "every minute"
        );
        assert_eq!(pass(&state, now + Duration::minutes(1)).await, 1);
        assert_eq!(last(&state, DUE_TASKS)["tasks"], json!([]));

        // A restart: a new state on the same database.
        let again = AppState::new(Config::default(), state.db.clone());
        super::super::engine::recover(&again.db.get().unwrap(), db::server_time_ms()).unwrap();
        assert_eq!(pass(&again, now + Duration::minutes(2)).await, 1);
        assert_eq!(last(&again, DUE_TASKS)["words"], "No task fell due");

        // Runs that found nothing say nothing to What happened; the one that
        // notified does.
        let finished = events::since(
            &state.db.get().unwrap(),
            0,
            &[super::super::engine::FINISHED],
            10,
        )
        .unwrap();
        assert_eq!(finished.len(), 1);
        assert_eq!(finished[0].data.as_ref().unwrap()["changed"], true);
    }

    /// Housekeeping's three steps through the engine: model errors, signals
    /// and the runs that did nothing, each past its retention.
    #[tokio::test]
    async fn housekeeping_prunes_what_is_past_its_retention() {
        let state = state_with(Config::default());
        only(&state, HOUSEKEEPING);
        let now_ms = db::server_time_ms();
        let old = now_ms - 40 * DAY_MS;
        {
            let conn = state.db.get().unwrap();
            let origin = crate::model_errors::Origin {
                task: "receipt_ocr",
                source: "receipt:r1",
            };
            let check = |detail: &str| crate::receipt_checks::Check {
                name: "date".into(),
                status: crate::receipt_checks::Status::Failed,
                detail: detail.into(),
            };
            crate::model_errors::log_checks(&conn, &origin, "m", "x", &[check("old")], old)
                .unwrap();
            crate::model_errors::log_checks(&conn, &origin, "m", "x", &[check("new")], now_ms)
                .unwrap();
            events::publish(&conn, &Event::signal("receipt.read"), old).unwrap();
            events::publish(&conn, &Event::signal("receipt.read"), now_ms).unwrap();
            // Runs of Due tasks: two old ones that did nothing go; one old
            // that changed something, the latest "every" one and a new one stay.
            for (id, at, changed) in [
                ("r1", old, false),
                ("r2", old + 1, false),
                ("r3", old - 1, true),
                ("r4", now_ms, false),
            ] {
                conn.execute(
                    "INSERT INTO workflow_runs (id, workflow_id, trigger, started_at, ended_at, state, tries, summary_json)
                     VALUES (?1, ?2, 'manual', ?3, ?3, 'done', 1, ?4)",
                    params![id, DUE_TASKS, at, json!({ "changed": changed, "events": 0 }).to_string()],
                )
                .unwrap();
            }
            conn.execute(
                "INSERT INTO workflow_runs (id, workflow_id, trigger, started_at, ended_at, state, tries, summary_json)
                 VALUES ('e1', ?1, 'every', ?2, ?2, 'done', 1, '{\"changed\":false}')",
                params![DUE_TASKS, old],
            )
            .unwrap();
        }

        assert_eq!(pass(&state, Local::now()).await, 1);
        let summary: Value = state
            .db
            .get()
            .unwrap()
            .query_row(
                "SELECT summary_json FROM workflow_runs WHERE workflow_id = ?1",
                [HOUSEKEEPING],
                |r| r.get::<_, String>(0),
            )
            .map(|s| serde_json::from_str(&s).unwrap())
            .unwrap();
        let words: Vec<&str> = summary["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["summary"]["words"].as_str().unwrap())
            .collect();
        assert_eq!(
            words,
            [
                "1 error and 0 failed readings deleted",
                "1 signal deleted",
                "2 runs deleted"
            ]
        );
        let conn = state.db.get().unwrap();
        let left: Vec<String> = conn
            .prepare("SELECT id FROM workflow_runs WHERE workflow_id = ?1 ORDER BY id")
            .unwrap()
            .query_map([DUE_TASKS], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(left, ["e1", "r3", "r4"]);
        drop(conn);
        assert_eq!(runs(&state, HOUSEKEEPING), 1);
    }
}
