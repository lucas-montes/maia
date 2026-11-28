//! Saved urls (bookmarks).

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

/// The live urls, unread first, then newest.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, title, url, source, tags, is_new, created_at, updated_at FROM urls \
         WHERE deleted_at IS NULL ORDER BY is_new DESC, created_at DESC LIMIT 500",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "title": r.get::<_, Option<String>>(1)?,
                "url": r.get::<_, String>(2)?,
                "source": r.get::<_, Option<String>>(3)?,
                "tags": r.get::<_, Option<String>>(4)?,
                "is_new": r.get::<_, i64>(5)? != 0,
                "created_at": r.get::<_, i64>(6)?,
                "updated_at": r.get::<_, i64>(7)?,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// A url in the shape `POST /urls` expects.
pub fn for_push(conn: &Connection, id: &str) -> rusqlite::Result<Option<Value>> {
    conn.query_row(
        "SELECT id, title, url, source, tags, is_new, created_at FROM urls WHERE id=?1 AND deleted_at IS NULL",
        params![id],
        |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "title": r.get::<_, Option<String>>(1)?,
                "url": r.get::<_, String>(2)?,
                "source": r.get::<_, Option<String>>(3)?,
                "tags": r.get::<_, Option<String>>(4)?.unwrap_or_else(|| "[]".to_string()),
                "isNew": r.get::<_, i64>(5)? != 0,
                "createdAt": r.get::<_, i64>(6)?,
            }))
        },
    )
    .optional()
}
