//! Receipts.

use std::path::{Component, Path, PathBuf};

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
    /// When the user confirmed it; `None` is still to review.
    pub confirmed_at: Option<i64>,
    /// The user changed what the model read.
    pub corrected: bool,
    /// The models' usable readings kept for it: each answer that gave JSON,
    /// without transcripts and merges (`receipt_readings`).
    pub readings: i64,
}

const RECEIPT_COLUMNS: &str = "id, local_path, remote_path, upload_status, parsed, parsed_json, \
     parse_error, transaction_id, archived_path, archived_at, created_at, updated_at";

/// [`RECEIPT_COLUMNS`] plus the matching columns (server migration v16) and
/// `confirmed_at` and `model_json` (v22, v23), or NULLs on a database the server has not migrated yet.
fn receipt_columns(conn: &Connection) -> String {
    let extra = if column_exists(conn, "receipts", "store_id") {
        "store_id, store_source, link_source"
    } else {
        "NULL, NULL, NULL"
    };
    let confirmed = if column_exists(conn, "receipts", "confirmed_at") {
        "confirmed_at"
    } else {
        "NULL"
    };
    let corrected = if column_exists(conn, "receipts", "model_json") {
        "model_json IS NOT NULL"
    } else {
        "0"
    };
    let readings = if column_exists(conn, "receipt_readings", "step") {
        "(SELECT count(*) FROM receipt_readings r
           WHERE r.receipt_id = receipts.id AND r.outcome = 'ok' AND r.parsed_json IS NOT NULL
             AND r.step != 'ocr' AND r.model_id != 'merged')"
    } else {
        "0"
    };
    format!("{RECEIPT_COLUMNS}, {extra}, {confirmed}, {corrected}, {readings}")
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
        confirmed_at: r.get(15)?,
        corrected: r.get(16)?,
        readings: r.get(17)?,
    })
}

/// The live receipts, most recently updated first.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Receipt>> {
    let sql = format!(
        "SELECT {} FROM receipts WHERE deleted_at IS NULL ORDER BY updated_at DESC",
        receipt_columns(conn)
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([], map_receipt)?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<Receipt>> {
    let sql = format!(
        "SELECT {} FROM receipts WHERE id = ?1 AND deleted_at IS NULL",
        receipt_columns(conn)
    );
    conn.query_row(&sql, params![id], map_receipt).optional()
}

/// Joins a stored relative path (`receipt_pictures/<id>.jpg`) onto the
/// database's directory, refusing anything that would escape it: the value can
/// come from a client.
pub fn resolve_stored_path(db_dir: &Path, stored: &str) -> Option<PathBuf> {
    let relative = Path::new(stored);
    if stored.is_empty()
        || relative.is_absolute()
        || relative
            .components()
            .any(|c| matches!(c, Component::ParentDir))
    {
        return None;
    }
    Some(db_dir.join(relative))
}

/// The file holding a receipt's image.
///
/// `remote_path` is relative to the *database's* directory, not to the picture
/// directory inside it. `archived_path` is a folder, normally absolute and
/// only ever written by the server's confirm handler, which moved the image
/// there as `receipt.<ext>` with the extension `remote_path` has.
pub fn image_file(
    db_dir: &Path,
    remote_path: Option<&str>,
    archived_path: Option<&str>,
) -> Option<PathBuf> {
    let Some(folder) = archived_path.filter(|p| !p.is_empty()) else {
        return resolve_stored_path(db_dir, remote_path?);
    };
    let ext = remote_path
        .and_then(|p| Path::new(p).extension())
        .map_or_else(|| "jpg".into(), |e| e.to_string_lossy());
    Some(db_dir.join(folder).join(format!("receipt.{ext}")))
}

/// What a live receipt's row says about where its image is:
/// `(remote_path, archived_path)`. [`image_file`] turns them into a file.
pub fn picture_paths(
    conn: &Connection,
    id: &str,
) -> rusqlite::Result<Option<(Option<String>, Option<String>)>> {
    conn.query_row(
        "SELECT remote_path, archived_path FROM receipts WHERE id = ?1 AND deleted_at IS NULL",
        params![id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

/// The live receipts in one upload state, oldest first:
/// `(id, remote_path, archived_path)`.
pub fn with_upload_status(
    conn: &Connection,
    status: i64,
) -> rusqlite::Result<Vec<(String, Option<String>, Option<String>)>> {
    conn.prepare(
        "SELECT id, remote_path, archived_path FROM receipts
          WHERE deleted_at IS NULL AND upload_status = ?1 ORDER BY created_at, id",
    )?
    .query_map(params![status], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
    .collect()
}

/// [`picture_paths`] of every live receipt.
pub fn all_picture_paths(
    conn: &Connection,
) -> rusqlite::Result<Vec<(Option<String>, Option<String>)>> {
    conn.prepare("SELECT remote_path, archived_path FROM receipts WHERE deleted_at IS NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_image_is_beside_the_database() {
        assert_eq!(
            image_file(
                Path::new("/srv/data"),
                Some("receipt_pictures/r1.jpeg"),
                None
            ),
            Some(PathBuf::from("/srv/data/receipt_pictures/r1.jpeg"))
        );
        assert_eq!(image_file(Path::new("/srv/data"), None, None), None);
    }

    #[test]
    fn an_archived_image_is_in_its_folder() {
        assert_eq!(
            image_file(
                Path::new("/srv/data"),
                Some("receipt_pictures/r1.png"),
                Some("/archive/r1")
            ),
            Some(PathBuf::from("/archive/r1/receipt.png"))
        );
    }

    #[test]
    fn a_stored_path_cannot_escape() {
        let base = Path::new("/srv/data");
        for bad in ["", "../escape.jpg", "a/../../escape.jpg", "/etc/passwd"] {
            assert_eq!(resolve_stored_path(base, bad), None, "{bad}");
        }
    }
}
