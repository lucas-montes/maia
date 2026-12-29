//! The engine with test steps: each trigger, each condition, retries and
//! their cap, a restart, the concurrency limits and a chain.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Duration, Local, TimeZone};
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use super::engine::{self, Engine, Limits};
use super::{Ctx, Outcome, Registry, Step, StepFuture, Workflow};
use crate::events::{self, Event};
use crate::server::AppState;
use crate::{Config, db};

/// What the test steps saw and hold.
struct Probe {
    /// (workflow, trigger, event seqs) of each `record`.
    log: Mutex<Vec<(String, String, Vec<i64>)>>,
    /// Calls of `fail`.
    fails: AtomicU32,
    /// `hold` takes one permit and keeps it.
    gate: Semaphore,
}

impl Default for Probe {
    fn default() -> Self {
        Self {
            log: Mutex::default(),
            fails: AtomicU32::default(),
            gate: Semaphore::new(0),
        }
    }
}

/// Logs what it was handed; `settings.changed` says whether it changed.
struct Record(Arc<Probe>);
/// Fails its first `settings.times` calls (every call when not set).
struct Fail(Arc<Probe>);
/// Waits for a permit of the gate.
struct Hold(Arc<Probe>);

impl Step for Record {
    fn name(&self) -> &'static str {
        "record"
    }
    fn run(&self, ctx: Ctx, settings: Value) -> StepFuture {
        let probe = self.0.clone();
        Box::pin(async move {
            let seqs = ctx.events.iter().map(|e| e.seq).collect();
            probe
                .log
                .lock()
                .unwrap()
                .push((ctx.workflow_id, ctx.trigger, seqs));
            Ok(Outcome {
                changed: settings["changed"] == true,
                summary: json!({ "recorded": true }),
            })
        })
    }
}

impl Step for Fail {
    fn name(&self) -> &'static str {
        "fail"
    }
    fn run(&self, _ctx: Ctx, settings: Value) -> StepFuture {
        let probe = self.0.clone();
        Box::pin(async move {
            let n = probe.fails.fetch_add(1, Ordering::SeqCst) + 1;
            match settings["times"].as_u64() {
                Some(times) if u64::from(n) > times => Ok(Outcome::default()),
                _ => anyhow::bail!("try {n} failed"),
            }
        })
    }
}

impl Step for Hold {
    fn name(&self) -> &'static str {
        "hold"
    }
    fn run(&self, _ctx: Ctx, _settings: Value) -> StepFuture {
        let probe = self.0.clone();
        Box::pin(async move {
            probe.gate.acquire().await?.forget();
            Ok(Outcome::default())
        })
    }
}

fn engine(probe: &Arc<Probe>, limits: Limits) -> Engine {
    Engine::new(
        Registry::with(vec![
            Arc::new(Record(probe.clone())),
            Arc::new(Fail(probe.clone())),
            Arc::new(Hold(probe.clone())),
        ]),
        limits,
    )
}

fn setup() -> (AppState, Arc<Probe>) {
    setup_with(Limits::default())
}

fn setup_with(limits: Limits) -> (AppState, Arc<Probe>) {
    let probe = Arc::new(Probe::default());
    let mut state = AppState::new(Config::default(), db::init_memory().unwrap());
    state.workflows = engine(&probe, limits);
    (state, probe)
}

fn workflow(id: &str, triggers: Value, conditions: Value, steps: Value) -> Workflow {
    Workflow {
        id: id.into(),
        name: id.to_uppercase(),
        enabled: true,
        triggers: serde_json::from_value(triggers).unwrap(),
        conditions: serde_json::from_value(conditions).unwrap(),
        steps: serde_json::from_value(steps).unwrap(),
        settings: json!({}),
        seeded: false,
    }
}

fn save(state: &AppState, w: &Workflow) {
    super::save(&state.db.get().unwrap(), w, db::server_time_ms()).unwrap();
}

fn publish(state: &AppState, event: Event) -> i64 {
    events::publish(&state.db.get().unwrap(), &event, db::server_time_ms()).unwrap()
}

fn read(state: &AppState, kind: &str, receipt: &str, data: Value) -> i64 {
    publish(
        state,
        Event::signal(kind).about("receipts", receipt).data(data),
    )
}

/// One pass at [now], waiting for the runs it started.
async fn pass(state: &AppState, now: DateTime<Local>) -> usize {
    let started = engine::tick(state, now).unwrap();
    let n = started.len();
    for run in started {
        run.await.unwrap();
    }
    n
}

fn cursor(state: &AppState, id: &str) -> Option<i64> {
    events::cursor(&state.db.get().unwrap(), &super::consumer(id)).unwrap()
}

/// (trigger, state, tries, error) of each run of [id], oldest first.
fn runs(state: &AppState, id: &str) -> Vec<(String, String, u32, Option<String>)> {
    let conn = state.db.get().unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT trigger, state, tries, error FROM workflow_runs WHERE workflow_id = ?1
              ORDER BY started_at, rowid",
        )
        .unwrap();
    stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn logged(probe: &Probe) -> Vec<(String, String, Vec<i64>)> {
    std::mem::take(&mut *probe.log.lock().unwrap())
}

fn at(day: u32, hour: u32, minute: u32) -> DateTime<Local> {
    Local
        .with_ymd_and_hms(2026, 12, day, hour, minute, 0)
        .single()
        .unwrap()
}

const RECORD: &str = r#"[{"step": "record"}]"#;

fn steps(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[tokio::test]
async fn an_event_trigger_runs_for_the_new_events_of_its_kinds_and_moves_the_cursor() {
    let (state, probe) = setup();
    let before = read(&state, "receipt.read", "r0", json!({}));
    let w = workflow(
        "w",
        json!([{ "kind": "event", "kinds": ["receipt.read"] }]),
        json!([]),
        steps(RECORD),
    );
    save(&state, &w);
    assert_eq!(
        cursor(&state, "w"),
        Some(before),
        "starts after what was there"
    );
    let a = read(&state, "receipt.read", "r1", json!({}));
    publish(&state, Event::signal("statement.read"));
    let b = read(&state, "receipt.read", "r2", json!({}));
    let now = Local::now();
    assert_eq!(pass(&state, now).await, 1);
    assert_eq!(
        logged(&probe),
        vec![("w".into(), "event".into(), vec![a, b])]
    );
    assert_eq!(cursor(&state, "w"), Some(b));
    assert_eq!(runs(&state, "w")[0].1, "done");
    assert_eq!(pass(&state, now).await, 0, "nothing new");

    // Turned off, it keeps no cursor; turned on, it starts from then.
    save(
        &state,
        &Workflow {
            enabled: false,
            ..w.clone()
        },
    );
    assert_eq!(cursor(&state, "w"), None);
    read(&state, "receipt.read", "r3", json!({}));
    assert_eq!(pass(&state, now).await, 0);
    save(&state, &w);
    assert_eq!(
        pass(&state, now).await,
        0,
        "what came while off is not handled"
    );
}

#[tokio::test]
async fn field_conditions_pass_over_the_events_that_fail_them_without_a_run() {
    let (state, probe) = setup();
    let w = workflow(
        "w",
        json!([{ "kind": "event", "kinds": ["receipt.read"] }]),
        json!([
            { "kind": "fieldEquals", "field": "data.state", "value": "settled" },
            { "kind": "fieldContains", "field": "subjectTable", "value": "receipt" },
            { "kind": "fieldContains", "field": "data.tags", "value": "food" },
        ]),
        steps(RECORD),
    );
    save(&state, &w);
    let failed = read(
        &state,
        "receipt.read",
        "r1",
        json!({"state": "failed", "tags": ["food"]}),
    );
    let now = Local::now();
    assert_eq!(pass(&state, now).await, 0);
    assert_eq!(cursor(&state, "w"), Some(failed), "passed over");
    read(
        &state,
        "receipt.read",
        "r2",
        json!({"state": "settled", "tags": ["fuel"]}),
    );
    let wanted = read(
        &state,
        "receipt.read",
        "r3",
        json!({"state": "settled", "tags": ["food"]}),
    );
    assert_eq!(pass(&state, now).await, 1);
    assert_eq!(logged(&probe)[0].2, vec![wanted]);
}

#[tokio::test]
async fn not_locked_passes_over_a_confirmed_receipt() {
    let (state, probe) = setup();
    state
        .db
        .get()
        .unwrap()
        .execute_batch(
            "INSERT INTO receipts (id, local_path, created_at, updated_at, confirmed_at)
             VALUES ('done', '', 1, 1, 2), ('open', '', 1, 1, NULL)",
        )
        .unwrap();
    save(
        &state,
        &workflow(
            "w",
            json!([{ "kind": "event", "kinds": ["receipt.read"] }]),
            json!([{ "kind": "notLocked" }]),
            steps(RECORD),
        ),
    );
    read(&state, "receipt.read", "done", json!({}));
    let open = read(&state, "receipt.read", "open", json!({}));
    assert_eq!(pass(&state, Local::now()).await, 1);
    assert_eq!(logged(&probe)[0].2, vec![open]);
}

#[tokio::test]
async fn every_n_minutes_runs_from_the_last_such_run() {
    let (state, probe) = setup();
    save(
        &state,
        &workflow(
            "w",
            json!([{ "kind": "every", "minutes": 60 }]),
            json!([]),
            steps(RECORD),
        ),
    );
    let t0 = Local::now();
    assert_eq!(pass(&state, t0).await, 1, "due at once the first time");
    assert_eq!(pass(&state, t0 + Duration::minutes(30)).await, 0);
    assert_eq!(pass(&state, t0 + Duration::minutes(60)).await, 1);
    let triggers: Vec<String> = logged(&probe).into_iter().map(|l| l.1).collect();
    assert_eq!(triggers, ["every", "every"]);
}

#[tokio::test]
async fn a_daily_window_runs_once_each_time_it_opens() {
    let (state, probe) = setup();
    save(
        &state,
        &workflow(
            "w",
            json!([{ "kind": "daily", "start": "02:00", "end": "06:00" }]),
            json!([]),
            steps(RECORD),
        ),
    );
    assert_eq!(pass(&state, at(20, 1, 59)).await, 0, "not open yet");
    assert_eq!(pass(&state, at(20, 3, 0)).await, 1);
    assert_eq!(pass(&state, at(20, 4, 0)).await, 0, "once per opening");
    assert_eq!(pass(&state, at(20, 6, 0)).await, 0, "closed");
    assert_eq!(pass(&state, at(21, 2, 0)).await, 1, "the next day");
    assert_eq!(logged(&probe).len(), 2);

    // A window across midnight opened the evening before.
    save(
        &state,
        &workflow(
            "night",
            json!([{ "kind": "daily", "start": "23:00", "end": "01:00" }]),
            json!([]),
            steps(RECORD),
        ),
    );
    assert_eq!(pass(&state, at(22, 0, 30)).await, 1);
    assert_eq!(pass(&state, at(22, 0, 45)).await, 0);
    assert_eq!(pass(&state, at(22, 23, 5)).await, 1);
}

#[tokio::test]
async fn a_window_condition_holds_the_events_back_until_it_opens() {
    let (state, probe) = setup();
    save(
        &state,
        &workflow(
            "w",
            json!([{ "kind": "event", "kinds": ["receipt.read"] }]),
            json!([{ "kind": "window", "start": "02:00", "end": "06:00" }]),
            steps(RECORD),
        ),
    );
    let before = cursor(&state, "w");
    let e = read(&state, "receipt.read", "r", json!({}));
    assert_eq!(pass(&state, at(20, 12, 0)).await, 0);
    assert_eq!(cursor(&state, "w"), before, "the event waits");
    assert_eq!(pass(&state, at(21, 2, 30)).await, 1);
    assert_eq!(logged(&probe)[0].2, vec![e]);
}

#[test]
fn cloud_calls_left_while_one_cloud_model_can_be_asked() {
    assert!(
        super::calls_left([].into_iter()),
        "no cloud model limits nothing"
    );
    assert!(super::calls_left([false, true].into_iter()));
    assert!(!super::calls_left([false, false].into_iter()));
}

#[tokio::test]
async fn cloud_calls_left_holds_with_no_cloud_model() {
    let (state, probe) = setup();
    save(
        &state,
        &workflow(
            "w",
            json!([{ "kind": "every", "minutes": 5 }]),
            json!([{ "kind": "cloudCallsLeft" }, { "kind": "cloudCallsLeft", "models": ["x"] }]),
            steps(RECORD),
        ),
    );
    assert_eq!(pass(&state, Local::now()).await, 1);
    assert_eq!(logged(&probe).len(), 1);
}

#[tokio::test]
async fn run_now_runs_whatever_the_triggers_and_conditions_say() {
    let (state, probe) = setup();
    save(
        &state,
        &workflow(
            "w",
            json!([]),
            json!([{ "kind": "window", "start": "02:00", "end": "03:00" }]),
            steps(RECORD),
        ),
    );
    assert_eq!(pass(&state, at(20, 12, 0)).await, 0);
    assert!(state.workflows.request("w"));
    assert!(!state.workflows.request("w"), "already asked");
    assert_eq!(pass(&state, at(20, 12, 0)).await, 1);
    assert_eq!(logged(&probe)[0].1, "manual");
    assert_eq!(pass(&state, at(20, 12, 0)).await, 0, "asked once, ran once");
    assert!(state.workflows.request("gone"));
    assert_eq!(pass(&state, at(20, 12, 0)).await, 0, "no such workflow");
}

#[tokio::test]
async fn a_failed_run_is_tried_again_with_its_events_until_the_cap_then_passed_over() {
    let (state, probe) = setup();
    save(
        &state,
        &Workflow {
            settings: json!({ "maxTries": 3 }),
            ..workflow(
                "w",
                json!([{ "kind": "event", "kinds": ["receipt.read"] }]),
                json!([]),
                steps(r#"[{"step": "record"}, {"step": "fail"}]"#),
            )
        },
    );
    let before = cursor(&state, "w");
    let e = read(&state, "receipt.read", "r", json!({}));
    let t0 = Local::now();
    assert_eq!(pass(&state, t0).await, 1);
    let first = runs(&state, "w");
    assert_eq!(first.len(), 1);
    assert_eq!((first[0].1.as_str(), first[0].2), ("failed", 1));
    assert_eq!(first[0].3.as_deref(), Some("fail: try 1 failed"));
    assert_eq!(cursor(&state, "w"), before, "not moved by a failure");

    assert_eq!(pass(&state, t0).await, 0, "waits for the backoff");
    assert_eq!(pass(&state, t0 + Duration::minutes(2)).await, 1);
    assert_eq!(
        pass(&state, t0 + Duration::minutes(3)).await,
        0,
        "the wait doubled"
    );
    assert_eq!(pass(&state, t0 + Duration::minutes(5)).await, 1);
    let tries = runs(&state, "w");
    assert_eq!(tries.len(), 1, "one run, tried again");
    assert_eq!((tries[0].1.as_str(), tries[0].2), ("failed", 3));
    let seen: Vec<Vec<i64>> = logged(&probe).into_iter().map(|l| l.2).collect();
    assert_eq!(seen, vec![vec![e]; 3], "the same events each try");

    // Given up: its events are passed over, and new ones start a new run.
    assert_eq!(pass(&state, t0 + Duration::hours(1)).await, 0);
    assert_eq!(cursor(&state, "w"), Some(e));
    let next = read(&state, "receipt.read", "r2", json!({}));
    assert_eq!(pass(&state, t0 + Duration::hours(1)).await, 1);
    assert_eq!(logged(&probe)[0].2, vec![next]);
    assert_eq!(runs(&state, "w").len(), 2);
}

#[tokio::test]
async fn a_retry_that_ends_well_moves_the_cursor() {
    let (state, _probe) = setup();
    save(
        &state,
        &workflow(
            "w",
            json!([{ "kind": "event", "kinds": ["receipt.read"] }]),
            json!([]),
            steps(r#"[{"step": "fail", "settings": {"times": 1}}]"#),
        ),
    );
    let e = read(&state, "receipt.read", "r", json!({}));
    let t0 = Local::now();
    assert_eq!(pass(&state, t0).await, 1);
    assert_ne!(cursor(&state, "w"), Some(e));
    assert_eq!(pass(&state, t0 + Duration::minutes(2)).await, 1);
    assert_eq!(cursor(&state, "w"), Some(e));
    let run = &runs(&state, "w")[0];
    assert_eq!((run.1.as_str(), run.2, run.3.clone()), ("done", 2, None));
}

#[tokio::test]
async fn an_unknown_step_fails_the_run() {
    let (state, _probe) = setup();
    save(
        &state,
        &workflow("w", json!([]), json!([]), steps(r#"[{"step": "nope"}]"#)),
    );
    state.workflows.request("w");
    assert_eq!(pass(&state, Local::now()).await, 1);
    assert_eq!(
        runs(&state, "w")[0].3.as_deref(),
        Some("there is no step nope")
    );
}

#[tokio::test]
async fn a_run_a_restart_cut_short_is_tried_again_with_its_events() {
    let (state, probe) = setup();
    save(
        &state,
        &workflow(
            "w",
            json!([{ "kind": "event", "kinds": ["receipt.read"] }]),
            json!([]),
            steps(r#"[{"step": "hold"}, {"step": "record"}]"#),
        ),
    );
    let before = cursor(&state, "w");
    let e = read(&state, "receipt.read", "r", json!({}));
    let t0 = Local::now();
    let started = engine::tick(&state, t0).unwrap();
    assert_eq!(started.len(), 1);
    // The server stops while the step waits.
    for run in started {
        run.abort();
    }
    assert_eq!(runs(&state, "w")[0].1, "running");
    assert_eq!(cursor(&state, "w"), before);

    // It starts again: a new engine, the same database.
    let mut restarted = state.clone();
    restarted.workflows = engine(&probe, Limits::default());
    assert_eq!(
        engine::recover(&restarted.db.get().unwrap(), db::server_time_ms()).unwrap(),
        1
    );
    assert_eq!(runs(&restarted, "w")[0].1, "failed");
    probe.gate.add_permits(1);
    assert_eq!(pass(&restarted, t0 + Duration::minutes(2)).await, 1);
    let run = &runs(&restarted, "w")[0];
    assert_eq!((run.1.as_str(), run.2), ("done", 2));
    assert_eq!(logged(&probe), vec![("w".into(), "event".into(), vec![e])]);
    assert_eq!(cursor(&restarted, "w"), Some(e));
}

#[tokio::test]
async fn at_most_two_runs_at_once_and_one_per_workflow() {
    let (state, probe) = setup();
    for id in ["a", "b", "c"] {
        save(
            &state,
            &workflow(
                id,
                json!([{ "kind": "every", "minutes": 1 }]),
                json!([]),
                steps(r#"[{"step": "hold"}]"#),
            ),
        );
    }
    let t0 = Local::now();
    let first = engine::tick(&state, t0).unwrap();
    assert_eq!(first.len(), 2);
    assert!(state.workflows.running("a") && state.workflows.running("b"));
    assert!(!state.workflows.request("a"), "a run of it is going");
    assert_eq!(
        engine::tick(&state, t0 + Duration::minutes(5))
            .unwrap()
            .len(),
        0,
        "both slots taken; a and b are not started twice"
    );
    probe.gate.add_permits(2);
    for run in first {
        run.await.unwrap();
    }
    let next = engine::tick(&state, t0).unwrap();
    assert_eq!(next.len(), 1);
    assert!(state.workflows.running("c"));
    probe.gate.add_permits(1);
    for run in next {
        run.await.unwrap();
    }
}

#[tokio::test]
async fn a_chain_runs_b_after_a_only_when_a_changed_something() {
    let (state, probe) = setup();
    let a = |changed: bool| {
        workflow(
            "a",
            json!([]),
            json!([]),
            json!([{ "step": "record", "settings": { "changed": changed } }]),
        )
    };
    save(&state, &a(false));
    save(
        &state,
        &workflow(
            "b",
            json!([{ "kind": "workflow", "workflow": "a", "changedOnly": true }]),
            json!([]),
            steps(RECORD),
        ),
    );
    let now = Local::now();
    state.workflows.request("a");
    assert_eq!(pass(&state, now).await, 1);
    assert_eq!(pass(&state, now).await, 0, "a changed nothing");
    assert_eq!(logged(&probe).len(), 1);

    save(&state, &a(true));
    state.workflows.request("a");
    assert_eq!(pass(&state, now).await, 1);
    assert_eq!(pass(&state, now).await, 1);
    let log = logged(&probe);
    assert_eq!(log.len(), 2);
    assert_eq!((log[1].0.as_str(), log[1].1.as_str()), ("b", "workflow"));
    let finished = || events::since(&state.db.get().unwrap(), 0, &[engine::FINISHED], 10).unwrap();
    let said = finished();
    assert_eq!(
        said.len(),
        1,
        "only a's run that changed something: nothing uses the others"
    );
    assert_eq!(said[0].data.as_ref().unwrap()["changed"], true);
    assert_eq!(said[0].subject_table.as_deref(), Some("workflows"));

    // With a workflow that runs after a whatever it changed, a run of a that
    // changed nothing says it finished too.
    save(
        &state,
        &workflow(
            "c",
            json!([{ "kind": "workflow", "workflow": "a" }]),
            json!([]),
            steps(RECORD),
        ),
    );
    save(&state, &a(false));
    state.workflows.request("a");
    assert_eq!(pass(&state, now).await, 1);
    assert_eq!(pass(&state, now).await, 1, "c, not b");
    let log = logged(&probe);
    assert_eq!((log[1].0.as_str(), log[1].1.as_str()), ("c", "workflow"));
    let said = finished();
    assert_eq!(said.len(), 2);
    assert_eq!(said[1].data.as_ref().unwrap()["changed"], false);
}

#[test]
fn a_window_may_cross_midnight_and_the_same_times_are_the_whole_day() {
    let window = |start: &str, end: &str| super::Window {
        start: start.into(),
        end: end.into(),
    };
    let at = |d: u32, h: u32, m: u32| Local.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap();
    let night = window("02:00", "06:00");
    assert!(!night.open_at(at(18, 1, 59)));
    assert!(night.open_at(at(18, 2, 0)));
    assert!(night.open_at(at(18, 5, 59)));
    assert!(!night.open_at(at(18, 6, 0)));

    let late = window("23:00", "01:30");
    assert!(late.open_at(at(18, 23, 0)));
    assert!(late.open_at(at(19, 0, 0)));
    assert!(late.open_at(at(19, 1, 29)));
    assert!(!late.open_at(at(19, 1, 30)));
    assert!(!late.open_at(at(19, 12, 0)));
    // It opened yesterday when today's opening is still to come.
    assert_eq!(late.opened_at(at(19, 1, 0)), Some(at(18, 23, 0).timestamp_millis()));
    assert_eq!(late.opened_at(at(18, 23, 30)), Some(at(18, 23, 0).timestamp_millis()));

    assert!(window("04:00", "04:00").open_at(at(18, 0, 0)));
    assert!(!window("x", "04:00").open_at(at(18, 0, 0)));
}
