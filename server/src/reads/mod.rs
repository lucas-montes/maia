//! Where reading each document stands, and the only way it moves: through
//! [`machine::transition`], stored in `document_reads`.
//!
//! Receipts and statement PDFs share the machine. Their drivers
//! (`handlers::receipt_ocr`, `statements::firstrade_pdf`,
//! `handlers::statement_readings`) do the reading and the applying, and call
//! [`apply`] for every move, so a move the machine refuses is refused
//! everywhere the same way.
//!
//! A document read before the machine existed has no row; [`load_receipt`]
//! and [`load_statement`] infer one from what it has.

pub mod failure;
pub mod machine;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

pub use failure::ReadFailure;
pub use machine::{Effect, Event, Kind, Refused, State};

/// One document's row.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub state: State,
    /// The reading row it is staged or matched from; `corrected` or `merged`
    /// when the user made it.
    pub current_reading_id: Option<String>,
    /// A statement's current reading (`PdfExtract`); unused for receipts.
    #[serde(skip)]
    pub current_json: Option<String>,
    /// Fingerprint of what the model was given for the current reading.
    #[serde(skip)]
    pub reader: Option<String>,
    /// The strategy reading it (`ai_strategies` id), kept after the read.
    pub strategy_id: Option<String>,
    /// The positions of the strategy's steps done in this read, so a
    /// restart carries on.
    pub steps_done: Vec<usize>,
    /// Why the last read gave nothing; `None` once one answered.
    pub last_failure: Option<ReadFailure>,
    pub updated_at: i64,
}

#[derive(Debug)]
pub enum MoveError {
    Refused(Refused),
    Db(anyhow::Error),
}

impl std::fmt::Display for MoveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MoveError::Refused(r) => write!(f, "{r}"),
            MoveError::Db(e) => write!(f, "{e:#}"),
        }
    }
}

impl std::error::Error for MoveError {}

impl From<rusqlite::Error> for MoveError {
    fn from(e: rusqlite::Error) -> Self {
        MoveError::Db(e.into())
    }
}

pub fn load(conn: &Connection, kind: Kind, key: &str) -> rusqlite::Result<Option<Record>> {
    conn.query_row(
        "SELECT state, current_reading_id, current_json, reader, strategy_id, steps_done, last_failure, updated_at
           FROM document_reads WHERE kind = ?1 AND key = ?2",
        params![kind.as_str(), key],
        |r| {
            Ok(Record {
                state: State::parse(&r.get::<_, String>(0)?).unwrap_or(State::Failed),
                current_reading_id: r.get(1)?,
                current_json: r.get(2)?,
                reader: r.get(3)?,
                strategy_id: r.get(4)?,
                steps_done: r
                    .get::<_, Option<String>>(5)?
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default(),
                last_failure: r
                    .get::<_, Option<String>>(6)?
                    .and_then(|s| serde_json::from_str(&s).ok()),
                updated_at: r.get(7)?,
            })
        },
    )
    .optional()
}

/// A failure as its column holds it.
fn stored(failure: &Option<ReadFailure>) -> Option<String> {
    failure.as_ref().and_then(|f| serde_json::to_string(f).ok())
}

fn save(conn: &Connection, kind: Kind, key: &str, record: &Record) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO document_reads
            (kind, key, state, current_reading_id, current_json, reader, strategy_id, steps_done, last_failure, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(kind, key) DO UPDATE SET
            state = excluded.state, current_reading_id = excluded.current_reading_id,
            current_json = excluded.current_json, reader = excluded.reader,
            strategy_id = excluded.strategy_id, steps_done = excluded.steps_done,
            last_failure = excluded.last_failure,
            updated_at = excluded.updated_at",
        params![
            kind.as_str(),
            key,
            record.state.as_str(),
            record.current_reading_id,
            record.current_json,
            record.reader,
            record.strategy_id,
            serde_json::to_string(&record.steps_done).unwrap_or_else(|_| "[]".into()),
            stored(&record.last_failure),
            record.updated_at
        ],
    )?;
    if kind == Kind::Receipt {
        conn.execute(
            "UPDATE receipts SET upload_status = ?1, parse_error = ?2, updated_at = ?3 WHERE id = ?4",
            params![machine::upload_status(record.state), record.last_failure.as_ref().map(|f| &f.summary), record.updated_at, key],
        )?;
    }
    Ok(())
}

/// Makes one move and stores it, with [record] (the row as loaded, or as
/// inferred) as where it starts. Returns the new row and what to do next.
pub fn apply(
    conn: &Connection,
    kind: Kind,
    key: &str,
    from: Option<Record>,
    event: Event,
    now: i64,
) -> Result<(Record, Vec<Effect>), MoveError> {
    let strategy = match &event {
        Event::Read { strategy } => Some(strategy.clone()),
        _ => None,
    };
    let finished = match &event {
        Event::Finished { current } => Some(*current),
        _ => None,
    };
    let (state, effects) =
        machine::transition(from.as_ref().map(|r| r.state), event).map_err(MoveError::Refused)?;
    let mut record = from.unwrap_or(Record {
        state,
        current_reading_id: None,
        current_json: None,
        reader: None,
        strategy_id: None,
        steps_done: Vec::new(),
        last_failure: None,
        updated_at: now,
    });
    record.state = state;
    record.updated_at = now;
    // A new read starts with no steps done and no error; a choice clears the
    // error too. Finishing keeps the one the driver put on [from].
    if let Some(strategy) = strategy {
        record.strategy_id = Some(strategy);
        record.steps_done.clear();
        record.last_failure = None;
    }
    if effects.contains(&Effect::Apply) {
        record.last_failure = None;
    }
    save(conn, kind, key, &record)?;
    // A reading ended: `receipt.read` or `statement.read`.
    if let Some(passes) = finished {
        let table = match kind {
            Kind::Receipt => "receipts",
            // A statement PDF has no row of its own: its key is its hash.
            Kind::Statement => "document_reads",
        };
        crate::events::publish(
            conn,
            &crate::events::Event::signal(&format!("{}.read", kind.as_str()))
                .about(table, key)
                .data(serde_json::json!({
                    "state": record.state,
                    "strategyId": record.strategy_id,
                    "passes": passes,
                })),
            now,
        )?;
    }
    Ok((record, effects))
}

/// Notes that the step at [position] of the strategy read the document.
pub fn step_done(
    conn: &Connection,
    kind: Kind,
    key: &str,
    position: usize,
) -> rusqlite::Result<()> {
    let Some(mut record) = load(conn, kind, key)? else {
        return Ok(());
    };
    if !record.steps_done.contains(&position) {
        record.steps_done.push(position);
        conn.execute(
            "UPDATE document_reads SET steps_done = ?3 WHERE kind = ?1 AND key = ?2",
            params![
                kind.as_str(),
                key,
                serde_json::to_string(&record.steps_done).unwrap_or_default()
            ],
        )?;
    }
    Ok(())
}

/// Keeps [failure] on a document at rest: something after its read failed.
pub fn note_failure(
    conn: &Connection,
    kind: Kind,
    key: &str,
    failure: ReadFailure,
    now: i64,
) -> rusqlite::Result<()> {
    let Some(mut record) = load(conn, kind, key)? else {
        return Ok(());
    };
    record.last_failure = Some(failure);
    record.updated_at = now;
    save(conn, kind, key, &record)
}

/// Records which reading is current. For a statement, [json] is the reading
/// and [reader] what the model was given.
pub fn set_current(
    conn: &Connection,
    kind: Kind,
    key: &str,
    reading_id: Option<&str>,
    json: Option<&str>,
    reader: Option<&str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE document_reads SET current_reading_id = ?3, current_json = COALESCE(?4, current_json),
                reader = COALESCE(?5, reader)
          WHERE kind = ?1 AND key = ?2",
        params![kind.as_str(), key, reading_id, json, reader],
    )?;
    Ok(())
}

/// The documents of [kind] a model was at work on, with their rows.
pub fn busy(conn: &Connection, kind: Kind) -> rusqlite::Result<Vec<(String, Record)>> {
    let mut stmt = conn.prepare(
        "SELECT key FROM document_reads WHERE kind = ?1 AND state IN ('queued', 'reading')",
    )?;
    let keys: Vec<String> = stmt
        .query_map([kind.as_str()], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    keys.into_iter()
        .filter_map(|key| {
            load(conn, kind, &key)
                .transpose()
                .map(|r| r.map(|r| (key, r)))
        })
        .collect()
}

/// A receipt's row, or the one its columns imply when it was read before
/// the machine existed: confirmed is locked, `parsing` is queued, an error
/// without a reading failed, a reading settled or needs review by
/// [passes]. `None` for a receipt never sent to be read.
pub fn load_receipt(
    conn: &Connection,
    id: &str,
    passes: impl Fn(&str) -> bool,
) -> rusqlite::Result<Option<Record>> {
    if let Some(record) = load(conn, Kind::Receipt, id)? {
        return Ok(Some(record));
    }
    let row: Option<(i64, Option<String>, Option<String>, bool, bool)> = conn
        .query_row(
            "SELECT upload_status, parsed_json, parse_error, confirmed_at IS NOT NULL, model_json IS NOT NULL
               FROM receipts WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((status, json, error, confirmed, corrected)) = row else {
        return Ok(None);
    };
    let state = match (&json, status) {
        (_, _) if confirmed && json.is_some() => State::Locked,
        (_, 4) => State::Queued,
        (None, 3) => State::Failed,
        (Some(text), _) => {
            if passes(text) {
                State::Settled
            } else {
                State::NeedsReview
            }
        }
        (None, _) => return Ok(None),
    };
    let latest: Option<String> = conn
        .query_row(
            "SELECT id FROM receipt_readings WHERE receipt_id = ?1 AND outcome = 'ok' ORDER BY created_at DESC LIMIT 1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(Some(Record {
        state,
        current_reading_id: if corrected {
            Some("corrected".into())
        } else {
            latest
        },
        current_json: None,
        reader: None,
        strategy_id: None,
        steps_done: Vec::new(),
        last_failure: error.map(|e| ReadFailure::from_text(&e, |_| None)),
        updated_at: 0,
    }))
}

/// A statement file's row, or, for one read before the machine existed, the
/// one its saved reading implies ([legacy]: the reading and its reader).
pub fn load_statement(
    conn: &Connection,
    source_hash: &str,
    legacy: impl FnOnce() -> Option<(String, String, bool)>,
) -> rusqlite::Result<Option<Record>> {
    if let Some(record) = load(conn, Kind::Statement, source_hash)? {
        return Ok(Some(record));
    }
    Ok(legacy().map(|(json, reader, passes)| Record {
        state: if passes {
            State::Settled
        } else {
            State::NeedsReview
        },
        current_reading_id: serde_json::from_str::<serde_json::Value>(&json)
            .ok()
            .and_then(|v| v.get("reading_id")?.as_str().map(str::to_string)),
        current_json: Some(json),
        reader: Some(reader),
        strategy_id: None,
        steps_done: Vec::new(),
        last_failure: None,
        updated_at: 0,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&conn).unwrap();
        conn
    }

    fn read() -> Event {
        Event::Read {
            strategy: "s".into(),
        }
    }

    #[test]
    fn a_move_is_stored_and_a_refused_one_changes_nothing() {
        let conn = conn();
        let (record, effects) = apply(&conn, Kind::Statement, "h", None, read(), 1).unwrap();
        assert_eq!((record.state, effects), (State::Queued, vec![Effect::Read]));
        assert_eq!(record.strategy_id.as_deref(), Some("s"));
        step_done(&conn, Kind::Statement, "h", 2).unwrap();
        step_done(&conn, Kind::Statement, "h", 2).unwrap();
        let stored = load(&conn, Kind::Statement, "h").unwrap().unwrap();
        assert_eq!(
            (stored.state, &stored.steps_done),
            (State::Queued, &vec![2])
        );
        let refused = apply(
            &conn,
            Kind::Statement,
            "h",
            Some(stored.clone()),
            Event::Choose { passes: true },
            2,
        );
        assert!(matches!(refused, Err(MoveError::Refused(_))));
        assert_eq!(load(&conn, Kind::Statement, "h").unwrap().unwrap(), stored);
    }

    #[test]
    fn a_receipt_move_keeps_its_upload_status_and_error_in_step() {
        let conn = conn();
        conn.execute_batch(
            "INSERT INTO receipts (id, local_path, upload_status, parsed, created_at, updated_at) VALUES ('r', '', 2, 0, 1, 1);",
        )
        .unwrap();
        let status = || -> (i64, Option<String>) {
            conn.query_row(
                "SELECT upload_status, parse_error FROM receipts WHERE id = 'r'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        let (queued, _) = apply(&conn, Kind::Receipt, "r", None, read(), 2).unwrap();
        assert_eq!(status().0, 4);
        let (reading, _) = apply(&conn, Kind::Receipt, "r", Some(queued), Event::Start, 3).unwrap();
        let reading = Record {
            last_failure: Some(ReadFailure::no_strategy("nothing reads it")),
            ..reading
        };
        let (failed, _) = apply(
            &conn,
            Kind::Receipt,
            "r",
            Some(reading),
            Event::Finished { current: None },
            4,
        )
        .unwrap();
        assert_eq!(failed.state, State::Failed);
        assert_eq!(status(), (3, Some("nothing reads it".into())));
        step_done(&conn, Kind::Receipt, "r", 0).unwrap();
        let failed = load(&conn, Kind::Receipt, "r").unwrap().unwrap();
        assert_eq!(
            failed.last_failure.as_ref().map(|f| f.reason),
            Some(failure::Reason::NoStrategy)
        );
        let (again, _) = apply(&conn, Kind::Receipt, "r", Some(failed), read(), 5).unwrap();
        assert_eq!(
            (again.last_failure, again.steps_done, status()),
            (None, vec![], (4, None))
        );
    }

    #[test]
    fn a_receipt_from_before_the_machine_gets_the_state_its_columns_imply() {
        let conn = conn();
        conn.execute_batch(
            "INSERT INTO receipts (id, local_path, upload_status, parsed, parsed_json, parse_error, confirmed_at, model_json, created_at, updated_at) VALUES
               ('confirmed', '', 2, 1, '{}', NULL, 5, NULL, 1, 1),
               ('parsing', '', 4, 0, NULL, NULL, NULL, NULL, 1, 1),
               ('failed', '', 3, 0, NULL, 'boom', NULL, NULL, 1, 1),
               ('good', '', 2, 1, '{\"ok\":1}', NULL, NULL, '{}', 1, 1),
               ('poor', '', 2, 1, '{}', NULL, NULL, NULL, 1, 1),
               ('phone', '', 1, 0, NULL, NULL, NULL, NULL, 1, 1);",
        )
        .unwrap();
        let state = |id: &str| {
            load_receipt(&conn, id, |json| json.contains("ok"))
                .unwrap()
                .map(|r| r.state)
        };
        assert_eq!(state("confirmed"), Some(State::Locked));
        assert_eq!(state("parsing"), Some(State::Queued));
        assert_eq!(state("failed"), Some(State::Failed));
        assert_eq!(state("good"), Some(State::Settled));
        assert_eq!(state("poor"), Some(State::NeedsReview));
        assert_eq!(state("phone"), None);
        assert_eq!(
            load_receipt(&conn, "good", |_| true)
                .unwrap()
                .unwrap()
                .current_reading_id
                .as_deref(),
            Some("corrected")
        );
    }

    #[test]
    fn a_statement_from_before_the_machine_starts_from_its_saved_reading() {
        let conn = conn();
        let record = load_statement(&conn, "h", || {
            Some((r#"{"reading_id":"r1"}"#.into(), "abc".into(), false))
        })
        .unwrap()
        .unwrap();
        assert_eq!(record.state, State::NeedsReview);
        assert_eq!(record.current_reading_id.as_deref(), Some("r1"));
        assert!(load_statement(&conn, "none", || None).unwrap().is_none());
    }

    #[test]
    fn a_reading_that_ends_is_a_signal() {
        let conn = conn();
        let (record, _) = apply(&conn, Kind::Receipt, "r", None, read(), 1).unwrap();
        let (record, _) = apply(&conn, Kind::Receipt, "r", Some(record), Event::Start, 2).unwrap();
        assert_eq!(
            crate::events::last_seq(&conn).unwrap(),
            0,
            "only an end is one"
        );
        apply(
            &conn,
            Kind::Receipt,
            "r",
            Some(record),
            Event::Finished {
                current: Some(true),
            },
            3,
        )
        .unwrap();
        let events = crate::events::since(&conn, 0, &[], 10).unwrap();
        assert_eq!(events.len(), 1);
        let e = &events[0];
        assert_eq!(
            (e.kind.as_str(), e.class, e.subject_id.as_deref(), e.at),
            ("receipt.read", crate::events::Class::Signal, Some("r"), 3)
        );
        assert_eq!(e.data.as_ref().unwrap()["passes"], true);
    }
}
