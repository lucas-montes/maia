//! Workflows: background work as triggers + conditions + steps, reacting to
//! the event log (`crate::events`) and the clock.
//!
//! A *step* is one capability written in Rust ([`Step`]) and registered once
//! ([`Registry`]). A *workflow* (a `workflows` row) combines triggers (a
//! daily window, every N minutes, event kinds, another workflow finishing),
//! conditions and steps with their settings. The engine ([`engine`]) starts
//! its runs (`workflow_runs`), at most one per workflow at a time.
//!
//! Delivery is at least once: a workflow with an event trigger keeps a cursor
//! in `event_cursors` (consumer `workflow:<id>`), moved only in the
//! transaction that ends its run well, so steps must be idempotent.
//! context/plans/workflows-and-matching.md.

pub mod check;
pub mod engine;
pub mod files;
pub mod matching;
pub mod steps;
#[cfg(test)]
mod tests;
pub mod upkeep;

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use chrono::{DateTime, Local, TimeZone, Timelike};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use engine::{Engine, Limits, record, spawn};

use crate::events::Stored;
use crate::server::AppState;

/// What a step did.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Outcome {
    /// Whether it changed anything: a chained workflow may run only then.
    pub changed: bool,
    /// What it did, for the run's page.
    pub summary: Value,
}

/// What a step is handed.
#[derive(Clone)]
pub struct Ctx {
    pub state: AppState,
    pub workflow_id: String,
    /// The workflow as it was when the run started.
    pub workflow: Arc<Workflow>,
    pub run_id: String,
    /// What started the run: `manual`, `daily`, `every`, `event`, `workflow`.
    pub trigger: String,
    /// The events the run handles, oldest first; empty for a run started by
    /// the clock or by hand with nothing new.
    pub events: Arc<Vec<Stored>>,
}

pub type StepFuture = Pin<Box<dyn Future<Output = anyhow::Result<Outcome>> + Send>>;

/// One capability. It may run again for the same events (a retry, a
/// restart), so it must be idempotent.
pub trait Step: Send + Sync + 'static {
    /// Its name in `steps_json`, e.g. `read_receipts`.
    fn name(&self) -> &'static str;
    /// What people read: "Match by likeness".
    fn title(&self) -> &'static str {
        self.name()
    }
    /// One line on what it does.
    fn description(&self) -> &'static str {
        ""
    }
    /// The JSON schema of its settings. A property's `title` and
    /// `description` label its field in the desktop.
    fn settings_schema(&self) -> Value {
        serde_json::json!({ "type": "object", "properties": {} })
    }
    /// The schema the desktop is given: [settings_schema] with what can be
    /// chosen now (a strategy's `enum` and `enumTitles`).
    fn settings_schema_for(&self, _conn: &rusqlite::Connection) -> Value {
        self.settings_schema()
    }
    /// What the schema cannot say, such as a strategy that exists; the
    /// error names the setting first: `strategy does not exist`.
    fn check(&self, _conn: &rusqlite::Connection, _settings: &Value) -> Result<(), String> {
        Ok(())
    }
    fn run(&self, ctx: Ctx, settings: Value) -> StepFuture;
}

/// Every step there is, by name.
#[derive(Clone, Default)]
pub struct Registry {
    steps: BTreeMap<&'static str, Arc<dyn Step>>,
}

impl Registry {
    /// The steps the server has (`steps::all`).
    pub fn builtin() -> Self {
        Self::with(steps::all())
    }

    pub fn with(steps: Vec<Arc<dyn Step>>) -> Self {
        Self {
            steps: steps.into_iter().map(|s| (s.name(), s)).collect(),
        }
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Step>> {
        self.steps.get(name).cloned()
    }

    pub fn steps(&self) -> impl Iterator<Item = &Arc<dyn Step>> {
        self.steps.values()
    }
}

/// A daily window, `HH:MM` local time. It may cross midnight; the same time
/// for both is the whole day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub start: String,
    pub end: String,
}

impl Window {
    pub fn open_at(&self, now: DateTime<Local>) -> bool {
        let (Some(start), Some(end)) = (
            maia_read::ai_setup::minutes(&self.start),
            maia_read::ai_setup::minutes(&self.end),
        ) else {
            return false;
        };
        let minute = now.hour() * 60 + now.minute();
        match start.cmp(&end) {
            std::cmp::Ordering::Equal => true,
            std::cmp::Ordering::Less => (start..end).contains(&minute),
            std::cmp::Ordering::Greater => minute >= start || minute < end,
        }
    }

    /// When the window last opened at or before [now], as epoch ms.
    pub fn opened_at(&self, now: DateTime<Local>) -> Option<i64> {
        let start = maia_read::ai_setup::minutes(&self.start)?;
        let today = now.date_naive().and_hms_opt(start / 60, start % 60, 0)?;
        let today = Local.from_local_datetime(&today).earliest()?;
        let opened = if today > now {
            today - chrono::Duration::days(1)
        } else {
            today
        };
        Some(opened.timestamp_millis())
    }
}

/// What starts a run. Run now (`manual`) is always there and is not stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Trigger {
    /// Once each time the window opens, while it is open.
    Daily {
        #[serde(flatten)]
        window: Window,
    },
    /// Every N minutes from the last such run.
    Every { minutes: u32 },
    /// Events of these kinds.
    Event { kinds: Vec<String> },
    /// Another workflow finishing well; only when it changed something when
    /// `changed_only`.
    Workflow {
        workflow: String,
        #[serde(default)]
        changed_only: bool,
    },
}

impl Trigger {
    /// The run's `trigger` when this one started it.
    pub fn label(&self) -> &'static str {
        match self {
            Trigger::Daily { .. } => "daily",
            Trigger::Every { .. } => "every",
            Trigger::Event { .. } => "event",
            Trigger::Workflow { .. } => "workflow",
        }
    }

    /// The event kinds it reads; none for the clock.
    fn kinds(&self) -> Vec<&str> {
        match self {
            Trigger::Event { kinds } => kinds.iter().map(String::as_str).collect(),
            Trigger::Workflow { .. } => vec![engine::FINISHED],
            _ => Vec::new(),
        }
    }

    /// Whether [event] is one it reacts to.
    fn matches(&self, event: &Stored) -> bool {
        match self {
            Trigger::Event { kinds } => kinds.iter().any(|k| *k == event.kind),
            Trigger::Workflow {
                workflow,
                changed_only,
            } => {
                let data = event.data.as_ref();
                event.kind == engine::FINISHED
                    && data.and_then(|d| d["workflow"].as_str()) == Some(workflow.as_str())
                    && (!changed_only || data.is_some_and(|d| d["changed"] == true))
            }
            _ => false,
        }
    }
}

/// What must hold. The event ones pass over the events that fail them; the
/// others hold a run back (its events wait) until they hold. Run now does not
/// look at them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Condition {
    /// Inside a daily window.
    Window {
        #[serde(flatten)]
        window: Window,
    },
    /// The day's cloud limits still let one of [models] be asked (every cloud
    /// model when empty). Holds when there is no such cloud model.
    CloudCallsLeft {
        #[serde(default)]
        models: Vec<String>,
    },
    /// The event's [field] (a dotted path into it as the API shows it, e.g.
    /// `data.state` or `subjectTable`) equals [value].
    FieldEquals { field: String, value: Value },
    /// The event's [field] is a text holding [value], or a list holding it.
    FieldContains { field: String, value: Value },
    /// The event's item is not confirmed (a receipt) or locked (a reading).
    NotLocked,
}

impl Condition {
    fn about_events(&self) -> bool {
        matches!(
            self,
            Condition::FieldEquals { .. } | Condition::FieldContains { .. } | Condition::NotLocked
        )
    }

    /// Whether [event] passes; `true` for a condition not about events.
    fn passes(&self, conn: &Connection, event: &Stored) -> rusqlite::Result<bool> {
        let field = |path: &str| {
            let v = serde_json::to_value(event).unwrap_or_default();
            path.split('.').try_fold(v, |v, key| v.get(key).cloned())
        };
        Ok(match self {
            Condition::FieldEquals { field: path, value } => field(path).as_ref() == Some(value),
            Condition::FieldContains { field: path, value } => match field(path) {
                Some(Value::String(s)) => value.as_str().is_some_and(|v| s.contains(v)),
                Some(Value::Array(items)) => items.contains(value),
                _ => false,
            },
            Condition::NotLocked => !locked(conn, event)?,
            _ => true,
        })
    }

    /// Whether a run may start now; `true` for an event condition.
    fn holds(&self, state: &AppState, now: DateTime<Local>) -> bool {
        match self {
            Condition::Window { window } => window.open_at(now),
            Condition::CloudCallsLeft { models } => {
                let ai = state.ai();
                calls_left(
                    ai.models
                        .models()
                        .iter()
                        .filter(|m| !m.local())
                        .filter(|m| models.is_empty() || models.iter().any(|id| id == m.id()))
                        .map(|m| m.affordable()),
                )
            }
            _ => true,
        }
    }
}

/// Whether one of the cloud models (each: still affordable today) can be
/// asked; with none there is nothing to limit.
fn calls_left(mut affordable: impl Iterator<Item = bool>) -> bool {
    let mut any = false;
    let left = affordable.any(|a| {
        any = true;
        a
    });
    left || !any
}

/// Whether [event]'s item is a confirmed receipt or a locked reading.
fn locked(conn: &Connection, event: &Stored) -> rusqlite::Result<bool> {
    let (Some(table), Some(id)) = (&event.subject_table, &event.subject_id) else {
        return Ok(false);
    };
    let read_locked = |kind: &str| -> rusqlite::Result<bool> {
        Ok(conn
            .query_row(
                "SELECT state = 'locked' FROM document_reads WHERE kind = ?1 AND key = ?2",
                params![kind, id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false))
    };
    match table.as_str() {
        "receipts" => {
            let confirmed: bool = conn
                .query_row(
                    "SELECT confirmed_at IS NOT NULL FROM receipts WHERE id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(false);
            Ok(confirmed || read_locked("receipt")?)
        }
        "document_reads" => read_locked("statement"),
        _ => Ok(false),
    }
}

/// A step of a workflow, with its settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepCall {
    pub step: String,
    #[serde(default)]
    pub settings: Value,
}

/// A `workflows` row.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workflow {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub triggers: Vec<Trigger>,
    pub conditions: Vec<Condition>,
    pub steps: Vec<StepCall>,
    /// The workflow's own settings: `maxTries` (tries of a failing run).
    pub settings: Value,
    pub seeded: bool,
}

impl Workflow {
    /// Its cursor's consumer name in `event_cursors`.
    pub fn consumer(&self) -> String {
        consumer(&self.id)
    }

    /// The event kinds its triggers read.
    pub fn kinds(&self) -> Vec<&str> {
        let mut kinds: Vec<&str> = self.triggers.iter().flat_map(Trigger::kinds).collect();
        kinds.sort_unstable();
        kinds.dedup();
        kinds
    }

    /// Whether [event] starts it: a trigger reacts to it and every event
    /// condition passes.
    fn wants(&self, conn: &Connection, event: &Stored) -> rusqlite::Result<bool> {
        if !self.triggers.iter().any(|t| t.matches(event)) {
            return Ok(false);
        }
        for c in self.conditions.iter().filter(|c| c.about_events()) {
            if !c.passes(conn, event)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// The cursor's consumer name of workflow [id].
pub fn consumer(id: &str) -> String {
    format!("workflow:{id}")
}

const COLUMNS: &str =
    "id, name, enabled, triggers_json, conditions_json, steps_json, settings_json, seeded";

fn workflow(row: &rusqlite::Row<'_>) -> rusqlite::Result<anyhow::Result<Workflow>> {
    let id: String = row.get(0)?;
    let text = |i| row.get::<_, String>(i);
    let (triggers, conditions, steps, settings) = (text(3)?, text(4)?, text(5)?, text(6)?);
    let name = row.get(1)?;
    let enabled = row.get(2)?;
    let seeded = row.get(7)?;
    Ok((|| {
        Ok(Workflow {
            triggers: serde_json::from_str(&triggers)?,
            conditions: serde_json::from_str(&conditions)?,
            steps: serde_json::from_str(&steps)?,
            settings: serde_json::from_str(&settings)?,
            id: id.clone(),
            name,
            enabled,
            seeded,
        })
    })()
    .map_err(|e: anyhow::Error| e.context(format!("workflow {id}"))))
}

/// Every workflow, by name; one that cannot be read is left out and logged.
pub fn all(conn: &Connection) -> rusqlite::Result<Vec<Workflow>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM workflows ORDER BY name, id"
    ))?;
    let rows = stmt.query_map([], workflow)?;
    let mut out = Vec::new();
    for row in rows {
        match row? {
            Ok(w) => out.push(w),
            Err(e) => tracing::warn!(error = %format!("{e:#}"), "a workflow cannot be read"),
        }
    }
    Ok(out)
}

/// Saves [w], new or changed, at [now]. A workflow made or turned on starts
/// from the events after now.
pub fn save(conn: &Connection, w: &Workflow, now: i64) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO workflows (id, name, enabled, triggers_json, conditions_json, steps_json,
                                settings_json, seeded, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, enabled = excluded.enabled,
            triggers_json = excluded.triggers_json, conditions_json = excluded.conditions_json,
            steps_json = excluded.steps_json, settings_json = excluded.settings_json,
            seeded = excluded.seeded, updated_at = excluded.updated_at",
        params![
            w.id,
            w.name,
            w.enabled,
            serde_json::to_string(&w.triggers)?,
            serde_json::to_string(&w.conditions)?,
            serde_json::to_string(&w.steps)?,
            serde_json::to_string(&w.settings)?,
            w.seeded,
            now,
        ],
    )?;
    engine::keep_cursor(conn, w)?;
    Ok(())
}

/// Workflow [id]; `None` when there is none, or it cannot be read.
pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<Workflow>> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM workflows WHERE id = ?1"),
            [id],
            workflow,
        )
        .optional()?
        .and_then(Result::ok))
}

/// Deletes workflow [id], its runs and its cursor; `false` when there was none.
pub fn delete(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    conn.execute("DELETE FROM workflow_runs WHERE workflow_id = ?1", [id])?;
    crate::events::drop_cursor(conn, &consumer(id))?;
    Ok(conn.execute("DELETE FROM workflows WHERE id = ?1", [id])? > 0)
}

/// The seeded workflows made at start, from the config: upkeep (FX rates,
/// Housekeeping, Due tasks) and the watched folders (Import statements,
/// Mirror notes) and matching (Match a read receipt, Match after an
/// import, Nightly matching). One already there is left as it is.
pub fn seed(conn: &Connection, config: &crate::config::Config, now: i64) -> anyhow::Result<()> {
    upkeep::seed(conn, config, now)?;
    files::seed(conn, config, now)?;
    matching::seed(conn, now)
}
