//! The dashboard's counts.

use rusqlite::Connection;
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Counts {
    pub tasks: i64,
    pub goals: i64,
    pub receipts: i64,
    pub notes: i64,
    pub urls: i64,
}

/// How many live rows each table has. A table that cannot be counted counts
/// as zero, so one missing table does not blank the whole dashboard.
pub fn counts(conn: &Connection) -> Counts {
    let count = |table: &str| -> i64 {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table} WHERE deleted_at IS NULL"), [], |r| r.get(0))
            .unwrap_or(0)
    };
    Counts {
        tasks: count("tasks"),
        goals: count("goals"),
        receipts: count("receipts"),
        notes: count("notes"),
        urls: count("urls"),
    }
}
