//! Workflows and their runs, as the server's workflow engine keeps them
//! (`workflows`, `workflow_runs`; the server's `src/workflows/`). Triggers,
//! conditions, steps and settings are handed on as the JSON they are stored
//! as; the server checks them when they are saved.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::rows::table_exists;

/// A page to read; 50 rows unless asked (1 to 500).
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Paging {
    pub page: Option<u32>,
    pub per_page: Option<u32>,
}

impl Paging {
    fn get(&self) -> (u32, u32) {
        (
            self.page.unwrap_or(1).max(1),
            self.per_page.unwrap_or(50).clamp(1, 500),
        )
    }
}

/// A page of rows.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
    pub rows: Vec<T>,
}

/// The seeded workflow that reads what is left in a daily window (v43).
pub const READ_WHAT_IS_LEFT: &str = "read-what-is-left";
/// The seeded workflow that reads receipts as they are uploaded.
pub const READ_NEW_RECEIPTS: &str = "read-new-receipts";

/// A run of a workflow.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: String,
    pub workflow_id: String,
    /// What started it: `manual`, `daily`, `every`, `event` or `workflow`.
    pub trigger: String,
    /// The `events` it handles, `eventFrom..=eventTo` (of its workflow's kinds).
    pub event_from: Option<i64>,
    pub event_to: Option<i64>,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    /// `running`, `done`, `failed` or `cancelled`.
    pub state: String,
    pub tries: u32,
    /// `{changed, events, steps: [{step, changed, summary}]}`.
    pub summary: Option<Value>,
    pub error: Option<String>,
}

/// A workflow, with its last run.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workflow {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub triggers: Value,
    pub conditions: Value,
    pub steps: Value,
    pub settings: Value,
    /// Made by the server: it can be turned off, not deleted.
    pub seeded: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_run: Option<Run>,
}

const RUN_COLUMNS: &str = "id, workflow_id, trigger, event_from, event_to, started_at, ended_at,
    state, tries, summary_json, error";

fn json(text: Option<String>) -> Option<Value> {
    text.and_then(|s| serde_json::from_str(&s).ok())
}

fn run(row: &Row<'_>) -> rusqlite::Result<Run> {
    Ok(Run {
        id: row.get(0)?,
        workflow_id: row.get(1)?,
        trigger: row.get(2)?,
        event_from: row.get(3)?,
        event_to: row.get(4)?,
        started_at: row.get(5)?,
        ended_at: row.get(6)?,
        state: row.get(7)?,
        tries: row.get(8)?,
        summary: json(row.get(9)?),
        error: row.get(10)?,
    })
}

fn last_run(conn: &Connection, workflow: &str) -> rusqlite::Result<Option<Run>> {
    conn.query_row(
        &format!(
            "SELECT {RUN_COLUMNS} FROM workflow_runs WHERE workflow_id = ?1
              ORDER BY started_at DESC, rowid DESC LIMIT 1"
        ),
        [workflow],
        run,
    )
    .optional()
}

const COLUMNS: &str = "id, name, enabled, triggers_json, conditions_json, steps_json,
    settings_json, seeded, created_at, updated_at";

fn workflow(conn: &Connection, row: &Row<'_>) -> rusqlite::Result<Workflow> {
    let id: String = row.get(0)?;
    let list = |i| -> rusqlite::Result<Value> {
        Ok(json(row.get(i)?).unwrap_or_else(|| Value::Array(Vec::new())))
    };
    Ok(Workflow {
        name: row.get(1)?,
        enabled: row.get(2)?,
        triggers: list(3)?,
        conditions: list(4)?,
        steps: list(5)?,
        settings: json(row.get(6)?).unwrap_or_else(|| Value::Object(Default::default())),
        seeded: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
        last_run: last_run(conn, &id)?,
        id,
    })
}

/// The workflows by name, a page of them.
pub fn list(conn: &Connection, paging: &Paging) -> rusqlite::Result<Page<Workflow>> {
    let (page, per_page) = paging.get();
    if !table_exists(conn, "workflows") {
        return Ok(Page {
            total: 0,
            page,
            per_page,
            rows: Vec::new(),
        });
    }
    let total = conn.query_row("SELECT count(*) FROM workflows", [], |r| r.get(0))?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM workflows ORDER BY name COLLATE NOCASE, id LIMIT ?1 OFFSET ?2"
    ))?;
    let rows = stmt
        .query_map(
            params![per_page, i64::from(page - 1) * i64::from(per_page)],
            |r| workflow(conn, r),
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Page {
        total,
        page,
        per_page,
        rows,
    })
}

/// Workflow [id]; `None` when there is none.
pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<Workflow>> {
    if !table_exists(conn, "workflows") {
        return Ok(None);
    }
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM workflows WHERE id = ?1"),
        [id],
        |r| workflow(conn, r),
    )
    .optional()
}

/// The runs of workflow [id], newest first, a page of them.
pub fn runs(conn: &Connection, id: &str, paging: &Paging) -> rusqlite::Result<Page<Run>> {
    let (page, per_page) = paging.get();
    if !table_exists(conn, "workflow_runs") {
        return Ok(Page {
            total: 0,
            page,
            per_page,
            rows: Vec::new(),
        });
    }
    let total = conn.query_row(
        "SELECT count(*) FROM workflow_runs WHERE workflow_id = ?1",
        [id],
        |r| r.get(0),
    )?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {RUN_COLUMNS} FROM workflow_runs WHERE workflow_id = ?1
          ORDER BY started_at DESC, rowid DESC LIMIT ?2 OFFSET ?3"
    ))?;
    let rows = stmt
        .query_map(
            params![id, per_page, i64::from(page - 1) * i64::from(per_page)],
            run,
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Page {
        total,
        page,
        per_page,
        rows,
    })
}

/// An event a run was given.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunEvent {
    pub seq: i64,
    pub id: String,
    pub at: i64,
    pub kind: String,
    pub subject_table: Option<String>,
    pub subject_id: Option<String>,
    /// The subject's name now, when it has one.
    pub subject_label: Option<String>,
    pub data: Option<Value>,
}

/// One run, its workflow and what it was given.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunDetail {
    pub run: Run,
    pub workflow_name: String,
    /// Its workflow's `maxTries`, when set.
    pub max_tries: Option<u32>,
    /// The events of its workflow's kinds in `eventFrom..=eventTo`, oldest
    /// first; signals go after 30 days. At most 200.
    pub events: Vec<RunEvent>,
}

/// The event kinds [triggers] read: an `event` trigger's kinds, and
/// `workflow.finished` for a `workflow` trigger.
fn kinds(triggers: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in triggers.as_array().into_iter().flatten() {
        match t["kind"].as_str() {
            Some("event") => out.extend(
                t["kinds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|k| k.as_str().map(str::to_string)),
            ),
            Some("workflow") => out.push("workflow.finished".into()),
            _ => {}
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Run [id]; `None` when there is none.
pub fn run_detail(conn: &Connection, id: &str) -> rusqlite::Result<Option<RunDetail>> {
    if !table_exists(conn, "workflow_runs") {
        return Ok(None);
    }
    let Some(run) = conn
        .query_row(
            &format!("SELECT {RUN_COLUMNS} FROM workflow_runs WHERE id = ?1"),
            [id],
            run,
        )
        .optional()?
    else {
        return Ok(None);
    };
    let workflow = get(conn, &run.workflow_id)?;
    let (workflow_name, max_tries, kinds) = match &workflow {
        Some(w) => (
            w.name.clone(),
            w.settings["maxTries"].as_u64().map(|n| n as u32),
            kinds(&w.triggers),
        ),
        None => (String::new(), None, Vec::new()),
    };
    let mut events = Vec::new();
    if let (Some(from), Some(to)) = (run.event_from, run.event_to)
        && !kinds.is_empty()
        && table_exists(conn, "events")
    {
        let label = crate::history::label_sql("subject_table", "subject_id");
        let mut stmt = conn.prepare(&format!(
            "SELECT seq, id, at, kind, subject_table, subject_id, {label}, data_json FROM events
              WHERE seq BETWEEN ?1 AND ?2 AND kind IN (SELECT value FROM json_each(?3))
              ORDER BY seq LIMIT 200"
        ))?;
        let kinds = serde_json::to_string(&kinds).unwrap_or_default();
        events = stmt
            .query_map(params![from, to, kinds], |r| {
                Ok(RunEvent {
                    seq: r.get(0)?,
                    id: r.get(1)?,
                    at: r.get(2)?,
                    kind: r.get(3)?,
                    subject_table: r.get(4)?,
                    subject_id: r.get(5)?,
                    subject_label: r.get(6)?,
                    data: json(r.get(7)?),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
    }
    Ok(Some(RunDetail {
        run,
        workflow_name,
        max_tries,
        events,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn seeded() -> maia::db::DbPool {
        let pool = maia::db::init_memory().unwrap();
        pool.get()
            .unwrap()
            .execute_batch(
                r#"DELETE FROM workflows;
                   INSERT INTO workflows (id, name, enabled, triggers_json, steps_json, seeded, created_at, updated_at)
                   VALUES ('b', 'beta', 1, '[{"kind":"every","minutes":5}]', '[{"step":"x"}]', 1, 1, 2),
                          ('a', 'Alpha', 0, '[]', '[]', 0, 1, 1);
                   INSERT INTO workflow_runs (id, workflow_id, trigger, event_from, event_to, started_at, ended_at, state, tries, summary_json, error)
                   VALUES ('r1', 'b', 'every', NULL, NULL, 10, 11, 'done', 1, '{"changed":true}', NULL),
                          ('r2', 'b', 'manual', 3, 7, 20, 21, 'failed', 2, NULL, 'x: boom'),
                          ('r3', 'b', 'every', NULL, NULL, 30, NULL, 'running', 1, NULL, NULL);"#,
            )
            .unwrap();
        pool
    }

    #[test]
    fn the_workflows_by_name_with_their_last_run() {
        let pool = seeded();
        let conn = pool.get().unwrap();
        let page = list(&conn, &Paging::default()).unwrap();
        assert_eq!(page.total, 2);
        let names: Vec<&str> = page.rows.iter().map(|w| w.name.as_str()).collect();
        assert_eq!(names, ["Alpha", "beta"]);
        assert_eq!(page.rows[0].last_run, None);
        let b = &page.rows[1];
        assert_eq!(b.triggers, json!([{ "kind": "every", "minutes": 5 }]));
        assert!(b.seeded && b.enabled);
        assert_eq!(b.last_run.as_ref().unwrap().id, "r3");
        let second = list(
            &conn,
            &Paging {
                page: Some(2),
                per_page: Some(1),
            },
        )
        .unwrap();
        assert_eq!((second.total, second.rows[0].id.as_str()), (2, "b"));
        assert_eq!(get(&conn, "a").unwrap().unwrap().settings, json!({}));
        assert_eq!(get(&conn, "nope").unwrap(), None);
    }

    #[test]
    fn a_workflows_runs_newest_first_and_paged() {
        let pool = seeded();
        let conn = pool.get().unwrap();
        let page = runs(
            &conn,
            "b",
            &Paging {
                page: Some(1),
                per_page: Some(2),
            },
        )
        .unwrap();
        assert_eq!(page.total, 3);
        let ids: Vec<&str> = page.rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["r3", "r2"]);
        let failed = &page.rows[1];
        assert_eq!(
            (failed.event_from, failed.event_to, failed.tries),
            (Some(3), Some(7), 2)
        );
        assert_eq!(failed.error.as_deref(), Some("x: boom"));
        let last = runs(
            &conn,
            "b",
            &Paging {
                page: Some(2),
                per_page: Some(2),
            },
        )
        .unwrap();
        assert_eq!(last.rows[0].summary, Some(json!({ "changed": true })));
        assert_eq!(runs(&conn, "a", &Paging::default()).unwrap().total, 0);
    }

    #[test]
    fn a_run_with_the_events_of_its_kinds_it_was_given() {
        let pool = seeded();
        let conn = pool.get().unwrap();
        conn.execute_batch(
            r#"INSERT INTO workflows (id, name, triggers_json, settings_json, created_at, updated_at)
               VALUES ('m', 'Match', '[{"kind":"event","kinds":["receipt.read"]},{"kind":"workflow","workflow":"b"}]', '{"maxTries":5}', 1, 1);
               INSERT INTO stores (id, name, created_at, updated_at) VALUES ('s', 'Lidl', 1, 1);
               INSERT INTO receipts (id, local_path, store_id, created_at, updated_at) VALUES ('r', '', 's', 1, 1);
               INSERT INTO workflow_runs (id, workflow_id, trigger, event_from, event_to, started_at, state, tries)
               VALUES ('m1', 'm', 'event', 1, 3, 5, 'done', 1);"#,
        )
        .unwrap();
        for e in [
            maia::events::Event::signal("receipt.read").about("receipts", "r"),
            maia::events::Event::signal("statement.read"),
            maia::events::Event::signal("workflow.finished").data(json!({"workflow": "b"})),
            maia::events::Event::signal("receipt.read").about("receipts", "r"),
        ] {
            maia::events::publish(&conn, &e, 9).unwrap();
        }
        let d = run_detail(&conn, "m1").unwrap().unwrap();
        assert_eq!((d.workflow_name.as_str(), d.max_tries), ("Match", Some(5)));
        let kinds: Vec<(i64, &str)> = d.events.iter().map(|e| (e.seq, e.kind.as_str())).collect();
        assert_eq!(kinds, [(1, "receipt.read"), (3, "workflow.finished")]);
        assert_eq!(d.events[0].subject_label.as_deref(), Some("Lidl"));
        assert!(run_detail(&conn, "r1").unwrap().unwrap().events.is_empty());
        assert_eq!(run_detail(&conn, "nope").unwrap(), None);
    }
}
