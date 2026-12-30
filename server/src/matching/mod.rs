//! Receipt matching: what a receipt is the proof of, and what it teaches.
//!
//! The server does all of it; the phone only sends receipts and the desktop
//! shows and edits the results. See `context/receipts/matching.md`.
//!
//! - [`stores`]: the receipt's store (tax number, learned names, brand).
//! - [`transactions`]: the statement transaction the receipt paid for.
//! - [`products`]: each line's ingredient, and the price it records.
//! - [`catalog`]: the product each line is, food or not, and where its values came from.
//! - [`assist`]: on demand, the model's proposals for what the rules left.
//! - [`correct`]: the user fixes the reading, and what came of it follows.
//! - [`effects`]: every change a receipt made, so each can be undone.
//!
//! Every decision records who made it: `auto` (a rule), `ai` (an accepted
//! proposal) or `manual`. A rule never overrides `manual` or `ai`, and an undo
//! is remembered so the rule does not make the same decision again.

pub mod assist;
pub mod catalog;
pub mod correct;
pub mod effects;
pub mod model_match;
pub mod off_lookup;
pub mod products;
pub mod stores;
pub mod sweep;
pub mod text;
pub mod transactions;

use rusqlite::{Connection, OptionalExtension, params};

use crate::receipt_ocr::ParsedReceipt;

pub const AUTO: &str = "auto";
pub const AI: &str = "ai";
pub const MANUAL: &str = "manual";

/// The receipt's reading, if it was read and the reading parses.
pub fn reading(conn: &Connection, receipt_id: &str) -> rusqlite::Result<Option<ParsedReceipt>> {
    let json: Option<String> = conn
        .query_row(
            "SELECT parsed_json FROM receipts WHERE id = ?1 AND deleted_at IS NULL AND parsed = 1",
            params![receipt_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    Ok(json.and_then(|j| serde_json::from_str(&j).ok()))
}

/// True when the user confirmed the receipt (`handlers::receipt_confirm`).
pub fn is_confirmed(conn: &Connection, receipt_id: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM receipts WHERE id = ?1 AND confirmed_at IS NOT NULL AND deleted_at IS NULL)",
        params![receipt_id],
        |r| r.get(0),
    )
}

/// What one matching pass decided, for the caller to report.
#[derive(Debug, Default, Clone, serde::Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Pass {
    pub receipt_id: String,
    pub store_id: Option<String>,
    pub transaction_id: Option<String>,
    pub priced_lines: usize,
}

/// Runs every rule over one receipt: store, then transaction, then lines.
/// Runs in the caller's transaction. A receipt with no reading is skipped.
pub fn run(conn: &Connection, receipt_id: &str, now: i64) -> anyhow::Result<Pass> {
    let pass = rules(conn, receipt_id, now)?;
    conn.execute(
        "UPDATE receipts SET match_error = NULL WHERE id = ?1 AND match_error IS NOT NULL",
        [receipt_id],
    )?;
    Ok(pass)
}

fn rules(conn: &Connection, receipt_id: &str, now: i64) -> anyhow::Result<Pass> {
    let Some(reading) = reading(conn, receipt_id)? else {
        return Ok(Pass {
            receipt_id: receipt_id.to_string(),
            ..Default::default()
        });
    };
    if is_confirmed(conn, receipt_id)? {
        // Locked, except that a later statement may bring its transaction.
        return Ok(Pass {
            receipt_id: receipt_id.to_string(),
            store_id: stores::current(conn, receipt_id)?.and_then(|(store, _)| store),
            transaction_id: transactions::resolve(conn, receipt_id, &reading, now)?,
            priced_lines: 0,
        });
    }
    let store_id = stores::resolve(conn, receipt_id, &reading, now)?;
    let transaction_id = transactions::resolve(conn, receipt_id, &reading, now)?;
    let priced_lines = products::resolve(conn, receipt_id, &reading, now)?;
    Ok(Pass {
        receipt_id: receipt_id.to_string(),
        store_id,
        transaction_id,
        priced_lines,
    })
}

/// [`run`] under a savepoint; what the parse job calls once a reading lands.
/// A savepoint, not a transaction: the parse job calls it inside its own
/// transaction, and a failed match must undo only its own writes. Why it failed is kept
/// (`receipts.match_error`, an issue of the receipt) until matching works.
pub fn after_parse(conn: &Connection, receipt_id: &str, now: i64) -> anyhow::Result<Pass> {
    conn.execute_batch("SAVEPOINT after_parse")?;
    match run(conn, receipt_id, now) {
        Ok(pass) => {
            conn.execute_batch("RELEASE after_parse")?;
            Ok(pass)
        }
        Err(e) => {
            conn.execute_batch("ROLLBACK TO after_parse; RELEASE after_parse")?;
            conn.execute(
                "UPDATE receipts SET match_error = ?2 WHERE id = ?1",
                rusqlite::params![receipt_id, format!("{e:#}")],
            )?;
            Err(e)
        }
    }
}

/// Every live receipt with a reading, matched again: the backfill, and what a
/// statement import calls for the transactions it booked. Idempotent. One
/// that fails keeps why ([after_parse]) and does not stop the others.
pub fn run_all(conn: &Connection, now: i64) -> anyhow::Result<Vec<Pass>> {
    let tx = conn.unchecked_transaction()?;
    let ids: Vec<String> = {
        let mut stmt = tx.prepare(
            "SELECT id FROM receipts WHERE deleted_at IS NULL AND parsed = 1 ORDER BY created_at",
        )?;
        stmt.query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?
    };
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        match after_parse(&tx, &id, now) {
            Ok(pass) => out.push(pass),
            Err(e) => tracing::warn!(id = %id, error = %e, "receipt not matched"),
        }
    }
    tx.commit()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One receipt that cannot be matched keeps why and does not stop the rest.
    #[test]
    fn one_failure_does_not_stop_the_others() {
        let conn = crate::db::init_memory().unwrap().get().unwrap();
        let reading =
            r#"{"merchant":"Lidl","date":"2026-11-01","total":1.5,"currency":"EUR","items":[]}"#;
        for id in ["bad", "good"] {
            conn.execute(
                "INSERT INTO receipts (id, local_path, upload_status, parsed, parsed_json, match_error, created_at, updated_at)
                 VALUES (?1, '', 2, 1, ?2, 'from before', 1, 1)",
                rusqlite::params![id, reading],
            )
            .unwrap();
        }
        // Clearing the old error is refused for one of them.
        conn.execute_batch(
            "CREATE TRIGGER stuck BEFORE UPDATE OF match_error ON receipts
              WHEN OLD.id = 'bad' AND NEW.match_error IS NULL
              BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
        let passes = run_all(&conn, 2).unwrap();
        assert_eq!(passes.len(), 1);
        let error = |id: &str| -> Option<String> {
            conn.query_row(
                "SELECT match_error FROM receipts WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert!(error("bad").unwrap().contains("boom"));
        assert_eq!(error("good"), None);
    }

    /// The parse job matches inside its own transaction; matching must not
    /// try to open a second one.
    #[test]
    fn after_parse_runs_inside_the_callers_transaction() {
        let conn = crate::db::init_memory().unwrap().get().unwrap();
        conn.execute(
            "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('lidl', 'lidl', 1, 1)",
            [],
        )
        .unwrap();
        let reading = crate::receipt_ocr::ParsedReceipt {
            merchant: "LIDL".into(),
            brand: Some("Lidl".into()),
            total: 10.0,
            currency: "EUR".into(),
            ..Default::default()
        };
        conn.execute(
            "INSERT INTO receipts (id, local_path, parsed, parsed_json, created_at, updated_at) VALUES ('r1', '', 1, ?1, 1, 1)",
            [serde_json::to_string(&reading).unwrap()],
        )
        .unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        let pass = after_parse(&tx, "r1", 5).unwrap();
        tx.commit().unwrap();
        assert_eq!(pass.store_id.as_deref(), Some("lidl"));
    }
}
