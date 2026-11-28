//! Receipts.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::rows::column_exists;

/// A receipt row, matching the `receipts` table in `maia::db`.
///
/// `id` is a UUID v7 string and timestamps are epoch milliseconds, per the v30
/// schema.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub id: String,
    pub local_path: String,
    pub remote_path: Option<String>,
    /// Mirrors the client's `ReceiptStatus`: 0 local, 1 uploading,
    /// 2 uploaded, 3 error, 4 parsing.
    pub upload_status: i64,
    pub parsed: bool,
    /// The OCR result as a JSON *string*, not a nested object.
    pub parsed_json: Option<String>,
    pub parse_error: Option<String>,
    pub transaction_id: Option<String>,
    pub archived_path: Option<String>,
    pub archived_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    /// The store the server matched or the user chose (`maia::matching`).
    pub store_id: Option<String>,
    /// How the store and the transaction were decided: auto, ai or manual.
    pub store_source: Option<String>,
    pub link_source: Option<String>,
}

const RECEIPT_COLUMNS: &str = "id, local_path, remote_path, upload_status, parsed, parsed_json, \
     parse_error, transaction_id, archived_path, archived_at, created_at, updated_at";

/// [`RECEIPT_COLUMNS`] plus the matching columns (server migration v16), or
/// NULLs on a database the server has not migrated yet.
fn receipt_columns(conn: &Connection) -> String {
    let extra = if column_exists(conn, "receipts", "store_id") {
        "store_id, store_source, link_source"
    } else {
        "NULL, NULL, NULL"
    };
    format!("{RECEIPT_COLUMNS}, {extra}")
}

/// Builds a [`Receipt`] from a `receipts` row, columns in `receipt_columns` order.
fn map_receipt(r: &rusqlite::Row<'_>) -> rusqlite::Result<Receipt> {
    Ok(Receipt {
        id: r.get(0)?,
        local_path: r.get(1)?,
        remote_path: r.get(2)?,
        upload_status: r.get(3)?,
        parsed: r.get::<_, i64>(4)? != 0,
        parsed_json: r.get(5)?,
        parse_error: r.get(6)?,
        transaction_id: r.get(7)?,
        archived_path: r.get(8)?,
        archived_at: r.get(9)?,
        created_at: r.get(10)?,
        updated_at: r.get(11)?,
        store_id: r.get(12)?,
        store_source: r.get(13)?,
        link_source: r.get(14)?,
    })
}

/// The live receipts, most recently updated first.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Receipt>> {
    let sql = format!(
        "SELECT {} FROM receipts WHERE deleted_at IS NULL ORDER BY updated_at DESC LIMIT 500",
        receipt_columns(conn)
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], map_receipt)?.filter_map(|r| r.ok()).collect();
    Ok(rows)
}

pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<Receipt>> {
    let sql = format!("SELECT {} FROM receipts WHERE id = ?1 AND deleted_at IS NULL", receipt_columns(conn));
    conn.query_row(&sql, params![id], map_receipt).optional()
}

/// Where a live receipt's image is stored: `(remote_path, archived_path)`,
/// both relative to the picture directory.
pub fn picture_paths(conn: &Connection, id: &str) -> rusqlite::Result<Option<(Option<String>, Option<String>)>> {
    conn.query_row(
        "SELECT remote_path, archived_path FROM receipts WHERE id = ?1 AND deleted_at IS NULL",
        params![id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}
