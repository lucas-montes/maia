//! The dashboard's counts, and the work waiting for the user.

use rusqlite::Connection;
use serde::Serialize;

use crate::rows::column_exists;

#[derive(Clone, Debug, Serialize)]
pub struct Counts {
    pub tasks: i64,
    pub goals: i64,
    pub receipts: i64,
    pub notes: i64,
    pub urls: i64,
    pub waiting: Waiting,
}

/// What only the user can move along.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    /// Read, and not confirmed yet.
    pub receipts_to_check: i64,
    /// No model could read them, or the upload failed.
    pub receipts_failed: i64,
    /// With entries to import, or that could not be parsed.
    pub statements: i64,
    /// Open suggestions ([`crate::suggestions::open`]).
    pub suggestions: i64,
}

/// How many live rows each table has. A table that cannot be counted counts
/// as zero, so one missing table does not blank the whole dashboard.
pub fn counts(conn: &Connection) -> Counts {
    let count = |table: &str| -> i64 {
        conn.query_row(
            &format!("SELECT COUNT(*) FROM {table} WHERE deleted_at IS NULL"),
            [],
            |r| r.get(0),
        )
        .unwrap_or(0)
    };
    Counts {
        tasks: count("tasks"),
        goals: count("goals"),
        receipts: count("receipts"),
        notes: count("notes"),
        urls: count("urls"),
        waiting: waiting(conn),
    }
}

/// The same rules as the desktop's lists: `receiptRow` in
/// `lib/receiptProgress.ts` and "Awaiting approval" on the Statements page.
pub fn waiting(conn: &Connection) -> Waiting {
    let count = |sql: String| -> i64 { conn.query_row(&sql, [], |r| r.get(0)).unwrap_or(0) };
    let open = if column_exists(conn, "receipts", "confirmed_at") {
        "confirmed_at IS NULL"
    } else {
        "1"
    };
    // Status 4 is in the server's hands, whatever an earlier reading left.
    let receipts = format!(
        "SELECT COUNT(*) FROM receipts WHERE deleted_at IS NULL AND upload_status <> 4 AND {open}"
    );
    Waiting {
        receipts_to_check: count(format!("{receipts} AND parsed = 1")),
        receipts_failed: count(format!("{receipts} AND parsed = 0 AND (upload_status = 3 OR COALESCE(parse_error, '') <> '')")),
        statements: count(
            "SELECT COUNT(*) FROM bank_statements WHERE deleted_at IS NULL AND status IN ('staged', 'partial', 'error')".into(),
        ),
        suggestions: crate::suggestions::open(conn).map(|o| o.total).unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_counts_only_what_needs_the_user() {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        // id, upload_status, parsed, parse_error, confirmed_at, deleted_at
        for (id, status, parsed, error, confirmed, deleted) in [
            ("read", 2, 1, None, None, None),
            ("read-too", 2, 1, None, None, None),
            ("confirmed", 2, 1, None, Some(5), None),
            ("deleted", 2, 1, None, None, Some(5)),
            ("being-read-again", 4, 1, Some("old"), None, None),
            ("unreadable", 2, 0, Some("no total"), None, None),
            ("upload-failed", 3, 0, None, None, None),
            ("not-read-yet", 2, 0, None, None, None),
        ] {
            conn.execute(
                "INSERT INTO receipts (id, local_path, upload_status, parsed, parse_error, confirmed_at, deleted_at, created_at, updated_at)
                 VALUES (?1, '', ?2, ?3, ?4, ?5, ?6, 1, 1)",
                rusqlite::params![id, status, parsed, error, confirmed, deleted],
            )
            .unwrap();
        }
        for (i, status) in ["staged", "partial", "error", "imported", "ignored"]
            .iter()
            .enumerate()
        {
            conn.execute(
                "INSERT INTO bank_statements (id, source, institution, account_name, currency_code, source_hash, source_key, status, created_at)
                 VALUES (?1, 'x', 'x', 'x', 'EUR', ?1, ?1, ?2, 1)",
                rusqlite::params![format!("s{i}"), status],
            )
            .unwrap();
        }
        assert_eq!(
            waiting(&conn),
            Waiting {
                receipts_to_check: 2,
                receipts_failed: 2,
                statements: 3,
                suggestions: 0,
            }
        );
    }
}
