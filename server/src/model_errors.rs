//! What went wrong with the models, kept for a while: every failed call,
//! every value the cleaning dropped or moved, every failed check, for
//! receipts, statements and matching. Kept `error_retention_days` (Settings,
//! default 30), then deleted with the failed attempts of `receipt_readings`
//! and `statement_readings`; readings that answered are kept, as each
//! document's history. context/receipts/reading.md.

use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::receipt_checks::{Check, Status};
use crate::receipt_normalize::Fix;
use crate::server::AppState;

/// `ai_settings` key of the retention, in days.
pub const RETENTION_KEY: &str = "error_retention_days";
pub const DEFAULT_RETENTION_DAYS: i64 = 30;
/// The longest a person can ask to keep them.
pub const MAX_RETENTION_DAYS: i64 = 365;
const DAY_MS: i64 = 24 * 3600 * 1000;

/// What a row is about.
pub struct Origin<'a> {
    /// A pipeline key (`maia_read::config::Task::key`).
    pub task: &'a str,
    /// `receipt:<id>`, `statement:<source>`.
    pub source: &'a str,
}

fn insert(
    conn: &Connection,
    origin: &Origin<'_>,
    model_id: &str,
    kind: &str,
    field: Option<&str>,
    seen: Option<&str>,
    detail: &str,
    reading_id: Option<&str>,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO model_errors
            (id, created_at, task, model_id, kind, field, seen, detail, source, reading_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            uuid::Uuid::now_v7().to_string(),
            now,
            origin.task,
            model_id,
            kind,
            field,
            seen,
            detail,
            origin.source,
            reading_id,
        ],
    )?;
    Ok(())
}

/// One row per failed call (`kind` the `ai::Failure`).
pub fn log_attempts(
    conn: &Connection,
    origin: &Origin<'_>,
    attempts: &[ai::Attempt],
    now: i64,
) -> rusqlite::Result<()> {
    for a in attempts {
        insert(
            conn,
            origin,
            &a.model.id,
            a.failure.as_str(),
            None,
            None,
            &a.error,
            None,
            now,
        )?;
    }
    Ok(())
}

/// One row per value the cleaning dropped or moved (`kind` `cleaned`).
pub fn log_fixes(
    conn: &Connection,
    origin: &Origin<'_>,
    model_id: &str,
    reading_id: &str,
    fixes: &[Fix],
    now: i64,
) -> rusqlite::Result<()> {
    for f in fixes {
        insert(
            conn,
            origin,
            model_id,
            "cleaned",
            Some(&f.field),
            Some(f.seen.trim()),
            &f.done,
            Some(reading_id),
            now,
        )?;
    }
    Ok(())
}

/// One row per failed check of a reading (`kind` `check`, `field` its name).
pub fn log_checks(
    conn: &Connection,
    origin: &Origin<'_>,
    model_id: &str,
    reading_id: &str,
    checks: &[Check],
    now: i64,
) -> rusqlite::Result<()> {
    for c in checks.iter().filter(|c| c.status == Status::Failed) {
        insert(
            conn,
            origin,
            model_id,
            "check",
            Some(&c.name),
            None,
            &c.detail,
            Some(reading_id),
            now,
        )?;
    }
    Ok(())
}

/// One row per problem a reading's checks wrote as text (a statement's), as
/// `kind` `check` with no field.
pub fn log_notes(
    conn: &Connection,
    origin: &Origin<'_>,
    model_id: &str,
    reading_id: &str,
    notes: &[String],
    now: i64,
) -> rusqlite::Result<()> {
    for note in notes {
        insert(
            conn,
            origin,
            model_id,
            "check",
            None,
            None,
            note,
            Some(reading_id),
            now,
        )?;
    }
    Ok(())
}

/// How many days errors are kept.
pub fn retention_days(conn: &Connection) -> rusqlite::Result<i64> {
    Ok(conn
        .query_row(
            "SELECT value FROM ai_settings WHERE key = ?1",
            [RETENTION_KEY],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|v| v.parse().ok())
        .filter(|d| (1..=MAX_RETENTION_DAYS).contains(d))
        .unwrap_or(DEFAULT_RETENTION_DAYS))
}

/// Sets the retention; `false` when [days] is out of 1..=365.
pub fn set_retention_days(conn: &Connection, days: i64) -> rusqlite::Result<bool> {
    if !(1..=MAX_RETENTION_DAYS).contains(&days) {
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO ai_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![RETENTION_KEY, days.to_string()],
    )?;
    Ok(true)
}

/// What a prune deleted.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pruned {
    pub errors: usize,
    pub receipt_attempts: usize,
    pub statement_attempts: usize,
}

/// Deletes the errors and the failed attempts older than the retention.
pub fn prune(conn: &Connection, now: i64) -> rusqlite::Result<Pruned> {
    let before = now - retention_days(conn)? * DAY_MS;
    Ok(Pruned {
        errors: conn.execute("DELETE FROM model_errors WHERE created_at < ?1", [before])?,
        receipt_attempts: conn.execute(
            "DELETE FROM receipt_readings WHERE outcome != 'ok' AND created_at < ?1",
            [before],
        )?,
        statement_attempts: conn.execute(
            "DELETE FROM statement_readings WHERE outcome != 'ok' AND created_at < ?1",
            [before],
        )?,
    })
}

/// Prunes once at start, then every day.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(24 * 3600));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            let pruned = state
                .db
                .get()
                .map_err(anyhow::Error::from)
                .and_then(|conn| Ok(prune(&conn, crate::db::server_time_ms())?));
            match pruned {
                Ok(p) => tracing::info!(?p, "model errors pruned"),
                Err(e) => tracing::warn!(error = %e, "model errors not pruned"),
            }
        }
    });
}

/// One row, as the API returns it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: String,
    pub created_at: i64,
    pub task: String,
    pub model_id: String,
    pub kind: String,
    pub field: Option<String>,
    pub seen: Option<String>,
    pub detail: String,
    pub source: Option<String>,
    pub reading_id: Option<String>,
}

/// What to list; each `None` is any.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Filter {
    pub model: Option<String>,
    pub task: Option<String>,
    pub kind: Option<String>,
    pub field: Option<String>,
    pub page: Option<u32>,
    pub per_page: Option<u32>,
}

/// A page of rows, newest first, and the counts of the whole window.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
    pub rows: Vec<Row>,
    /// Over every row kept, whatever the filter: calls that failed, checks
    /// that failed, values the cleaning changed.
    pub failed_calls: i64,
    pub failed_checks: i64,
    pub cleaned: i64,
    pub retention_days: i64,
}

pub fn list(conn: &Connection, filter: &Filter) -> rusqlite::Result<Page> {
    let per_page = filter.per_page.unwrap_or(50).clamp(1, 500);
    let page = filter.page.unwrap_or(1).max(1);
    let wheres = "(?1 IS NULL OR model_id = ?1) AND (?2 IS NULL OR task = ?2)
              AND (?3 IS NULL OR kind = ?3) AND (?4 IS NULL OR field = ?4)";
    let args = params![filter.model, filter.task, filter.kind, filter.field];
    let total = conn.query_row(
        &format!("SELECT count(*) FROM model_errors WHERE {wheres}"),
        args,
        |r| r.get(0),
    )?;
    let mut stmt = conn.prepare(&format!(
        "SELECT id, created_at, task, model_id, kind, field, seen, detail, source, reading_id
           FROM model_errors WHERE {wheres}
          ORDER BY created_at DESC, id DESC LIMIT ?5 OFFSET ?6"
    ))?;
    let rows = stmt
        .query_map(
            params![
                filter.model,
                filter.task,
                filter.kind,
                filter.field,
                per_page,
                (page - 1) as i64 * per_page as i64
            ],
            |r| {
                Ok(Row {
                    id: r.get(0)?,
                    created_at: r.get(1)?,
                    task: r.get(2)?,
                    model_id: r.get(3)?,
                    kind: r.get(4)?,
                    field: r.get(5)?,
                    seen: r.get(6)?,
                    detail: r.get(7)?,
                    source: r.get(8)?,
                    reading_id: r.get(9)?,
                })
            },
        )?
        .collect::<Result<_, _>>()?;
    let (failed_checks, cleaned, failed_calls) = conn.query_row(
        "SELECT count(*) FILTER (WHERE kind = 'check'), count(*) FILTER (WHERE kind = 'cleaned'),
                count(*) FILTER (WHERE kind NOT IN ('check', 'cleaned'))
           FROM model_errors",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    Ok(Page {
        total,
        page,
        per_page,
        rows,
        failed_calls,
        failed_checks,
        cleaned,
        retention_days: retention_days(conn)?,
    })
}

/// What a model did within the retention window, over receipts and
/// statements: the models screen's figures.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Figures {
    /// Every call recorded (`receipt_readings`, `statement_readings`).
    pub calls: i64,
    /// Calls that gave a usable reading.
    pub ok: i64,
    /// Usable readings with at least one failed check.
    pub with_failed_checks: i64,
    /// Usable readings the cleaning had to change.
    pub cleaned: i64,
    /// Average time of a usable reading; `None` without one.
    pub average_ms: Option<i64>,
}

/// [Figures] per model id since the retention window began. The merged
/// readings are no model's.
pub fn figures(
    conn: &Connection,
    now: i64,
) -> rusqlite::Result<std::collections::BTreeMap<String, Figures>> {
    let since = now - retention_days(conn)? * DAY_MS;
    let mut out: std::collections::BTreeMap<String, Figures> = Default::default();
    let mut stmt = conn.prepare(
        "SELECT model_id, count(*), count(*) FILTER (WHERE outcome = 'ok'),
                sum(duration_ms) FILTER (WHERE outcome = 'ok')
           FROM (SELECT model_id, outcome, duration_ms, created_at FROM receipt_readings
                  WHERE model_id != ?2
                 UNION ALL
                 SELECT model_id, outcome, duration_ms, created_at FROM statement_readings)
          WHERE created_at >= ?1
          GROUP BY model_id",
    )?;
    let rows = stmt.query_map(params![since, crate::receipt_readings::MERGED], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, Option<i64>>(3)?,
        ))
    })?;
    for row in rows {
        let (model, calls, ok, ms) = row?;
        let f = out.entry(model).or_default();
        f.calls = calls;
        f.ok = ok;
        f.average_ms = ms.filter(|_| ok > 0).map(|ms| ms / ok);
    }
    let mut stmt = conn.prepare(
        "SELECT model_id, count(DISTINCT reading_id) FILTER (WHERE kind = 'check'),
                count(DISTINCT reading_id) FILTER (WHERE kind = 'cleaned')
           FROM model_errors
          WHERE created_at >= ?1 AND reading_id IS NOT NULL
          GROUP BY model_id",
    )?;
    let rows = stmt.query_map([since], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (model, checks, cleaned) = row?;
        let f = out.entry(model).or_default();
        f.with_failed_checks = checks;
        f.cleaned = cleaned;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_count_the_window_per_model() {
        let pool = crate::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        let now = 100 * DAY_MS;
        conn.execute(
            "INSERT INTO receipts (id, local_path, created_at) VALUES ('r1', '/tmp/r1.jpg', 0)",
            [],
        )
        .unwrap();
        for (id, model, outcome, ms, days) in [
            ("a1", "local", "ok", 1000, 1),
            ("a2", "local", "ok", 3000, 2),
            ("a3", "local", "timeout", 120_000, 2),
            ("a4", "local", "ok", 9000, 40),
            ("m1", "merged", "ok", 0, 1),
        ] {
            conn.execute(
                "INSERT INTO receipt_readings (id, receipt_id, run_id, position, cause, model_id,
                    provider, model, outcome, duration_ms, prompt_hash, schema_hash, image_bytes,
                    image_mime, created_at)
                 VALUES (?1, 'r1', ?1, 0, 'upload', ?2, 'openai', 'm', ?3, ?4, '', '', 0, '', ?5)",
                params![id, model, outcome, ms, now - days * DAY_MS],
            )
            .unwrap();
        }
        let failed = |name: &str| Check {
            name: name.into(),
            status: Status::Failed,
            detail: "wrong".into(),
        };
        // Two failed checks of one reading count it once.
        log_checks(
            &conn,
            &origin(),
            "local",
            "a1",
            &[failed("date"), failed("vat")],
            now,
        )
        .unwrap();
        log_checks(
            &conn,
            &origin(),
            "local",
            "a4",
            &[failed("date")],
            now - 40 * DAY_MS,
        )
        .unwrap();

        let figures = figures(&conn, now).unwrap();
        assert_eq!(
            figures.get("local"),
            Some(&Figures {
                calls: 3,
                ok: 2,
                with_failed_checks: 1,
                cleaned: 0,
                average_ms: Some(2000),
            })
        );
        assert!(
            !figures.contains_key("merged"),
            "a merge is no model's call"
        );
    }

    fn origin() -> Origin<'static> {
        Origin {
            task: "receipt_ocr",
            source: "receipt:r1",
        }
    }

    #[test]
    fn old_errors_and_failed_attempts_are_pruned_and_readings_kept() {
        let pool = crate::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        let now = 100 * DAY_MS;
        let fix = Fix {
            field: "website".into(),
            seen: "9 AVENUE DU QUESNOY".into(),
            done: "moved to the address".into(),
        };
        log_fixes(&conn, &origin(), "local", "x", &[fix], now - 31 * DAY_MS).unwrap();
        let check = Check {
            name: "date".into(),
            status: Status::Failed,
            detail: "is not a plausible date".into(),
        };
        log_checks(&conn, &origin(), "local", "x", &[check], now - DAY_MS).unwrap();
        conn.execute(
            "INSERT INTO receipts (id, local_path, created_at) VALUES ('r1', '/tmp/r1.jpg', 0)",
            [],
        )
        .unwrap();
        for (id, outcome, days) in [
            ("old-ok", "ok", 40),
            ("old-bad", "timeout", 40),
            ("new-bad", "timeout", 1),
        ] {
            conn.execute(
                "INSERT INTO receipt_readings (id, receipt_id, run_id, position, cause, model_id,
                    provider, model, outcome, duration_ms, prompt_hash, schema_hash, image_bytes,
                    image_mime, created_at)
                 VALUES (?1, 'r1', ?1, 0, 'upload', 'local', 'openai', 'm', ?2, 0, '', '', 0, '', ?3)",
                params![id, outcome, now - days * DAY_MS],
            )
            .unwrap();
        }

        assert_eq!(
            prune(&conn, now).unwrap(),
            Pruned {
                errors: 1,
                receipt_attempts: 1,
                statement_attempts: 0
            }
        );
        let left: Vec<String> = conn
            .prepare("SELECT id FROM receipt_readings ORDER BY id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(left, ["new-bad", "old-ok"], "an answer is kept however old");

        let page = list(&conn, &Filter::default()).unwrap();
        assert_eq!((page.total, page.failed_checks, page.cleaned), (1, 1, 0));
        assert_eq!(page.rows[0].field.as_deref(), Some("date"));

        assert!(set_retention_days(&conn, 60).unwrap());
        assert!(!set_retention_days(&conn, 0).unwrap());
        assert!(!set_retention_days(&conn, 366).unwrap());
        assert_eq!(retention_days(&conn).unwrap(), 60);
    }

    #[test]
    fn rows_are_filtered_and_paged() {
        let pool = crate::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        for i in 0..5 {
            let check = Check {
                name: if i % 2 == 0 { "date" } else { "vat" }.into(),
                status: Status::Failed,
                detail: format!("{i}"),
            };
            log_checks(&conn, &origin(), "local", "x", &[check], i).unwrap();
        }
        let page = list(
            &conn,
            &Filter {
                field: Some("date".into()),
                per_page: Some(2),
                page: Some(2),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(page.total, 3);
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].detail, "0", "newest first, second page");
        assert_eq!(page.failed_checks, 5, "the counts ignore the filter");
    }
}
