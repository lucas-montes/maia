//! Receipt OCR pipeline: receive an uploaded image, parse it with the vision
//! model in the background, and expose the result for the client to poll.
//!
//! The upload returns `202` immediately and the parse runs detached, because a
//! vision call takes seconds and the client needs to stay responsive (and
//! survive being backgrounded) while it happens. The client polls
//! `GET /receipt-pictures/:id/parse` until `status` reaches a terminal value.

use std::path::PathBuf;

use axum::{
    extract::{Multipart, Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde_json::json;
use tokio::io::AsyncWriteExt;

use super::media::{content_type_for_ext, is_safe_id, serve_file};
use crate::{
    db,
    error::error_response,
    receipt_ocr::ParsedReceipt,
    receipt_readings::{self, Cause},
    server::AppState,
};
pub(crate) use maia_read::receipts::resolve_stored_path;
use maia_read::receipts::{image_file, picture_paths};

/// Directory (relative to the DB) holding receipt pictures, mirroring how
/// `seed.rs` stores `exercise_media/<stem>.jpg`.
const PICTURE_SUBDIR: &str = "receipt_pictures";

/// `receipts.upload_status` codes, mirroring the client's `ReceiptStatus`.
/// `0 local`, `1 uploading`, `2 uploaded`, `3 error`, `4 parsing`.
const UPLOAD_STATUS_UPLOADED: i64 = 2;
const UPLOAD_STATUS_ERROR: i64 = 3;
pub(super) const UPLOAD_STATUS_PARSING: i64 = 4;

pub(super) fn db_dir(state: &AppState) -> PathBuf {
    state
        .config
        .db_path
        .parent()
        .map(|p| p.to_path_buf())
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."))
}

pub(super) fn picture_dir(state: &AppState) -> PathBuf {
    db_dir(state).join(PICTURE_SUBDIR)
}

/// Maps a client-supplied MIME to a stored extension. Unknown image types fall
/// back to `.jpg`, which is what the model is told to expect.
fn extension_for_mime(mime: &str, file_name: Option<&str>) -> (String, &'static str) {
    let normalized = mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let ext = match normalized.as_str() {
        "image/png" => "png",
        "image/webp" => "webp",
        "image/heic" => "heic",
        "image/heif" => "heif",
        _ => match file_name.and_then(|n| n.rsplit('.').next()) {
            Some(e) if is_safe_id(e) && e.len() <= 5 => e,
            _ => "jpg",
        },
    };
    (ext.to_string(), content_type_for_ext(ext))
}

/// `POST /receipt-pictures/upload`
///
/// Accepts `multipart/form-data` with a `picture` file part and an optional
/// `receiptId` text part. Persists the image, records the receipt row, then
/// spawns the parse job and returns `202`.
pub async fn upload_receipt_picture(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> impl IntoResponse {
    let model = match &state.ocr {
        Some(m) => m.clone(),
        None => {
            return error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "ocr not configured: set a model api key on the server",
            )
            .into_response()
        }
    };

    let mut requested_id: Option<String> = None;
    let mut picture: Option<(Vec<u8>, String, &'static str)> = None;

    loop {
        let mut field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(e) => {
                return error_response(StatusCode::BAD_REQUEST, format!("malformed body: {e}"))
                    .into_response()
            }
        };
        let name = field.name().unwrap_or("").to_string();

        if name == "receiptId" || name == "receipt_id" {
            match field.text().await {
                Ok(t) => requested_id = Some(t.trim().to_string()),
                Err(e) => {
                    return error_response(StatusCode::BAD_REQUEST, format!("receiptId: {e}"))
                        .into_response()
                }
            }
        } else if name == "picture" || name == "image" || name == "file" {
            let declared_mime = field.content_type().unwrap_or("").to_string();
            let file_name = field.file_name().map(|s| s.to_string());
            let (ext, mime) = extension_for_mime(&declared_mime, file_name.as_deref());

            let mut bytes = Vec::new();
            loop {
                match field.chunk().await {
                    Ok(Some(chunk)) => bytes.extend_from_slice(&chunk),
                    Ok(None) => break,
                    Err(e) => {
                        return error_response(StatusCode::BAD_REQUEST, format!("picture: {e}"))
                            .into_response()
                    }
                }
            }
            if bytes.is_empty() {
                return error_response(StatusCode::BAD_REQUEST, "picture part was empty").into_response();
            }
            picture = Some((bytes, ext, mime));
        } else {
            // Drain unknown fields so the stream stays in sync.
            while let Ok(Some(_)) = field.chunk().await {}
        }
    }

    let Some((bytes, ext, mime)) = picture else {
        return error_response(StatusCode::BAD_REQUEST, "missing `picture` field").into_response();
    };

    // The client normally supplies its own UUID so the row id stays stable
    // across phone and server (the `?since=` pull depends on it). Fall back to a
    // server-generated v7 when absent.
    let id = match requested_id {
        Some(v) if is_safe_id(&v) => v,
        Some(_) => return error_response(StatusCode::BAD_REQUEST, "invalid receiptId").into_response(),
        None => uuid::Uuid::now_v7().to_string(),
    };

    // A phone that missed the first answer sends the same receipt again. Once
    // confirmed it is settled: accept, so the phone drops its copy, and keep it.
    let confirmed = {
        let conn = state.db.get().unwrap();
        crate::matching::is_confirmed(&conn, &id).unwrap_or(false)
    };
    if confirmed {
        let now = db::server_time_ms();
        return (StatusCode::ACCEPTED, Json(json!({ "id": id, "status": "parsed", "server_time": now })))
            .into_response();
    }

    let dir = picture_dir(&state);
    if let Err(e) = tokio::fs::create_dir_all(&dir).await {
        return error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("cannot create {}: {e}", dir.display()),
        )
        .into_response();
    }
    let file_name = format!("{id}.{ext}");
    let stored = dir.join(&file_name);
    if let Err(e) = write_file_atomic(&stored, &bytes).await {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, format!("cannot store image: {e}"))
            .into_response();
    }

    // Relative, not absolute: this value is shipped to clients by `pull_receipts`
    // and must not leak the server's filesystem layout.
    let relative = format!("{PICTURE_SUBDIR}/{file_name}");
    let now = db::server_time_ms();
    let result = {
        let conn = state.db.get().unwrap();
        conn.execute(
            "INSERT INTO receipts (id, local_path, remote_path, upload_status, parsed, parsed_json, parse_error, transaction_id, created_at, updated_at, deleted_at)
             VALUES (?1, '', ?2, ?3, 0, NULL, NULL, NULL, ?4, ?5, NULL)
             ON CONFLICT(id) DO UPDATE SET remote_path = excluded.remote_path,
                                           upload_status = excluded.upload_status,
                                           parsed = 0,
                                           parsed_json = NULL,
                                           model_json = NULL,
                                           parse_error = NULL,
                                           updated_at = excluded.updated_at,
                                           deleted_at = NULL",
            rusqlite::params![
                id,
                relative,
                UPLOAD_STATUS_PARSING,
                now,
                now
            ],
        )
    };
    if let Err(e) = result {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, format!("db: {e}")).into_response();
    }

    // Detached: the model call outlives this request.
    tokio::spawn(run_ocr(state, model, id.clone(), stored, mime.to_string(), Cause::Upload));

    (
        StatusCode::ACCEPTED,
        Json(json!({
            "id": id,
            "status": "parsing",
            "server_time": now,
        })),
    )
        .into_response()
}

/// `POST /receipt-pictures/:id/parse`
///
/// Reads a stored receipt again: an older reading (schema v1) or a bad one.
/// Same job as the upload's, on the image already on disk, and the same `202`.
/// Matching runs again once the new reading lands.
pub async fn reparse_receipt_picture(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !is_safe_id(&id) {
        return error_response(StatusCode::BAD_REQUEST, "invalid id").into_response();
    }
    let Some(model) = state.ocr.clone() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "ocr not configured: set a model api key on the server",
        )
        .into_response();
    };
    let base = db_dir(&state);
    let stored = {
        let conn = state.db.get().unwrap();
        picture_paths(&conn, &id).ok().flatten()
    };
    let Some((remote_path, archived_path)) = stored else {
        return error_response(StatusCode::NOT_FOUND, format!("receipt {id} not found")).into_response();
    };
    let Some(path) = image_file(&base, remote_path.as_deref(), archived_path.as_deref()) else {
        return error_response(StatusCode::NOT_FOUND, "the receipt has no stored image").into_response();
    };
    if let Err(e) = tokio::fs::metadata(&path).await {
        return error_response(StatusCode::NOT_FOUND, format!("cannot read the image: {e}")).into_response();
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_string())
        .unwrap_or_else(|| "jpg".to_string());
    let mime = content_type_for_ext(&ext).to_string();
    let now = db::server_time_ms();
    let started = {
        let conn = state.db.get().unwrap();
        conn.execute(
            "UPDATE receipts SET upload_status = ?1, parse_error = NULL, updated_at = ?2
              WHERE id = ?3 AND confirmed_at IS NULL",
            rusqlite::params![UPLOAD_STATUS_PARSING, now, id],
        )
    };
    match started {
        Ok(0) => return error_response(StatusCode::CONFLICT, super::matching::LOCKED).into_response(),
        Ok(_) => {}
        Err(e) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
    tokio::spawn(run_ocr(state, model, id.clone(), path, mime, Cause::Reread));
    (
        StatusCode::ACCEPTED,
        Json(json!({ "id": id, "status": "parsing", "server_time": now })),
    )
        .into_response()
}

/// Queues again every receipt still marked `parsing`: the job reading it, or
/// waiting to, died with the last server process. Called once at startup.
/// Without a model they are left as they are, for a start that has one.
pub fn resume_unfinished(state: &AppState) {
    let Some(model) = &state.ocr else { return };
    let rows = {
        let conn = state.db.get().unwrap();
        maia_read::receipts::with_upload_status(&conn, UPLOAD_STATUS_PARSING)
    };
    let rows = match rows {
        Ok(rows) => rows,
        Err(e) => return tracing::error!(error = %e, "could not look for unfinished receipts"),
    };
    if !rows.is_empty() {
        tracing::info!(count = rows.len(), "resuming unfinished receipts");
    }
    let base = db_dir(state);
    for (id, remote_path, archived_path) in rows {
        let Some(path) = image_file(&base, remote_path.as_deref(), archived_path.as_deref()) else {
            record_failure(&state.db, &id, "the receipt has no stored image", db::server_time_ms());
            continue;
        };
        let ext = path.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        let mime = content_type_for_ext(&ext).to_string();
        tokio::spawn(run_ocr(state.clone(), model.clone(), id, path, mime, Cause::Resume));
    }
}

/// Waits for a free job slot, reads the picture and records the outcome on the
/// receipt row. The image is read only once its turn comes, so a long queue
/// does not hold every picture in memory. Each model call waits for that
/// model's own slot (`ai::ModelSet`), not this job's.
///
/// With `receipt_ocr.escalate = auto`, a reading that misses too much
/// (`receipt_completeness`) is read again at once with
/// `tasks.receipt_ocr_better`, and the more complete one is kept.
///
/// Always writes a terminal state, so a client polling `/:id/parse` can never
/// hang on `parsing` forever.
async fn run_ocr(
    state: AppState,
    model: std::sync::Arc<ai::ModelChain>,
    id: String,
    path: PathBuf,
    mime: String,
    cause: Cause,
) {
    let db_pool = state.db.clone();
    let place = state.ocr_queue.join(&id);
    // Only a closed semaphore fails, and nothing closes this one.
    let _slot = state.ocr_slots.acquire().await;
    let now = db::server_time_ms();
    let bytes = match tokio::fs::read(&path).await {
        Ok(bytes) => bytes,
        Err(e) => return record_failure(&db_pool, &id, &format!("cannot read the image: {e}"), now),
    };
    tracing::info!(id = %id, bytes = bytes.len(), mime = %mime, ?cause, "starting receipt parse");
    let observe = |model: &str, stage: ai::Stage| place.observe(model, stage);

    let result = read_once(&state, &model, &id, &bytes, &mime, cause, &observe).await;
    if cause == Cause::Escalate {
        return keep_better(&db_pool, &id, result);
    }
    let generated = match result {
        Ok(generated) => generated,
        Err(e) => return record_failure(&db_pool, &id, &e.to_string(), now),
    };
    let json_text = serde_json::to_string(&generated.value).unwrap_or_default();
    let read_by = generated.model.to_string();
    tracing::info!(id = %id, model = %read_by, fallbacks = generated.attempts.len(), "receipt read");
    {
        let conn = db_pool.get().unwrap();
        let _ = conn.execute(
            "UPDATE receipts SET parsed = 1, parsed_json = ?1, parse_error = NULL, upload_status = ?2,
                    updated_at = ?3, parsed_model = ?5, model_json = NULL WHERE id = ?4",
            rusqlite::params![json_text, UPLOAD_STATUS_UPLOADED, now, id, read_by],
        );
        if let Err(e) = crate::matching::after_parse(&conn, &id, now) {
            tracing::warn!(id = %id, error = %e, "receipt matching after a parse failed");
        }
    }

    // Read again by a better model when this reading misses too much.
    let settings = state.config.receipt_reading;
    let Some(better) = state.ocr_better.clone() else { return };
    let missing = crate::receipt_completeness::of(&generated.value, chrono::Utc::now().date_naive());
    if settings.escalate != maia_read::config::Escalate::Auto || !missing.incomplete(settings.min_missing) {
        return;
    }
    if !mark_parsing(&db_pool, &id) {
        return;
    }
    tracing::info!(id = %id, missing = ?missing, "reading again with a better model");
    let result = read_once(&state, &better, &id, &bytes, &mime, Cause::Escalate, &observe).await;
    keep_better(&db_pool, &id, result);
}

/// One run of [chain] over the picture, with every attempt recorded.
async fn read_once(
    state: &AppState,
    chain: &ai::ModelChain,
    id: &str,
    bytes: &[u8],
    mime: &str,
    cause: Cause,
    observe: ai::Observer<'_>,
) -> Result<ai::Generated<ParsedReceipt>, ai::ChainError> {
    let run = receipt_readings::Run {
        receipt_id: id.to_string(),
        cause,
        image_bytes: bytes.len(),
        image_mime: mime.to_string(),
    };
    let result = chain.extract_image_bytes_observed::<ParsedReceipt>(bytes.to_vec(), mime, observe).await;
    // The log of attempts is for later study and for comparing readings;
    // losing it must not lose the reading.
    let conn = state.db.get().unwrap();
    if let Err(e) = receipt_readings::record(&conn, &run, &result, db::server_time_ms()) {
        tracing::warn!(id = %id, error = %e, "could not record the reading attempts");
    }
    result
}

/// Sets a receipt that is not confirmed back to `parsing`; false when it is
/// confirmed (or gone), which leaves it alone.
fn mark_parsing(db_pool: &db::DbPool, id: &str) -> bool {
    let conn = db_pool.get().unwrap();
    conn.execute(
        "UPDATE receipts SET upload_status = ?1, updated_at = ?2 WHERE id = ?3 AND confirmed_at IS NULL",
        rusqlite::params![UPLOAD_STATUS_PARSING, db::server_time_ms(), id],
    )
    .is_ok_and(|n| n == 1)
}

/// Ends a read by a better model. Its reading becomes the current one only
/// when it misses less, and never over a reading the user corrected or a
/// receipt they confirmed: it stays in `receipt_readings` either way, for
/// Compare. A failure keeps the reading the receipt had.
fn keep_better(db_pool: &db::DbPool, id: &str, result: Result<ai::Generated<ParsedReceipt>, ai::ChainError>) {
    let now = db::server_time_ms();
    let conn = db_pool.get().unwrap();
    let current: Option<(Option<String>, bool, bool)> = conn
        .query_row(
            "SELECT parsed_json, model_json IS NOT NULL, confirmed_at IS NOT NULL FROM receipts WHERE id = ?1",
            rusqlite::params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    let Some((current_json, corrected, confirmed)) = current else { return };
    let current: Option<ParsedReceipt> = current_json.as_deref().and_then(|t| serde_json::from_str(t).ok());
    let generated = match result {
        Ok(generated) => generated,
        Err(e) if current.is_none() => return record_failure(db_pool, id, &e.to_string(), now),
        Err(e) => {
            tracing::warn!(id = %id, error = %e, "the better models could not read it; the reading stays");
            let _ = conn.execute(
                "UPDATE receipts SET upload_status = ?1, updated_at = ?2 WHERE id = ?3",
                rusqlite::params![UPLOAD_STATUS_UPLOADED, now, id],
            );
            return;
        }
    };
    let today = chrono::Utc::now().date_naive();
    let fresh = crate::receipt_completeness::of(&generated.value, today);
    let replace = !corrected
        && !confirmed
        && current.as_ref().is_none_or(|c| fresh.better_than(&crate::receipt_completeness::of(c, today)));
    tracing::info!(id = %id, model = %generated.model, replace, "read again by a better model");
    if replace {
        let json_text = serde_json::to_string(&generated.value).unwrap_or_default();
        let _ = conn.execute(
            "UPDATE receipts SET parsed = 1, parsed_json = ?1, parse_error = NULL, upload_status = ?2,
                    updated_at = ?3, parsed_model = ?5, model_json = NULL WHERE id = ?4",
            rusqlite::params![json_text, UPLOAD_STATUS_UPLOADED, now, id, generated.model.to_string()],
        );
        if let Err(e) = crate::matching::after_parse(&conn, id, now) {
            tracing::warn!(id = %id, error = %e, "receipt matching after a parse failed");
        }
    } else {
        let _ = conn.execute(
            "UPDATE receipts SET upload_status = ?1, updated_at = ?2 WHERE id = ?3",
            rusqlite::params![UPLOAD_STATUS_UPLOADED, now, id],
        );
    }
}

/// `POST /receipt-pictures/:id/read {model?}`
///
/// Reads the receipt again with a better model: the one named (a vision
/// model), else the `tasks.receipt_ocr_better` list. The reading is kept in
/// `receipt_readings` and becomes the current one only when it misses less
/// (see [`keep_better`]). Same `202` as a re-read.
pub async fn read_with_better_model(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<serde_json::Value>>,
) -> impl IntoResponse {
    if !is_safe_id(&id) {
        return error_response(StatusCode::BAD_REQUEST, "invalid id").into_response();
    }
    let wanted = body.as_ref().and_then(|b| b.get("model")).and_then(|m| m.as_str()).map(str::to_string);
    let chain = match &wanted {
        Some(model_id) => match state.models.get(model_id) {
            Some(m) if m.vision() => std::sync::Arc::new(ai::ModelChain::new(vec![m.clone()])),
            Some(_) => {
                return error_response(StatusCode::BAD_REQUEST, format!("{model_id} cannot read images"))
                    .into_response()
            }
            None => {
                return error_response(StatusCode::NOT_FOUND, format!("no model {model_id}")).into_response()
            }
        },
        None => match state.ocr_better.clone() {
            Some(chain) => chain,
            None => {
                return error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "no better model: set services.maia.tasks.receiptOcrBetter",
                )
                .into_response()
            }
        },
    };
    let base = db_dir(&state);
    let stored = {
        let conn = state.db.get().unwrap();
        picture_paths(&conn, &id).ok().flatten()
    };
    let Some((remote_path, archived_path)) = stored else {
        return error_response(StatusCode::NOT_FOUND, format!("receipt {id} not found")).into_response();
    };
    let Some(path) = image_file(&base, remote_path.as_deref(), archived_path.as_deref()) else {
        return error_response(StatusCode::NOT_FOUND, "the receipt has no stored image").into_response();
    };
    let ext = path.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_else(|| "jpg".into());
    let mime = content_type_for_ext(&ext).to_string();
    let parsing = {
        let conn = state.db.get().unwrap();
        conn.query_row("SELECT upload_status FROM receipts WHERE id = ?1", rusqlite::params![id], |r| {
            r.get::<_, i64>(0)
        })
        .ok()
            == Some(UPLOAD_STATUS_PARSING)
    };
    if parsing {
        return error_response(StatusCode::CONFLICT, "the receipt is being read").into_response();
    }
    if !mark_parsing(&state.db, &id) {
        return error_response(StatusCode::CONFLICT, super::matching::LOCKED).into_response();
    }
    tokio::spawn(run_ocr(state, chain, id.clone(), path, mime, Cause::Escalate));
    (
        StatusCode::ACCEPTED,
        Json(json!({ "id": id, "status": "parsing", "server_time": db::server_time_ms() })),
    )
        .into_response()
}

/// A failed re-read keeps the reading it had: `parsed` only drops when there is
/// none. The status leaves "parsing" either way, so a poll ends.
fn record_failure(db_pool: &db::DbPool, id: &str, message: &str, now: i64) {
    tracing::error!(id = %id, error = %message, "receipt parse failed");
    let conn = db_pool.get().unwrap();
    let _ = conn.execute(
        "UPDATE receipts SET parsed = CASE WHEN parsed_json IS NULL THEN 0 ELSE parsed END,
                parse_error = ?1, upload_status = ?4, updated_at = ?2 WHERE id = ?3",
        rusqlite::params![message, now, id, UPLOAD_STATUS_ERROR],
    );
}

/// `GET /receipt-pictures/:id/parse`
///
/// Returns the current parse state. `status` is one of `pending`, `parsing`,
/// `parsed`, `error`; `parsed`/`error` are terminal.
pub async fn get_receipt_parse(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !is_safe_id(&id) {
        return error_response(StatusCode::BAD_REQUEST, "invalid id").into_response();
    }
    let conn = state.db.get().unwrap();
    let row = conn
        .query_row(
            "SELECT upload_status, parsed, parsed_json, parse_error, parsed_model FROM receipts WHERE id = ?1 AND deleted_at IS NULL",
            rusqlite::params![id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            },
        )
        .ok();

    let Some((upload_status, parsed, parsed_json, parse_error, parsed_model)) = row else {
        return (StatusCode::NOT_FOUND, Json(json!({"message":"not found"}))).into_response();
    };

    let status = if parsed != 0 {
        "parsed"
    } else if parse_error.is_some() {
        "error"
    } else if upload_status == UPLOAD_STATUS_UPLOADED || upload_status == UPLOAD_STATUS_PARSING {
        "parsing"
    } else {
        "pending"
    };

    let parsed_value = parsed_json
        .as_deref()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok());

    (
        StatusCode::OK,
        Json(json!({
            "id": id,
            "status": status,
            "parsed": parsed_value,
            // Which saved model read it, `"<id> (<model>)"`; null for a reading
            // that predates the column.
            "model": parsed_model,
            "error": parse_error,
            "server_time": db::server_time_ms(),
        })),
    )
        .into_response()
}

/// `GET /receipt-pictures/:id/picture`
///
/// Serves the stored image. Resolves the extension from the recorded
/// `remote_path`, and follows `archived_path` so a receipt archived from the
/// desktop is still viewable.
pub async fn get_receipt_picture(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !is_safe_id(&id) {
        return error_response(StatusCode::BAD_REQUEST, "invalid id").into_response();
    }
    let base = db_dir(&state);
    // Scoped so the `MutexGuard` cannot live across the `await` below — it is
    // not `Send`, and axum requires handler futures to be.
    let stored = {
        let conn = state.db.get().unwrap();
        picture_paths(&conn, &id).ok().flatten()
    };

    let Some((remote_path, archived_path)) = stored else {
        return (StatusCode::NOT_FOUND, Json(json!({"message":"not found"}))).into_response();
    };

    // Archive location first: the original file has been moved out from under us.
    let candidate = image_file(&base, remote_path.as_deref(), archived_path.as_deref());

    let Some(path) = candidate else {
        return (StatusCode::NOT_FOUND, Json(json!({"message":"not found"}))).into_response();
    };
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_string())
        .unwrap_or_else(|| "jpg".to_string());
    serve_file(path, content_type_for_ext(&ext)).await
}

/// `GET /receipt-pictures/:id/readings`
///
/// Every model call made to read this receipt, with the model's own text: for
/// finding out why a reading is wrong, or comparing models.
pub async fn get_receipt_readings(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let conn = state.db.get().unwrap();
    match maia_read::receipts::get(&conn, &id) {
        Ok(Some(_)) => {}
        Ok(None) => {
            return error_response(StatusCode::NOT_FOUND, format!("receipt {id} not found")).into_response()
        }
        Err(e) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
    match receipt_readings::list(&conn, &id, true) {
        Ok(readings) => Json(json!({ "receiptId": id, "readings": readings })).into_response(),
        Err(e) => error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Writes via a temp file + rename so a reader never observes a partial image.
async fn write_file_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut f = tokio::fs::File::create(&tmp).await?;
        f.write_all(bytes).await?;
        f.flush().await?;
    }
    tokio::fs::rename(&tmp, path).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_prefers_declared_mime() {
        assert_eq!(extension_for_mime("image/png", None), ("png".into(), "image/png"));
        assert_eq!(extension_for_mime("image/jpeg", None), ("jpg".into(), "image/jpeg"));
        // Parameters are ignored.
        assert_eq!(extension_for_mime("image/PNG; charset=binary", None).0, "png");
        // Falls back to the filename extension when the mime is unhelpful.
        assert_eq!(extension_for_mime("", Some("receipt.webp")).0, "webp");
        // And to jpg when neither helps.
        assert_eq!(extension_for_mime("application/octet-stream", None).0, "jpg");
    }

    #[test]
    fn extension_rejects_hostile_filenames() {
        // A traversal attempt in the extension position must not escape.
        let (ext, _) = extension_for_mime("", Some("x../../evil"));
        assert!(is_safe_id(&ext), "unexpected extension {ext}");
    }
}