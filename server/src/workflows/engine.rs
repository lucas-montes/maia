//! The engine: wakes on a new event, on a run ending or Run now, and on its
//! own tick; works out which workflows are due; and starts their runs within
//! the limits. One pass is [`tick`], so tests drive it with their own clock.
//!
//! A run handles the events after its workflow's cursor (at most
//! [`Limits::batch`]); the cursor moves past them in the transaction that
//! ends the run well, with a `workflow.finished` signal when something can
//! use it (`say_finished`). A failed run is tried again, the same events,
//! after a backoff that doubles, up to its workflow's `maxTries`; then it is
//! given up and its events are passed over.
//! A run still `running` when the server starts failed, and is tried again.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use chrono::{DateTime, Local};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use super::{Ctx, Registry, StepCall, Trigger, Workflow};
use crate::events::{self, Event, Stored};
use crate::server::AppState;

/// The signal a run that ended well publishes, `data: {workflow, changed}`,
/// unless it changed nothing and no workflow follows it whatever it changed.
pub const FINISHED: &str = "workflow.finished";

/// How the engine runs.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Runs going at once, across workflows (one per workflow at a time).
    pub at_once: usize,
    /// How often it looks, without a wake.
    pub tick: Duration,
    /// How long it waits after an event's wake: the wake comes when the event
    /// is written, before its transaction commits.
    pub settle: Duration,
    /// Tries of a failing run, unless its workflow's `maxTries` says.
    pub max_tries: u32,
    /// The wait before the second try; it doubles after each.
    pub backoff_ms: i64,
    /// Events one run handles at most.
    pub batch: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            at_once: 2,
            tick: Duration::from_secs(30),
            settle: Duration::from_millis(500),
            max_tries: 3,
            backoff_ms: 60_000,
            batch: 200,
        }
    }
}

/// The most `maxTries` can be.
pub const MAX_TRIES: u32 = 20;

#[derive(Default)]
struct Live {
    /// Workflows with a run going.
    running: HashSet<String>,
    /// Workflows asked to Run now.
    requested: HashSet<String>,
}

struct Inner {
    registry: Registry,
    limits: Limits,
    live: Mutex<Live>,
    wake: Notify,
}

/// The engine's steps, limits and the runs going now. Cheap to clone.
#[derive(Clone)]
pub struct Engine(Arc<Inner>);

impl Default for Engine {
    fn default() -> Self {
        Self::new(Registry::builtin(), Limits::default())
    }
}

impl Engine {
    pub fn new(registry: Registry, limits: Limits) -> Self {
        Self(Arc::new(Inner {
            registry,
            limits,
            live: Mutex::default(),
            wake: Notify::new(),
        }))
    }

    pub fn registry(&self) -> &Registry {
        &self.0.registry
    }

    pub fn limits(&self) -> &Limits {
        &self.0.limits
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.0.live.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether workflow [id] has a run going.
    pub fn running(&self, id: &str) -> bool {
        self.live().running.contains(id)
    }

    /// Asks for a run of [id] now, whatever its triggers and conditions say;
    /// `false` when one is going or already asked for.
    pub fn request(&self, id: &str) -> bool {
        let asked = {
            let mut live = self.live();
            !live.running.contains(id) && live.requested.insert(id.to_string())
        };
        if asked {
            self.0.wake.notify_one();
        }
        asked
    }

    fn ended(&self, id: &str) {
        self.live().running.remove(id);
        self.0.wake.notify_one();
    }
}

/// Keeps [w]'s cursor while it is on and has an event trigger: a new one
/// starts after the last event. Otherwise drops it, so it holds back no
/// pruning; turned on again, it starts from then.
pub fn keep_cursor(conn: &Connection, w: &Workflow) -> rusqlite::Result<()> {
    let consumer = w.consumer();
    if w.enabled && !w.kinds().is_empty() {
        if events::cursor(conn, &consumer)?.is_none() {
            events::advance(conn, &consumer, events::last_seq(conn)?)?;
        }
    } else {
        events::drop_cursor(conn, &consumer)?;
    }
    Ok(())
}

/// Marks the runs a stop cut short failed, to be tried again.
pub fn recover(conn: &Connection, now: i64) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE workflow_runs SET state = 'failed', ended_at = ?1,
                error = 'the server stopped while it ran'
          WHERE state = 'running'",
        [now],
    )
}

/// Starts the engine. Runs a restart cut short are failed first.
pub fn spawn(state: AppState) {
    match state.db.get() {
        Ok(conn) => {
            if let Err(e) = recover(&conn, crate::db::server_time_ms()) {
                tracing::warn!(error = %e, "workflows: could not close the runs a restart cut short");
            }
        }
        Err(e) => tracing::warn!(error = %e, "workflows: no database at start"),
    }
    tokio::spawn(async move {
        let limits = state.workflows.limits().clone();
        loop {
            if let Err(e) = tick(&state, Local::now()) {
                tracing::warn!(error = %format!("{e:#}"), "workflows: could not look for work");
            }
            let by_event = tokio::select! {
                _ = events::notified() => true,
                _ = state.workflows.0.wake.notified() => false,
                _ = tokio::time::sleep(limits.tick) => false,
            };
            if by_event {
                tokio::time::sleep(limits.settle).await;
            }
        }
    });
}

/// A run about to start.
struct Plan {
    workflow: Workflow,
    run_id: String,
    trigger: String,
    events: Vec<Stored>,
    event_to: Option<i64>,
    started_at: i64,
}

/// One pass at [now]: starts the runs that are due, within the limits, and
/// returns them.
pub fn tick(state: &AppState, now: DateTime<Local>) -> anyhow::Result<Vec<JoinHandle<()>>> {
    let engine = &state.workflows;
    let conn = state.db.get()?;
    let workflows = super::all(&conn)?;
    let mut plans = Vec::new();
    {
        let mut live = engine.live();
        let ids: HashSet<&str> = workflows.iter().map(|w| w.id.as_str()).collect();
        live.requested.retain(|id| ids.contains(id.as_str()));
        let mut free = engine.limits().at_once.saturating_sub(live.running.len());
        for w in workflows {
            if let Err(e) = keep_cursor(&conn, &w) {
                tracing::warn!(workflow = %w.id, error = %e, "workflows: could not keep a cursor");
            }
            if free == 0 || live.running.contains(&w.id) {
                continue;
            }
            let requested = live.requested.contains(&w.id);
            let id = w.id.clone();
            match plan(state, &conn, w, now, requested) {
                Ok(Some(p)) => {
                    live.requested.remove(&id);
                    live.running.insert(id);
                    plans.push(p);
                    free -= 1;
                }
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!(workflow = %id, error = %format!("{e:#}"), "workflows: could not plan a run")
                }
            }
        }
    }
    drop(conn);
    Ok(plans.into_iter().map(|p| start(state, p)).collect())
}

/// Triggers of runs made apart from the engine ([record]): a read by hand
/// and a restart's resume. The engine neither tries them again nor counts
/// them as its last run.
pub const APART: [&str; 2] = ["read", "resume"];

/// Records work done apart from the engine as one ended run of workflow
/// [id], started by [trigger] (one of [APART]) at [started_at], with one
/// step's outcome; it says it finished as the engine's runs do. Nothing
/// when the workflow is gone.
pub fn record(
    state: &AppState,
    id: &str,
    trigger: &str,
    started_at: i64,
    step: &str,
    changed: bool,
    summary: Value,
) -> anyhow::Result<()> {
    debug_assert!(APART.contains(&trigger));
    let mut conn = state.db.get()?;
    let tx = conn.transaction()?;
    if super::get(&tx, id)?.is_none() {
        return Ok(());
    }
    let now = crate::db::server_time_ms().max(started_at);
    let run_id = uuid::Uuid::now_v7().to_string();
    let summary = json!({
        "changed": changed,
        "events": 0,
        "steps": [{ "step": step, "changed": changed, "summary": summary }],
    });
    tx.execute(
        "INSERT INTO workflow_runs (id, workflow_id, trigger, started_at, ended_at, state, tries,
                                    summary_json)
         VALUES (?1, ?2, ?3, ?4, ?5, 'done', 1, ?6)",
        params![run_id, id, trigger, started_at, now, summary.to_string()],
    )?;
    say_finished(&tx, id, &run_id, changed, now)?;
    tx.commit()?;
    Ok(())
}

/// The latest run of a workflow.
struct LastRun {
    id: String,
    trigger: String,
    event_from: Option<i64>,
    event_to: Option<i64>,
    state: String,
    tries: u32,
    ended_at: Option<i64>,
}

fn last_run(conn: &Connection, workflow: &str) -> rusqlite::Result<Option<LastRun>> {
    conn.query_row(
        "SELECT id, trigger, event_from, event_to, state, tries, ended_at FROM workflow_runs
          WHERE workflow_id = ?1 AND trigger NOT IN ('read', 'resume')
          ORDER BY started_at DESC, rowid DESC LIMIT 1",
        [workflow],
        |r| {
            Ok(LastRun {
                id: r.get(0)?,
                trigger: r.get(1)?,
                event_from: r.get(2)?,
                event_to: r.get(3)?,
                state: r.get(4)?,
                tries: r.get(5)?,
                ended_at: r.get(6)?,
            })
        },
    )
    .optional()
}

fn max_tries(state: &AppState, w: &Workflow) -> u32 {
    w.settings
        .get("maxTries")
        .and_then(Value::as_u64)
        .map_or(state.workflows.limits().max_tries, |n| {
            n.clamp(1, u64::from(MAX_TRIES)) as u32
        })
}

/// Whether [trigger] of [w], a clock one, is due at [now].
fn clock_due(
    conn: &Connection,
    w: &Workflow,
    trigger: &Trigger,
    now: DateTime<Local>,
) -> rusqlite::Result<bool> {
    let last_started = |label: &str, since: i64| -> rusqlite::Result<Option<i64>> {
        conn.query_row(
            "SELECT max(started_at) FROM workflow_runs
              WHERE workflow_id = ?1 AND trigger = ?2 AND started_at >= ?3",
            params![w.id, label, since],
            |r| r.get(0),
        )
    };
    let at = now.timestamp_millis();
    Ok(match trigger {
        Trigger::Daily { window } => match window.opened_at(now) {
            Some(opened) if window.open_at(now) => last_started("daily", opened)?.is_none(),
            _ => false,
        },
        Trigger::Every { minutes } => match last_started("every", i64::MIN)? {
            None => true,
            Some(t) => at >= t + i64::from((*minutes).max(1)) * 60_000,
        },
        _ => false,
    })
}

/// What [w] should do now: try its failed run again, run for its events or
/// its clock or Run now, or nothing. Passes over events it does not want.
fn plan(
    state: &AppState,
    conn: &Connection,
    w: Workflow,
    now: DateTime<Local>,
    requested: bool,
) -> anyhow::Result<Option<Plan>> {
    let at = now.timestamp_millis();
    let consumer = w.consumer();
    let tries = max_tries(state, &w);
    if let Some(last) = last_run(conn, &w.id)? {
        let mut last = last;
        if last.state == "running" {
            // It stopped without ending (its end could not be saved).
            conn.execute(
                "UPDATE workflow_runs SET state = 'failed', ended_at = ?2,
                        error = 'it stopped without ending' WHERE id = ?1",
                params![last.id, at],
            )?;
            last.state = "failed".into();
            last.ended_at = Some(at);
        }
        if last.state == "failed" {
            if last.tries < tries {
                if !(w.enabled || requested) {
                    return Ok(None);
                }
                let wait = state.workflows.limits().backoff_ms << (last.tries.max(1) - 1).min(20);
                if !requested && at < last.ended_at.unwrap_or(0) + wait {
                    return Ok(None);
                }
                return retry(conn, w, last, at).map(Some);
            }
            // Given up: its events are passed over.
            if let Some(to) = last.event_to
                && events::cursor(conn, &consumer)?.is_some()
            {
                events::advance(conn, &consumer, to)?;
            }
        }
    }

    let kinds = w.kinds();
    let (mut wanted, mut event_from, mut event_to) = (Vec::new(), None, None);
    if w.enabled && !kinds.is_empty() {
        let cursor = match events::cursor(conn, &consumer)? {
            Some(c) => c,
            None => events::last_seq(conn)?,
        };
        let fetched = events::since(conn, cursor, &kinds, state.workflows.limits().batch)?;
        event_from = fetched.first().map(|e| e.seq);
        event_to = fetched.last().map(|e| e.seq);
        for e in fetched {
            if w.wants(conn, &e)? {
                wanted.push(e);
            }
        }
    }
    let mut trigger = None;
    if requested {
        trigger = Some("manual");
    } else if w.enabled {
        for t in &w.triggers {
            if clock_due(conn, &w, t, now)? {
                trigger = Some(t.label());
                break;
            }
        }
        if trigger.is_none()
            && let Some(first) = wanted.first()
        {
            trigger = w
                .triggers
                .iter()
                .find(|t| t.matches(first))
                .map(Trigger::label);
        }
    }
    let Some(trigger) = trigger else {
        if let Some(to) = event_to {
            events::advance(conn, &consumer, to)?;
        }
        return Ok(None);
    };
    if trigger != "manual" && !w.conditions.iter().all(|c| c.holds(state, now)) {
        return Ok(None);
    }
    let run_id = uuid::Uuid::now_v7().to_string();
    conn.execute(
        "INSERT INTO workflow_runs (id, workflow_id, trigger, event_from, event_to, started_at,
                                    state, tries)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'running', 1)",
        params![run_id, w.id, trigger, event_from, event_to, at],
    )?;
    Ok(Some(Plan {
        workflow: w,
        run_id,
        trigger: trigger.to_string(),
        events: wanted,
        event_to,
        started_at: at,
    }))
}

/// [last] again, with the same events it was given.
fn retry(conn: &Connection, w: Workflow, last: LastRun, at: i64) -> anyhow::Result<Plan> {
    let mut events = Vec::new();
    if let (Some(from), Some(to)) = (last.event_from, last.event_to) {
        let n = usize::try_from(to - from + 1).unwrap_or(0);
        for e in events::since(conn, from - 1, &w.kinds(), n)? {
            if e.seq <= to && w.wants(conn, &e)? {
                events.push(e);
            }
        }
    }
    conn.execute(
        "UPDATE workflow_runs SET state = 'running', tries = tries + 1, started_at = ?2,
                ended_at = NULL, error = NULL WHERE id = ?1",
        params![last.id, at],
    )?;
    Ok(Plan {
        workflow: w,
        run_id: last.id,
        trigger: last.trigger,
        events,
        event_to: last.event_to,
        started_at: at,
    })
}

/// How the steps went: whether one changed something, and each one's
/// summary; or the error that stopped them, with the summaries so far.
type Ran = Result<(bool, Vec<Value>), (String, Vec<Value>)>;

fn start(state: &AppState, plan: Plan) -> JoinHandle<()> {
    let state = state.clone();
    tokio::spawn(async move {
        let ctx = Ctx {
            state: state.clone(),
            workflow_id: plan.workflow.id.clone(),
            workflow: Arc::new(plan.workflow.clone()),
            run_id: plan.run_id.clone(),
            trigger: plan.trigger.clone(),
            events: Arc::new(plan.events.clone()),
        };
        let registry = state.workflows.registry().clone();
        let steps = plan.workflow.steps.clone();
        // Its own task, so a step that panics fails the run, not the engine.
        let ran = match tokio::spawn(run_steps(registry, steps, ctx)).await {
            Ok(ran) => ran,
            Err(e) => Err((format!("a step stopped: {e}"), Vec::new())),
        };
        if let Err(e) = finish(&state, &plan, ran) {
            tracing::warn!(workflow = %plan.workflow.id, error = %format!("{e:#}"), "workflows: could not save a run's end");
        }
        state.workflows.ended(&plan.workflow.id);
    })
}

async fn run_steps(registry: Registry, steps: Vec<StepCall>, ctx: Ctx) -> Ran {
    let mut changed = false;
    let mut summaries = Vec::new();
    for call in steps {
        let Some(step) = registry.get(&call.step) else {
            return Err((format!("there is no step {}", call.step), summaries));
        };
        match step.run(ctx.clone(), call.settings.clone()).await {
            Ok(outcome) => {
                changed |= outcome.changed;
                summaries.push(json!({
                    "step": call.step,
                    "changed": outcome.changed,
                    "summary": outcome.summary,
                }));
            }
            Err(e) => return Err((format!("{}: {e:#}", call.step), summaries)),
        }
    }
    Ok((changed, summaries))
}

/// Saves how [plan]'s run ended. A run that ended well moves the cursor past
/// its events and says it finished, in one transaction.
fn finish(state: &AppState, plan: &Plan, ran: Ran) -> anyhow::Result<()> {
    let mut conn = state.db.get()?;
    let tx = conn.transaction()?;
    // Never before it started, whatever the clock it was started by.
    let now = crate::db::server_time_ms().max(plan.started_at);
    let w = &plan.workflow;
    match ran {
        Ok((changed, steps)) => {
            let summary =
                json!({ "changed": changed, "events": plan.events.len(), "steps": steps });
            tx.execute(
                "UPDATE workflow_runs SET state = 'done', ended_at = ?2, summary_json = ?3,
                        error = NULL WHERE id = ?1",
                params![plan.run_id, now, summary.to_string()],
            )?;
            if let Some(to) = plan.event_to
                && events::cursor(&tx, &w.consumer())?.is_some()
            {
                events::advance(&tx, &w.consumer(), to)?;
            }
            say_finished(&tx, &w.id, &plan.run_id, changed, now)?;
        }
        Err((error, steps)) => {
            tracing::warn!(workflow = %w.id, run = %plan.run_id, %error, "workflows: a run failed");
            let summary = json!({ "events": plan.events.len(), "steps": steps });
            tx.execute(
                "UPDATE workflow_runs SET state = 'failed', ended_at = ?2, summary_json = ?3,
                        error = ?4 WHERE id = ?1",
                params![plan.run_id, now, summary.to_string(), error],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Publishes [FINISHED] for run [run_id] of workflow [id], unless nothing
/// would use it: the run changed nothing and no workflow that is on runs
/// after this one whatever it changed. An every-minute workflow then adds
/// nothing to What happened while it finds nothing to do.
fn say_finished(
    conn: &Connection,
    id: &str,
    run_id: &str,
    changed: bool,
    now: i64,
) -> anyhow::Result<()> {
    if !changed && !followed_always(conn, id)? {
        return Ok(());
    }
    events::publish(
        conn,
        &Event::signal(FINISHED)
            .about("workflows", id)
            .run(run_id)
            .data(json!({ "workflow": id, "changed": changed })),
        now,
    )?;
    Ok(())
}

/// Whether a workflow that is on runs after [id] finishes, changed or not.
fn followed_always(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(super::all(conn)?.iter().any(|w| {
        w.enabled
            && w.triggers.iter().any(|t| {
                matches!(t, Trigger::Workflow { workflow, changed_only: false } if workflow == id)
            })
    }))
}

/// Deletes the runs that ended well more than the signal retention
/// (`events::retention_days`) before [now] having changed nothing and
/// handled no events, except the latest of each workflow and trigger (the
/// clock triggers count from it) and any a change event names. Returns how
/// many went.
pub fn prune_runs(conn: &Connection, now: i64) -> rusqlite::Result<usize> {
    let before = now - events::retention_days(conn)? * 24 * 3600 * 1000;
    conn.execute(
        "DELETE FROM workflow_runs
          WHERE state = 'done' AND ended_at < ?1 AND event_from IS NULL
            AND coalesce(json_extract(summary_json, '$.changed'), 0) = 0
            AND id NOT IN (SELECT id FROM (
                    SELECT id, row_number() OVER (PARTITION BY workflow_id, trigger
                                                  ORDER BY started_at DESC, rowid DESC) AS n
                      FROM workflow_runs) WHERE n = 1)
            AND id NOT IN (SELECT run_id FROM events
                            WHERE class = 'change' AND run_id IS NOT NULL)",
        [before],
    )
}
