//! Notes.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// A note, as the `notes` table actually stores it.
///
/// The body is a column rather than a file on disk, so there is no path and no
/// separate read to fail.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub content: String,
    pub created_at: String,
    pub updated_at: String,
}

/// The live notes, most recently edited first.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, title, body, created_at, updated_at FROM notes \
         WHERE deleted_at IS NULL ORDER BY updated_at DESC LIMIT 500",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "title": r.get::<_, String>(1)?,
                "body": r.get::<_, String>(2)?,
                "createdAt": r.get::<_, i64>(3)?,
                "updatedAt": r.get::<_, i64>(4)?,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<Note>> {
    conn.query_row(
        "SELECT id, title, body, created_at, updated_at FROM notes WHERE id = ?1",
        params![id],
        |row| {
            Ok(Note {
                id: row.get(0)?,
                title: row.get::<_, String>(1).unwrap_or_default(),
                content: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                created_at: row.get::<_, i64>(3).map(|ms| ms.to_string()).unwrap_or_default(),
                updated_at: row.get::<_, i64>(4).map(|ms| ms.to_string()).unwrap_or_default(),
            })
        },
    )
    .optional()
}
