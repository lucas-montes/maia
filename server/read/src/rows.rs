//! Helpers for turning rows into JSON.

use rusqlite::{Connection, params};
use serde_json::Value;

/// Rows of a child table belonging to one parent, shaped for a push payload.
///
/// `parent_column` is the local column holding the parent's id and `parent_field`
/// is the name the payload uses for it, since the two need not match. The filter
/// matters: sending the whole table would attach every other row's pictures to
/// this ingredient.
pub(crate) fn sub_rows(
    conn: &Connection,
    table: &str,
    parent_column: &str,
    parent_id: &str,
    columns: &[&str],
    parent_field: &str,
) -> Vec<Value> {
    let selected = columns.join(", ");
    let sql =
        format!("SELECT {selected} FROM {table} WHERE {parent_column} = ?1 AND deleted_at IS NULL");
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return Vec::new();
    };
    let mapped = stmt.query_map(params![parent_id], |r| {
        let mut obj = serde_json::Map::new();
        for (i, name) in columns.iter().enumerate() {
            obj.insert((*name).to_string(), column_value(r, i));
        }
        obj.insert(
            parent_field.to_string(),
            Value::String(parent_id.to_string()),
        );
        Ok(Value::Object(obj))
    });
    match mapped {
        Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
        Err(_) => Vec::new(),
    }
}

/// A column as JSON, trying the types that actually occur in these tables.
fn column_value(row: &rusqlite::Row<'_>, index: usize) -> Value {
    match row.get_ref(index) {
        Ok(rusqlite::types::ValueRef::Null) => Value::Null,
        Ok(rusqlite::types::ValueRef::Integer(i)) => serde_json::json!(i),
        Ok(rusqlite::types::ValueRef::Real(f)) => serde_json::json!(f),
        Ok(rusqlite::types::ValueRef::Text(t)) => {
            Value::String(String::from_utf8_lossy(t).into_owned())
        }
        // A blob has no sensible JSON form, and none of these tables use one.
        Ok(rusqlite::types::ValueRef::Blob(_)) | Err(_) => Value::Null,
    }
}

/// `field` of a `sub_rows` row, or null.
pub(crate) fn field(row: &Value, name: &str) -> Value {
    row.get(name).cloned().unwrap_or(Value::Null)
}

/// Whether a table exists, for reads that predate one of the server's
/// migrations and fall back to nothing rather than failing.
pub(crate) fn table_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
        params![name],
        |r| r.get::<_, bool>(0),
    )
    .unwrap_or(false)
}

/// Whether `table` has `column`, for the same reason as [`table_exists`].
pub(crate) fn column_exists(conn: &Connection, table: &str, column: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
        params![table, column],
        |r| r.get::<_, bool>(0),
    )
    .unwrap_or(false)
}
