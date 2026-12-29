//! Deleting a receipt, and choosing what goes with it.
//!
//! The receipt, its picture and its transaction link always go; the
//! transaction came from a statement and stays. What the receipt taught or
//! recorded elsewhere (prices, names, stores) stays unless it is named in
//! `undo`. It is all one database transaction: when one of those cannot be
//! undone, nothing is deleted and the answer says which.

use std::path::{Path as FsPath, PathBuf};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use maia_read::receipts::{image_file, picture_paths};
use serde::Deserialize;
use serde_json::{Value, json};

use super::matching::{ApiError, bad, describe, ensure_receipt, error, internal};
use super::receipt_ocr::{db_dir, picture_dir};
use crate::{
    db,
    matching::{
        self,
        effects::{self, Effect, UndoError},
        products,
    },
    receipt_links,
    server::AppState,
};

#[derive(Deserialize)]
pub struct DeleteRequest {
    /// Ids of this receipt's effects to undo with it.
    #[serde(default)]
    undo: Vec<String>,
}

/// The order effects are undone in: what uses a store before the store.
fn rank(kind: &str) -> Option<u8> {
    match kind {
        effects::PRICE_RECORDED => Some(0),
        effects::PRODUCT_ALIAS_LEARNED => Some(1),
        effects::ALIAS_LEARNED => Some(2),
        effects::STORE_FILLED => Some(3),
        effects::STORE_RENAMED => Some(4),
        effects::STORE_CREATED => Some(5),
        // The receipt's own store and link go with the receipt.
        _ => None,
    }
}

/// `POST /receipt-pictures/:id/delete`
pub async fn delete_receipt(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<DeleteRequest>,
) -> Result<Json<Value>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    ensure_receipt(&conn, &id)?;
    let paths = picture_paths(&conn, &id)
        .map_err(internal)?
        .unwrap_or_default();
    let now = db::server_time_ms();

    let tx = conn.unchecked_transaction().map_err(internal)?;
    let mut chosen: Vec<(u8, Effect)> = Vec::new();
    for effect_id in &request.undo {
        let effect = effects::load(&tx, effect_id)
            .map_err(internal)?
            .filter(|e| e.receipt_id == id)
            .ok_or_else(|| {
                error(
                    StatusCode::NOT_FOUND,
                    format!("effect {effect_id} not found"),
                )
            })?;
        let rank = rank(&effect.kind)
            .ok_or_else(|| bad(format!("{} goes with the receipt", effect.kind)))?;
        chosen.push((rank, effect));
    }
    // Within a kind the latest first, so each finds the state it left.
    chosen.sort_by(|(a, x), (b, y)| a.cmp(b).then(y.created_at.cmp(&x.created_at)));
    let undone = chosen.len();
    for (_, effect) in chosen {
        let result = match effect.kind.as_str() {
            // Only the price: the name it was priced from is its own choice.
            effects::PRICE_RECORDED if effect.undone_at.is_none() => {
                products::undo_price_only(&tx, &effect, now)
            }
            _ => effects::undo(&tx, &effect.id, now).map(|_| ()),
        };
        match result {
            // Undoing another one took it along.
            Ok(()) | Err(UndoError::AlreadyUndone) => {}
            Err(UndoError::Db(e)) => return Err(internal(e)),
            Err(e) => {
                let what = effect.kind.replace('_', " ");
                let label = describe(&tx, effect)
                    .map_err(internal)?
                    .target_label
                    .unwrap_or_default();
                return Err(error(
                    StatusCode::CONFLICT,
                    format!(
                        "Nothing was deleted. Cannot undo “{what}” for {label}: {e}. Leave it unticked to keep it."
                    ),
                ));
            }
        }
    }
    receipt_links::unlink_in(&tx, &id, now).map_err(internal)?;
    // Its lines are no longer seen anywhere; products left with nothing go.
    crate::matching::catalog::forget_receipt(&tx, &id).map_err(internal)?;
    tx.execute(
        "UPDATE receipts SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
        rusqlite::params![now, id],
    )
    .map_err(internal)?;
    crate::events::publish(
        &tx,
        &crate::events::Event::change(
            "receipt.deleted",
            "receipts",
            &id,
            crate::events::ActorKind::User,
        )
        .data(json!({ "undone": request.undo })),
        now,
    )
    .map_err(internal)?;
    tx.commit().map_err(internal)?;

    // After the commit: a receipt without a picture is worse than a picture
    // without a receipt.
    let picture_removed = remove_picture(&state, paths.0.as_deref(), paths.1.as_deref());

    // Another receipt may have been waiting for the transaction this one held.
    if let Err(e) = matching::run_all(&conn, now) {
        tracing::warn!(error = %e, "receipt matching after a delete failed");
    }
    Ok(Json(
        json!({ "id": id, "undone": undone, "pictureRemoved": picture_removed }),
    ))
}

/// Removes the image, and the folder it was archived in. False when a file is
/// left behind.
fn remove_picture(state: &AppState, remote: Option<&str>, archived: Option<&str>) -> bool {
    let Some(file) = image_file(&db_dir(state), remote, archived) else {
        return true;
    };
    let folder: Option<PathBuf> = archived.and_then(|_| file.parent().map(FsPath::to_path_buf));
    // `remote_path` can come from a client, and the database lies in the same
    // directory it is relative to: only ever delete a picture.
    if folder.is_none() && !file.starts_with(picture_dir(state)) {
        tracing::warn!(path = %file.display(), "not a receipt picture; left in place");
        return false;
    }
    let removed = match std::fs::remove_file(&file) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => {
            tracing::warn!(path = %file.display(), error = %e, "could not remove a deleted receipt's picture");
            false
        }
    };
    if let Some(folder) = folder.filter(|_| removed) {
        let _ = std::fs::remove_file(folder.join("receipt.json"));
        // Only when empty: anything else in there is not ours.
        let _ = std::fs::remove_dir(&folder);
    }
    removed
}
