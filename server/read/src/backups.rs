//! The phone's backups the server keeps (`phone_backups`, written by
//! `maia::phone_backups`), newest first, and how many it keeps.

use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};

const COLUMNS: &str = "id, received_at, file, bytes, tables, settings, error";

fn backup_json(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let tables: Option<String> = r.get(4)?;
    let tables: Option<serde_json::Map<String, Value>> =
        tables.and_then(|t| serde_json::from_str(&t).ok());
    let rows: Option<u64> = tables
        .as_ref()
        .map(|t| t.values().filter_map(Value::as_u64).sum());
    Ok(json!({
        "id": r.get::<_, String>(0)?,
        "receivedAt": r.get::<_, i64>(1)?,
        "file": r.get::<_, String>(2)?,
        "bytes": r.get::<_, i64>(3)?,
        "tables": tables,
        "rows": rows,
        "settings": r.get::<_, Option<i64>>(5)?,
        "error": r.get::<_, Option<String>>(6)?,
    }))
}

/// Every kept backup, newest first, with rows per table and in all.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM phone_backups ORDER BY received_at DESC, id DESC"
    ))?;
    stmt.query_map([], backup_json)?.collect()
}

/// One backup.
pub fn one(conn: &Connection, id: &str) -> rusqlite::Result<Option<Value>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM phone_backups WHERE id = ?1"),
        [id],
        backup_json,
    )
    .optional()
}

/// How many backups the server keeps (`app_settings.phone_backup_keep`,
/// default 30).
pub fn keep(conn: &Connection) -> rusqlite::Result<i64> {
    Ok(conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = 'phone_backup_keep'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|v| v.parse().ok())
        .unwrap_or(30))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_newest_first_with_totals() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE phone_backups (id TEXT PRIMARY KEY, received_at INTEGER NOT NULL,
                file TEXT NOT NULL, bytes INTEGER NOT NULL, tables TEXT, settings INTEGER, error TEXT);
             CREATE TABLE app_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO phone_backups VALUES
                ('a', 1, '/b/a.json.gz', 10, '{\"tasks\":2,\"tags\":3}', 4, NULL),
                ('b', 2, '/b/b.json.gz', 5, NULL, NULL, 'Not JSON');",
        )
        .unwrap();
        let rows = list(&conn).unwrap();
        assert_eq!(rows[0]["id"], "b");
        assert_eq!(rows[0]["rows"], Value::Null);
        assert_eq!(rows[1]["rows"], 5);
        assert_eq!(rows[1]["tables"]["tags"], 3);
        assert_eq!(one(&conn, "a").unwrap().unwrap()["settings"], 4);
        assert!(one(&conn, "z").unwrap().is_none());
        assert_eq!(keep(&conn).unwrap(), 30);
        conn.execute(
            "INSERT INTO app_settings VALUES ('phone_backup_keep', '7')",
            [],
        )
        .unwrap();
        assert_eq!(keep(&conn).unwrap(), 7);
    }
}
