//! Confirming a receipt: the user checked it and it is done.
//!
//! `receipts.confirmed_at` locks the reading, the store and the lines: the
//! rules, a re-read and the page's actions leave them alone until the receipt
//! is reopened. The one thing that may still happen is a transaction being
//! linked when there is none, because a receipt often comes before its
//! statement (`crate::matching::run`).
//!
//! Confirming also files the picture: it moves to the archive folder with a
//! `receipt.json` beside it, so the folder is readable without the database.
//! Reopening moves it back. A file move cannot join a database transaction, so
//! the files move first and the row second, and a failed row update moves them
//! back: the row never describes a move that did not happen.

use std::path::{Path as FsPath, PathBuf};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use maia_read::receipts::{image_file, resolve_stored_path};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};

use super::matching::{ApiError, error, internal};
use super::receipt_ocr::{db_dir, move_receipt, passes, picture_dir, record};
use crate::events::ActorKind;
use crate::{db, reads, server::AppState};

fn moved(e: reads::MoveError) -> ApiError {
    match e {
        reads::MoveError::Refused(r) => conflict(&r.to_string()),
        reads::MoveError::Db(e) => internal(e),
    }
}

/// What is worth keeping beside the picture if the database is lost.
#[derive(Serialize)]
struct Manifest<'a> {
    id: &'a str,
    confirmed_at: i64,
    source: &'a str,
    store: Option<&'a str>,
    /// The model that read it.
    model: Option<&'a str>,
    /// As it was when confirmed; a later statement can still bring one.
    transaction_id: Option<&'a str>,
    #[serde(rename = "parsedJson")]
    parsed_json: Value,
}

struct Row {
    remote_path: Option<String>,
    archived_path: Option<String>,
    parsed: bool,
    parsed_json: Option<String>,
    parsed_model: Option<String>,
    transaction_id: Option<String>,
    store: Option<String>,
    confirmed_at: Option<i64>,
}

fn load(conn: &Connection, id: &str) -> Result<Row, ApiError> {
    conn.query_row(
        "SELECT r.remote_path, r.archived_path, r.parsed, r.parsed_json, r.parsed_model,
                r.transaction_id, s.name, r.confirmed_at
           FROM receipts r LEFT JOIN stores s ON s.id = r.store_id
          WHERE r.id = ?1 AND r.deleted_at IS NULL",
        params![id],
        |r| {
            Ok(Row {
                remote_path: r.get(0)?,
                archived_path: r.get(1)?,
                parsed: r.get(2)?,
                parsed_json: r.get(3)?,
                parsed_model: r.get(4)?,
                transaction_id: r.get(5)?,
                store: r.get(6)?,
                confirmed_at: r.get(7)?,
            })
        },
    )
    .optional()
    .map_err(internal)?
    .ok_or_else(|| error(StatusCode::NOT_FOUND, format!("receipt {id} not found")))
}

fn conflict(message: &str) -> ApiError {
    error(StatusCode::CONFLICT, message)
}

/// `POST /receipt-pictures/:id/confirm`
pub async fn confirm_receipt(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let row = load(&conn, &id)?;
    if row.confirmed_at.is_some() {
        return Err(conflict("the receipt is already confirmed"));
    }
    if !row.parsed {
        return Err(conflict("the receipt has not been read yet"));
    }
    // Asked first, so a refused confirmation files nothing away.
    let from = record(&state, &conn, &id).map_err(internal)?;
    reads::machine::transition(from.map(|r| r.state), reads::Event::Lock)
        .map_err(|r| conflict(&r.to_string()))?;

    let now = db::server_time_ms();
    let filed = match row.archived_path {
        Some(_) => None,
        None => file_away(&state, &id, &row, now)?,
    };
    let folder = filed
        .as_ref()
        .map(|f| f.folder.to_string_lossy().to_string());
    // The move and the row together: a re-read may have started since.
    let tx = conn.unchecked_transaction().map_err(internal)?;
    let locked = move_receipt(&state, &tx, &id, reads::Event::Lock).map_err(moved);
    let updated = tx.execute(
        "UPDATE receipts SET confirmed_at = ?1, updated_at = ?1,
                archived_path = COALESCE(?2, archived_path),
                archived_at = CASE WHEN ?2 IS NULL THEN archived_at ELSE ?1 END
          WHERE id = ?3 AND confirmed_at IS NULL AND deleted_at IS NULL",
        params![now, folder, id],
    );
    let done = locked.is_ok()
        && matches!(updated, Ok(1))
        && crate::events::publish(
            &tx,
            &crate::events::Event::change("receipt.confirmed", "receipts", &id, ActorKind::User),
            now,
        )
        .is_ok()
        && tx.commit().is_ok();
    if !done {
        if let Err(e) = locked {
            if let Some(filed) = filed {
                filed.put_back();
            }
            return Err(e);
        }
        if let Some(filed) = filed {
            filed.put_back();
        }
        updated.map_err(internal)?;
        return Err(conflict("the receipt changed meanwhile; try again"));
    }
    Ok(Json(json!({ "id": id, "confirmedAt": now })))
}

/// A picture that was just moved to the archive.
struct Filed {
    folder: PathBuf,
    from: PathBuf,
    to: PathBuf,
}

impl Filed {
    fn put_back(&self) {
        let _ = std::fs::rename(&self.to, &self.from);
        clear(&self.folder);
    }
}

/// Removes the manifest, and the folder when nothing else is in it.
fn clear(folder: &FsPath) {
    let _ = std::fs::remove_file(folder.join("receipt.json"));
    let _ = std::fs::remove_dir(folder);
}

/// Moves the picture to the archive. `None` when there is no picture: a lost
/// one must not keep a checked receipt from being confirmed.
fn file_away(state: &AppState, id: &str, row: &Row, now: i64) -> Result<Option<Filed>, ApiError> {
    let Some(source) = row.remote_path.as_deref() else {
        return Ok(None);
    };
    // `remote_path` can come from a client, and the database lies beside the
    // picture folder: only ever move a picture.
    let picture = resolve_stored_path(&db_dir(state), source)
        .filter(|p| p.starts_with(picture_dir(state)) && p.is_file());
    let Some(from) = picture else {
        tracing::warn!(id, source, "confirming a receipt without its picture");
        return Ok(None);
    };
    // One folder per receipt, and the name `image_file` looks for.
    let folder = state.config.archive_dir.join(id);
    let ext = from
        .extension()
        .map_or_else(|| "jpg".into(), |e| e.to_string_lossy());
    let filed = Filed {
        to: folder.join(format!("receipt.{ext}")),
        from: from.clone(),
        folder,
    };
    std::fs::create_dir_all(&filed.folder)
        .map_err(|e| internal(format!("cannot create the archive folder: {e}")))?;
    if let Err(e) = std::fs::rename(&filed.from, &filed.to) {
        clear(&filed.folder);
        return Err(internal(format!("cannot archive the picture: {e}")));
    }
    let manifest = Manifest {
        id,
        confirmed_at: now,
        source,
        store: row.store.as_deref(),
        model: row.parsed_model.as_deref(),
        transaction_id: row.transaction_id.as_deref(),
        // A real object, so the file reads without parsing it twice.
        parsed_json: row
            .parsed_json
            .as_deref()
            .and_then(|t| serde_json::from_str(t).ok())
            .unwrap_or_default(),
    };
    let text = serde_json::to_string_pretty(&manifest).unwrap_or_default();
    if let Err(e) = std::fs::write(filed.folder.join("receipt.json"), text) {
        filed.put_back();
        return Err(internal(format!(
            "cannot write the archive's receipt.json: {e}"
        )));
    }
    Ok(Some(filed))
}

/// `POST /receipt-pictures/:id/reopen`: the inverse of [`confirm_receipt`].
pub async fn reopen_receipt(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let row = load(&conn, &id)?;
    if row.confirmed_at.is_none() {
        return Err(conflict("the receipt is not confirmed"));
    }
    let moved = match row.archived_path.as_deref() {
        Some(_) => take_out(&state, &row)?,
        None => None,
    };
    let now = db::server_time_ms();
    // A picture missing from the archive leaves the archive columns as they
    // are, so the row still says where it was.
    let reopened = || -> Result<(), ApiError> {
        let tx = conn.unchecked_transaction().map_err(internal)?;
        tx.execute(
            "UPDATE receipts SET confirmed_at = NULL, updated_at = ?1,
                    archived_path = CASE WHEN ?2 THEN NULL ELSE archived_path END,
                    archived_at = CASE WHEN ?2 THEN NULL ELSE archived_at END
              WHERE id = ?3",
            params![now, moved.is_some(), id],
        )
        .map_err(internal)?;
        let current = row
            .parsed_json
            .as_deref()
            .is_some_and(|json| passes(&state, json));
        move_receipt(&state, &tx, &id, reads::Event::Unlock { passes: current })
            .map_err(self::moved)?;
        crate::events::publish(
            &tx,
            &crate::events::Event::change("receipt.reopened", "receipts", &id, ActorKind::User),
            now,
        )
        .map_err(internal)?;
        tx.commit().map_err(internal)
    };
    if let Err(e) = reopened() {
        if let Some((from, to)) = moved {
            let _ = std::fs::rename(to, from);
        }
        return Err(e);
    }
    if let Some(folder) = moved.as_ref().and_then(|(from, _)| from.parent()) {
        clear(folder);
    }
    Ok(Json(json!({ "id": id, "confirmedAt": null })))
}

/// Moves the picture back to where `remote_path` says it lives: `(from, to)`.
fn take_out(state: &AppState, row: &Row) -> Result<Option<(PathBuf, PathBuf)>, ApiError> {
    let base = db_dir(state);
    let from = image_file(
        &base,
        row.remote_path.as_deref(),
        row.archived_path.as_deref(),
    )
    .filter(|p| p.is_file());
    let to = row
        .remote_path
        .as_deref()
        .and_then(|p| resolve_stored_path(&base, p));
    let (Some(from), Some(to)) = (from, to) else {
        tracing::warn!(archived = ?row.archived_path, "reopening a receipt without its picture");
        return Ok(None);
    };
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| internal(format!("cannot create the picture folder: {e}")))?;
    }
    std::fs::rename(&from, &to)
        .map_err(|e| internal(format!("cannot move the picture back: {e}")))?;
    Ok(Some((from, to)))
}
