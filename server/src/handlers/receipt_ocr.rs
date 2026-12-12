//! Receipt OCR pipeline: receive an uploaded image, parse it with the vision
//! model in the background, and expose the result for the client to poll.
//!
//! The upload returns `202` immediately and the parse runs detached, because a
//! vision call takes seconds and the client needs to stay responsive (and
//! survive being backgrounded) while it happens. The client polls
//! `GET /receipt-pictures/:id/parse` until `status` reaches a terminal value.

use std::path::PathBuf;

use axum::{
    Json,
    extract::{Multipart, Path, State},
    http::StatusCode,
    response::IntoResponse,
};
use rusqlite::OptionalExtension;
use serde_json::json;
use tokio::io::AsyncWriteExt;

use super::media::{content_type_for_ext, is_safe_id, serve_file};
use crate::{
    db,
    error::error_response,
    reads,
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
    let normalized = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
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
    if !state.ai().can_run(maia_read::config::Task::ReceiptOcr) {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "ocr not configured: set a model api key on the server",
        )
        .into_response();
    }

    let mut requested_id: Option<String> = None;
    let mut picture: Option<(Vec<u8>, String, &'static str)> = None;

    loop {
        let mut field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(e) => {
                return error_response(StatusCode::BAD_REQUEST, format!("malformed body: {e}"))
                    .into_response();
            }
        };
        let name = field.name().unwrap_or("").to_string();

        if name == "receiptId" || name == "receipt_id" {
            match field.text().await {
                Ok(t) => requested_id = Some(t.trim().to_string()),
                Err(e) => {
                    return error_response(StatusCode::BAD_REQUEST, format!("receiptId: {e}"))
                        .into_response();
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
                            .into_response();
                    }
                }
            }
            if bytes.is_empty() {
                return error_response(StatusCode::BAD_REQUEST, "picture part was empty")
                    .into_response();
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
        Some(_) => {
            return error_response(StatusCode::BAD_REQUEST, "invalid receiptId").into_response();
        }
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
        return (
            StatusCode::ACCEPTED,
            Json(json!({ "id": id, "status": "parsed", "server_time": now })),
        )
            .into_response();
    }

    // A receipt a model is reading now is not sent again: the phone resent it
    // while waiting. Accept, as for a confirmed one, so it stops sending.
    let enqueued = {
        let conn = state.db.get().unwrap();
        move_receipt(&state, &conn, &id, reads::Event::Enqueue).and_then(|_| {
            Ok(reads::set_current(
                &conn,
                reads::Kind::Receipt,
                &id,
                None,
                None,
                None,
            )?)
        })
    };
    match enqueued {
        Ok(()) => {}
        Err(reads::MoveError::Refused(_)) => {
            let now = db::server_time_ms();
            return (
                StatusCode::ACCEPTED,
                Json(json!({ "id": id, "status": "parsing", "server_time": now })),
            )
                .into_response();
        }
        Err(e) => return refused(e),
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
        return error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("cannot store image: {e}"),
        )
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
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, format!("db: {e}"))
            .into_response();
    }

    // Detached: the model call outlives this request.
    tokio::spawn(run_job(
        state,
        id.clone(),
        stored,
        mime.to_string(),
        reads::Effect::ReadFirst,
        Cause::Upload,
    ));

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

// ---- The reading state machine, for receipts (`crate::reads`) ----

/// Whether a reading passes: it does not miss too much (`receipt_completeness`).
pub(crate) fn passes(state: &AppState, json: &str) -> bool {
    serde_json::from_str::<ParsedReceipt>(json).is_ok_and(|reading| {
        !crate::receipt_completeness::of(&reading, chrono::Utc::now().date_naive())
            .incomplete(state.config.receipt_reading.min_missing)
    })
}

/// The receipt's row in the machine, inferred for one read before it existed.
pub(crate) fn record(
    state: &AppState,
    conn: &rusqlite::Connection,
    id: &str,
) -> rusqlite::Result<Option<reads::Record>> {
    reads::load_receipt(conn, id, |json| passes(state, json))
}

/// One move for a receipt, from where it stands.
pub(crate) fn move_receipt(
    state: &AppState,
    conn: &rusqlite::Connection,
    id: &str,
    event: reads::Event,
) -> Result<(reads::Record, Vec<reads::Effect>), reads::MoveError> {
    let from = record(state, conn, id)?;
    reads::apply(
        conn,
        reads::Kind::Receipt,
        id,
        from,
        event,
        db::server_time_ms(),
    )
}

fn refused(e: reads::MoveError) -> axum::response::Response {
    match e {
        reads::MoveError::Refused(r) => {
            error_response(StatusCode::CONFLICT, r.to_string()).into_response()
        }
        reads::MoveError::Db(e) => {
            error_response(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response()
        }
    }
}

/// The stored picture of a receipt and its MIME type.
fn stored_picture(
    state: &AppState,
    id: &str,
) -> Result<(PathBuf, String), axum::response::Response> {
    let base = db_dir(state);
    let stored = {
        let conn = state.db.get().unwrap();
        picture_paths(&conn, id).ok().flatten()
    };
    let Some((remote_path, archived_path)) = stored else {
        return Err(
            error_response(StatusCode::NOT_FOUND, format!("receipt {id} not found"))
                .into_response(),
        );
    };
    let Some(path) = image_file(&base, remote_path.as_deref(), archived_path.as_deref()) else {
        return Err(
            error_response(StatusCode::NOT_FOUND, "the receipt has no stored image")
                .into_response(),
        );
    };
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_string())
        .unwrap_or_else(|| "jpg".to_string());
    Ok((path.clone(), content_type_for_ext(&ext).to_string()))
}

/// `POST /receipt-pictures/:id/parse`
///
/// Reads a stored receipt again from the start: an older reading (schema v1)
/// or a bad one. Same job as the upload's, on the image already on disk, and
/// the same `202`. A new reading replaces the one it has; a failed read keeps
/// it. `409` while it is being read or once it is confirmed.
pub async fn reparse_receipt_picture(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !is_safe_id(&id) {
        return error_response(StatusCode::BAD_REQUEST, "invalid id").into_response();
    }
    if !state.ai().can_run(maia_read::config::Task::ReceiptOcr) {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "ocr not configured: set a model api key on the server",
        )
        .into_response();
    }
    let (path, mime) = match stored_picture(&state, &id) {
        Ok(found) => found,
        Err(response) => return response,
    };
    if let Err(e) = tokio::fs::metadata(&path).await {
        return error_response(StatusCode::NOT_FOUND, format!("cannot read the image: {e}"))
            .into_response();
    }
    let moved = {
        let conn = state.db.get().unwrap();
        move_receipt(&state, &conn, &id, reads::Event::Enqueue)
    };
    if let Err(e) = moved {
        return refused(e);
    }
    tokio::spawn(run_job(
        state,
        id.clone(),
        path,
        mime,
        reads::Effect::ReadFirst,
        Cause::Reread,
    ));
    (
        StatusCode::ACCEPTED,
        Json(json!({ "id": id, "status": "parsing", "server_time": db::server_time_ms() })),
    )
        .into_response()
}

/// Starts again every receipt a model was at work on when the last server
/// process ended, from the start. Called once at startup. Without a model
/// they are left as they are, for a start that has one.
pub fn resume_unfinished(state: &AppState) {
    if !state.ai().can_run(maia_read::config::Task::ReceiptOcr) {
        return;
    }
    let ids: Vec<String> = {
        let conn = state.db.get().unwrap();
        let mut ids: Vec<String> = reads::busy(&conn, reads::Kind::Receipt)
            .unwrap_or_default()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        // Receipts left on `parsing` by a server older than the machine.
        if let Ok(rows) = maia_read::receipts::with_upload_status(&conn, 4) {
            for (id, _, _) in rows {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        ids
    };
    if !ids.is_empty() {
        tracing::info!(count = ids.len(), "resuming unfinished receipts");
    }
    for id in ids {
        let restarted = {
            let conn = state.db.get().unwrap();
            move_receipt(state, &conn, &id, reads::Event::Restart)
        };
        if let Err(e) = restarted {
            tracing::warn!(id = %id, error = %e, "could not resume the receipt");
            continue;
        }
        match stored_picture(state, &id) {
            Ok((path, mime)) => {
                tokio::spawn(run_job(
                    state.clone(),
                    id,
                    path,
                    mime,
                    reads::Effect::ReadFirst,
                    Cause::Resume,
                ));
            }
            Err(_) => finish_failed(state, &id, "the receipt has no stored image"),
        }
    }
}

/// Reads a receipt for as long as the machine says to: the first models,
/// then the better ones when that reading misses too much and
/// `receipt_ocr.escalate = auto`, or the one model a re-read asked for.
///
/// Waits for a job slot first; the picture is read from disk only then, so a
/// long queue does not hold every picture in memory. Each model call waits
/// for that model's own slot (`ai::ModelSet`), not this job's. Every move
/// goes through the machine, which always ends the job in a resting state,
/// so a client polling `/:id/parse` never hangs on `parsing`.
async fn run_job(
    state: AppState,
    id: String,
    path: PathBuf,
    mime: String,
    first: reads::Effect,
    cause: Cause,
) {
    let place = state.ocr_queue.join(&id);
    // Only a closed semaphore fails, and nothing closes this one.
    let _slot = state.ocr_slots.acquire().await;
    let bytes = match tokio::fs::read(&path).await {
        Ok(bytes) => bytes,
        Err(e) => return finish_failed(&state, &id, &format!("cannot read the image: {e}")),
    };
    let observe = |model: &str, stage: ai::Stage| place.observe(model, stage);
    if let reads::Effect::ReadEach(models) = &first {
        let result = read_each(&state, models, &id, &bytes, &mime, &observe).await;
        if let Err(e) = answered(&state, &id, result) {
            tracing::warn!(id = %id, error = %e, "receipt reading not recorded");
        }
        return;
    }
    let mut effect = first;
    loop {
        use maia_read::config::Task;
        let (task, cause) = match &effect {
            reads::Effect::ReadFirst => {
                let started = {
                    let conn = state.db.get().unwrap();
                    move_receipt(&state, &conn, &id, reads::Event::Start)
                };
                if let Err(e) = started {
                    return tracing::warn!(id = %id, error = %e, "receipt job not started");
                }
                (Ok(Task::ReceiptOcr), cause)
            }
            reads::Effect::ReadBetter | reads::Effect::ReadWith(None) => {
                (Ok(Task::ReceiptOcrBetter), Cause::Escalate)
            }
            reads::Effect::ReadWith(Some(model)) => (Err(model.clone()), Cause::Escalate),
            reads::Effect::Apply | reads::Effect::ReadEach(_) => return,
        };
        tracing::info!(id = %id, bytes = bytes.len(), mime = %mime, ?cause, "reading a receipt");
        let result = match task {
            Ok(task) => read_pipeline(&state, task, &id, &bytes, &mime, cause, &observe).await,
            Err(model) => match vision_chain(&state, &model) {
                Some(chain) => read_once(&state, &chain, &id, &bytes, &mime, cause, &observe).await,
                None => (Err(ai::ChainError::Empty), None),
            },
        };
        if matches!(result.0, Err(ai::ChainError::Empty)) {
            return finish_failed(&state, &id, "no model can read it");
        }
        match answered(&state, &id, result) {
            Ok(effects) => match effects
                .into_iter()
                .find(|e| matches!(e, reads::Effect::ReadBetter))
            {
                Some(next) => effect = next,
                None => return,
            },
            Err(e) => return tracing::warn!(id = %id, error = %e, "receipt reading not recorded"),
        }
    }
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
) -> (
    Result<ai::Generated<ParsedReceipt>, ai::ChainError>,
    Option<String>,
) {
    let run = receipt_readings::Run {
        receipt_id: id.to_string(),
        cause,
        image_bytes: bytes.len(),
        image_mime: mime.to_string(),
    };
    let mut result = chain
        .extract_image_bytes_observed::<ParsedReceipt>(bytes.to_vec(), mime, observe)
        .await;
    // Cleaned before anything reads it: the completeness that decides
    // escalation, the record and the current reading all see the same.
    let fixes = match result.as_mut() {
        Ok(generated) => {
            crate::receipt_normalize::clean(&mut generated.value, chrono::Utc::now().date_naive())
        }
        Err(_) => Vec::new(),
    };
    // The log of attempts is for comparing readings; losing it must not lose
    // the reading.
    let conn = state.db.get().unwrap();
    let row = receipt_readings::record(&conn, &run, &result, &fixes, db::server_time_ms())
        .inspect_err(
            |e| tracing::warn!(id = %id, error = %e, "could not record the reading attempts"),
        )
        .ok()
        .flatten();
    (result, row)
}

/// Reads the picture with [task]'s pipeline. A pipeline of one-model routes
/// is one chain, as before (cool-downs order it). With a two-step route, the
/// routes run one by one, in order, those whose models are ready first, and
/// the first that answers wins; every failure before it is kept with it.
async fn read_pipeline(
    state: &AppState,
    task: maia_read::config::Task,
    id: &str,
    bytes: &[u8],
    mime: &str,
    cause: Cause,
    observe: ai::Observer<'_>,
) -> (
    Result<ai::Generated<ParsedReceipt>, ai::ChainError>,
    Option<String>,
) {
    let ai = state.ai();
    let routes = ai.setup.routes.get(task.key()).cloned().unwrap_or_default();
    if routes.iter().all(|r| r.ocr_model_id.is_none()) {
        return match ai.chain(task) {
            Some(chain) => read_once(state, &chain, id, bytes, mime, cause, observe).await,
            None => (Err(ai::ChainError::Empty), None),
        };
    }
    let ready = |r: &&maia_read::ai_setup::Route| {
        std::iter::once(&r.model_id)
            .chain(r.ocr_model_id.as_ref())
            .all(|m| ai.models.get(m).is_some_and(|m| m.ready()))
    };
    let (mut order, later): (Vec<_>, Vec<_>) = routes.iter().partition(ready);
    order.extend(later);
    let mut failures = Vec::new();
    for route in order {
        let (result, row) = match &route.ocr_model_id {
            None => match vision_chain(state, &route.model_id) {
                Some(chain) => read_once(state, &chain, id, bytes, mime, cause, observe).await,
                None => continue,
            },
            Some(ocr) => {
                let picture = route.with_picture.then_some((bytes, mime));
                read_two_step(
                    state,
                    ocr,
                    &route.model_id,
                    picture,
                    id,
                    bytes,
                    mime,
                    cause,
                    observe,
                )
                .await
            }
        };
        match result {
            Ok(mut generated) => {
                generated.attempts.splice(0..0, failures);
                return (Ok(generated), row);
            }
            Err(ai::ChainError::AllFailed(attempts)) => failures.extend(attempts),
            Err(ai::ChainError::Empty) => {}
        }
    }
    match failures.is_empty() {
        true => (Err(ai::ChainError::Empty), None),
        false => (Err(ai::ChainError::AllFailed(failures)), None),
    }
}

/// A two-step route: [ocr] transcribes the picture, then [extract] fills the
/// schema from that text, seeing the picture too when [picture] is given.
/// Both steps are recorded as one run (`step` `ocr`, then `extract`); a
/// transcript that fails ends the route.
#[allow(clippy::too_many_arguments)]
async fn read_two_step(
    state: &AppState,
    ocr: &str,
    extract: &str,
    picture: Option<(&[u8], &str)>,
    id: &str,
    bytes: &[u8],
    mime: &str,
    cause: Cause,
    observe: ai::Observer<'_>,
) -> (
    Result<ai::Generated<ParsedReceipt>, ai::ChainError>,
    Option<String>,
) {
    let ai = state.ai();
    let (Some(ocr), Some(extract)) = (
        ai.models.get(ocr).filter(|m| m.vision()),
        ai.models.get(extract),
    ) else {
        return (Err(ai::ChainError::Empty), None);
    };
    let transcript = ai::ModelChain::new(vec![ocr.clone()])
        .transcribe_image_observed(
            bytes,
            mime,
            receipt_readings::TRANSCRIBE_INSTRUCTION,
            observe,
        )
        .await;
    let mut result = match &transcript {
        Ok(text) => {
            ai::ModelChain::new(vec![extract.clone()])
                .extract_from_text_observed::<ParsedReceipt>(&text.value, picture, observe)
                .await
        }
        Err(_) => Err(ai::ChainError::Empty),
    };
    let fixes = match result.as_mut() {
        Ok(generated) => {
            crate::receipt_normalize::clean(&mut generated.value, chrono::Utc::now().date_naive())
        }
        Err(_) => Vec::new(),
    };
    let run = receipt_readings::Run {
        receipt_id: id.to_string(),
        cause,
        image_bytes: bytes.len(),
        image_mime: mime.to_string(),
    };
    let conn = state.db.get().unwrap();
    let row = receipt_readings::record_parts(
        &conn,
        &run,
        &[
            receipt_readings::Part::Transcript(&transcript),
            receipt_readings::Part::Reading {
                step: receipt_readings::Step::Extract,
                result: &result,
                fixes: &fixes,
            },
        ],
        db::server_time_ms(),
    )
    .inspect_err(|e| tracing::warn!(id = %id, error = %e, "could not record the reading attempts"))
    .ok()
    .flatten();
    let result = match (transcript, result) {
        (Err(ai::ChainError::AllFailed(attempts)), _) => Err(ai::ChainError::AllFailed(attempts)),
        (Ok(text), Err(ai::ChainError::AllFailed(mut attempts))) => {
            attempts.splice(0..0, text.attempts);
            Err(ai::ChainError::AllFailed(attempts))
        }
        (Ok(text), Ok(mut generated)) => {
            generated.attempts.splice(0..0, text.attempts);
            Ok(generated)
        }
        (_, other) => other,
    };
    (result, row)
}

/// Every model's answer for one receipt, kept as they come: the most
/// complete reading (the first of equals) and every failure.
#[derive(Default)]
struct Survey {
    best: Option<(
        ai::Generated<ParsedReceipt>,
        Option<String>,
        crate::receipt_completeness::Completeness,
    )>,
    failures: Vec<ai::Attempt>,
}

impl Survey {
    fn add(
        &mut self,
        (result, row): (
            Result<ai::Generated<ParsedReceipt>, ai::ChainError>,
            Option<String>,
        ),
        today: chrono::NaiveDate,
    ) {
        match result {
            Ok(generated) => {
                let complete = crate::receipt_completeness::of(&generated.value, today);
                if self
                    .best
                    .as_ref()
                    .is_none_or(|(_, _, b)| complete.better_than(b))
                {
                    self.best = Some((generated, row, complete));
                }
            }
            Err(ai::ChainError::AllFailed(attempts)) => self.failures.extend(attempts),
            Err(ai::ChainError::Empty) => {}
        }
    }

    /// The answer the machine moves on: the best reading, or every failure.
    fn answer(
        self,
    ) -> (
        Result<ai::Generated<ParsedReceipt>, ai::ChainError>,
        Option<String>,
    ) {
        match self.best {
            Some((generated, row, _)) => (Ok(generated), row),
            None if self.failures.is_empty() => (Err(ai::ChainError::Empty), None),
            None => (Err(ai::ChainError::AllFailed(self.failures)), None),
        }
    }
}

/// The model of [id] alone, when it can read images.
fn vision_chain(state: &AppState, id: &str) -> Option<ai::ModelChain> {
    state
        .ai()
        .models
        .get(id)
        .filter(|m| m.vision())
        .map(|m| ai::ModelChain::new(vec![m.clone()]))
}

/// Asks each model in turn, one at a time, every attempt recorded, and answers
/// with the most complete reading of them, or with every failure when none
/// read it. A model that is not a vision model is skipped.
async fn read_each(
    state: &AppState,
    models: &[String],
    id: &str,
    bytes: &[u8],
    mime: &str,
    observe: ai::Observer<'_>,
) -> (
    Result<ai::Generated<ParsedReceipt>, ai::ChainError>,
    Option<String>,
) {
    let today = chrono::Utc::now().date_naive();
    let mut survey = Survey::default();
    for model in models {
        let Some(chain) = vision_chain(state, model) else {
            continue;
        };
        tracing::info!(id = %id, model = %model, "reading a receipt with each model");
        survey.add(
            read_once(state, &chain, id, bytes, mime, Cause::Each, observe).await,
            today,
        );
    }
    survey.answer()
}

/// Reads many receipts with each model, model by model: the first reads every
/// one, then the next, so a local server loads each model once instead of
/// swapping between them for every receipt. Each receipt moves on once every
/// model has read it. One job slot for the whole batch; pictures are read from
/// disk as their turn comes.
async fn run_batch(state: AppState, jobs: Vec<(String, PathBuf, String)>, models: Vec<String>) {
    let places: Vec<_> = jobs
        .iter()
        .map(|(id, _, _)| state.ocr_queue.join(id))
        .collect();
    let _slot = state.ocr_slots.acquire().await;
    let today = chrono::Utc::now().date_naive();
    let mut surveys: Vec<Survey> = jobs.iter().map(|_| Survey::default()).collect();
    let mut unreadable: Vec<Option<String>> = vec![None; jobs.len()];
    for model in &models {
        let Some(chain) = vision_chain(&state, model) else {
            continue;
        };
        tracing::info!(model = %model, receipts = jobs.len(), "reading receipts with one model");
        for (i, (id, path, mime)) in jobs.iter().enumerate() {
            if unreadable[i].is_some() {
                continue;
            }
            let bytes = match tokio::fs::read(path).await {
                Ok(bytes) => bytes,
                Err(e) => {
                    unreadable[i] = Some(format!("cannot read the image: {e}"));
                    continue;
                }
            };
            let observe = |model: &str, stage: ai::Stage| places[i].observe(model, stage);
            surveys[i].add(
                read_once(&state, &chain, id, &bytes, mime, Cause::Each, &observe).await,
                today,
            );
        }
    }
    for (((id, _, _), survey), unreadable) in jobs.iter().zip(surveys).zip(unreadable) {
        if let Some(message) = unreadable {
            finish_failed(&state, id, &message);
        } else if let Err(e) = answered(&state, id, survey.answer()) {
            tracing::warn!(id = %id, error = %e, "receipt reading not recorded");
        }
    }
}

/// Moves the machine on a model's answer. A first reading always becomes
/// current; a later one only when it misses less, and never over the user's
/// correction. The current reading is matched again when it changes.
/// The receipt's readings merged by field trust (the trust of `receipt_ocr`,
/// then of `receipt_ocr_better` for a group it alone sets), recorded as a
/// reading of its own. `None` without trust, or when every group is the most
/// complete reading's own: that reading needs no merge.
fn merged_reading(
    conn: &rusqlite::Connection,
    id: &str,
    today: chrono::NaiveDate,
    now: i64,
) -> Option<(ParsedReceipt, String)> {
    use maia_read::{ai_setup::trust, config::Task};
    let mut groups = trust(conn, Task::ReceiptOcr).ok()?;
    for (group, models) in trust(conn, Task::ReceiptOcrBetter).ok()? {
        groups.entry(group).or_default().extend(models);
    }
    let candidates = receipt_readings::candidates(conn, id, today)
        .inspect_err(|e| tracing::warn!(id = %id, error = %e, "readings not loaded for a merge"))
        .ok()?;
    let merged = crate::receipt_merge::merge(&candidates, &groups, today)?;
    if !merged.needed() {
        return None;
    }
    let row = receipt_readings::record_merge(conn, id, &merged, now)
        .inspect_err(|e| tracing::warn!(id = %id, error = %e, "merged reading not recorded"))
        .ok()?;
    tracing::info!(id = %id, sources = ?merged.sources, "receipt merged by field trust");
    Some((merged.reading, row))
}

fn answered(
    state: &AppState,
    id: &str,
    (result, row): (
        Result<ai::Generated<ParsedReceipt>, ai::ChainError>,
        Option<String>,
    ),
) -> Result<Vec<reads::Effect>, reads::MoveError> {
    let conn = state.db.get().map_err(|e| reads::MoveError::Db(e.into()))?;
    let tx = conn.unchecked_transaction()?;
    let now = db::server_time_ms();
    let from = record(state, &tx, id)?;
    let current: Option<String> = tx
        .query_row(
            "SELECT parsed_json FROM receipts WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let today = chrono::Utc::now().date_naive();
    let of = |json: &str| {
        serde_json::from_str::<ParsedReceipt>(json)
            .ok()
            .map(|r| crate::receipt_completeness::of(&r, today))
    };
    let event = match result {
        Ok(generated) => {
            let corrected =
                from.as_ref().and_then(|r| r.current_reading_id.as_deref()) == Some("corrected");
            // With field trust set, the answer is merged with the other
            // models' latest readings, and the merge is what may become
            // current: a reading only as good as what it is made of, so it
            // replaces the current one unless that is more complete.
            let merged = if corrected {
                None
            } else {
                merged_reading(&tx, id, today, now)
            };
            let (generated, row, merged) = match merged {
                Some((reading, merged_row)) => (
                    ai::Generated {
                        value: reading,
                        model: ai::ModelRef {
                            id: receipt_readings::MERGED.into(),
                            name: "by field trust".into(),
                        },
                        ..generated
                    },
                    Some(merged_row),
                    true,
                ),
                None => (generated, row, false),
            };
            let fresh = crate::receipt_completeness::of(&generated.value, today);
            let better = !corrected
                && current
                    .as_deref()
                    .and_then(of)
                    .is_none_or(|c| fresh.better_than(&c) || (merged && !c.better_than(&fresh)));
            let state_now = from
                .as_ref()
                .map(|r| r.state)
                .unwrap_or(reads::State::Reading);
            let json_text = serde_json::to_string(&generated.value).unwrap_or_default();
            let kept = reads::machine::keeps(state_now, better);
            tracing::info!(id = %id, model = %generated.model, kept, "receipt read");
            if kept {
                tx.execute(
                    "UPDATE receipts SET parsed = 1, parsed_json = ?1, parsed_model = ?2, model_json = NULL, updated_at = ?3
                      WHERE id = ?4",
                    rusqlite::params![json_text, generated.model.to_string(), now, id],
                )?;
                if let Err(e) = crate::matching::after_parse(&tx, id, now) {
                    tracing::warn!(id = %id, error = %e, "receipt matching after a parse failed");
                }
            }
            let settled = if kept { Some(json_text) } else { current };
            let better_models = state.config.receipt_reading.escalate
                == maia_read::config::Escalate::Auto
                && state
                    .ai()
                    .can_run(maia_read::config::Task::ReceiptOcrBetter);
            let event = reads::Event::Answered {
                passes: settled.as_deref().is_some_and(|json| passes(state, json)),
                better: better_models,
            };
            let (moved, effects) = reads::apply(&tx, reads::Kind::Receipt, id, from, event, now)?;
            if kept {
                reads::set_current(&tx, reads::Kind::Receipt, id, row.as_deref(), None, None)?;
            }
            tracing::debug!(id = %id, state = moved.state.as_str(), "receipt moved");
            tx.commit()?;
            return Ok(effects);
        }
        Err(e) => {
            tracing::warn!(id = %id, error = %e, "every model failed to read the receipt");
            reads::set_error(&tx, reads::Kind::Receipt, id, &e.to_string())?;
            let from = from.map(|r| reads::Record {
                last_error: Some(e.to_string()),
                ..r
            });
            (
                reads::Event::AllFailed {
                    current: current.as_deref().map(|json| passes(state, json)),
                },
                from,
            )
        }
    };
    let (event, from) = event;
    let (_, effects) = reads::apply(&tx, reads::Kind::Receipt, id, from, event, now)?;
    tx.commit()?;
    Ok(effects)
}

/// Ends a job that could not read at all, keeping any reading it had.
fn finish_failed(state: &AppState, id: &str, message: &str) {
    tracing::error!(id = %id, error = %message, "receipt parse failed");
    let conn = state.db.get().unwrap();
    let current: Option<String> = conn
        .query_row(
            "SELECT parsed_json FROM receipts WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .ok()
        .flatten();
    let mut from = record(state, &conn, id)
        .ok()
        .flatten()
        .map(|r| reads::Record {
            last_error: Some(message.into()),
            ..r
        });
    // A job that failed before any model was asked never started.
    if from
        .as_ref()
        .is_some_and(|r| r.state == reads::State::Queued)
    {
        match reads::apply(
            &conn,
            reads::Kind::Receipt,
            id,
            from.take(),
            reads::Event::Start,
            db::server_time_ms(),
        ) {
            Ok((started, _)) => {
                from = Some(reads::Record {
                    last_error: Some(message.into()),
                    ..started
                })
            }
            Err(e) => return tracing::warn!(id = %id, error = %e, "receipt failure not recorded"),
        }
    }
    let _ = reads::set_error(&conn, reads::Kind::Receipt, id, message);
    let event = reads::Event::AllFailed {
        current: current.as_deref().map(|json| passes(state, json)),
    };
    if let Err(e) = reads::apply(
        &conn,
        reads::Kind::Receipt,
        id,
        from,
        event,
        db::server_time_ms(),
    ) {
        tracing::warn!(id = %id, error = %e, "receipt failure not recorded");
    }
}

/// `POST /receipt-pictures/:id/read {model?}`
///
/// Reads the receipt again with a better model: the one named (a vision
/// model), else the `tasks.receipt_ocr_better` list. The reading is kept in
/// `receipt_readings` and becomes the current one only when it misses less,
/// never over a correction. Same `202` as a re-read; `409` while it is being
/// read or once it is confirmed.
pub async fn read_with_better_model(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<serde_json::Value>>,
) -> impl IntoResponse {
    if !is_safe_id(&id) {
        return error_response(StatusCode::BAD_REQUEST, "invalid id").into_response();
    }
    let wanted = body
        .as_ref()
        .and_then(|b| b.get("model"))
        .and_then(|m| m.as_str())
        .map(str::to_string);
    match &wanted {
        Some(model_id) => match state.ai().models.get(model_id) {
            Some(m) if m.vision() => {}
            Some(_) => {
                return error_response(
                    StatusCode::BAD_REQUEST,
                    format!("{model_id} cannot read images"),
                )
                .into_response();
            }
            None => {
                return error_response(StatusCode::NOT_FOUND, format!("no model {model_id}"))
                    .into_response();
            }
        },
        None if !state
            .ai()
            .can_run(maia_read::config::Task::ReceiptOcrBetter) =>
        {
            return error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "no better model: add one to the pipeline Read receipts again, in Settings › Models & pipelines",
            )
            .into_response();
        }
        None => {}
    }
    let (path, mime) = match stored_picture(&state, &id) {
        Ok(found) => found,
        Err(response) => return response,
    };
    let moved = {
        let conn = state.db.get().unwrap();
        move_receipt(
            &state,
            &conn,
            &id,
            reads::Event::Reread {
                model: wanted.clone(),
            },
        )
    };
    let effects = match moved {
        Ok((_, effects)) => effects,
        Err(e) => return refused(e),
    };
    let effect = effects
        .into_iter()
        .next()
        .unwrap_or(reads::Effect::ReadWith(wanted));
    tokio::spawn(run_job(
        state,
        id.clone(),
        path,
        mime,
        effect,
        Cause::Escalate,
    ));
    (
        StatusCode::ACCEPTED,
        Json(json!({ "id": id, "status": "parsing", "server_time": db::server_time_ms() })),
    )
        .into_response()
}

/// `POST /receipt-pictures/:id/read-each {models?}`
///
/// Reads the receipt with each of the named vision models in turn, else each
/// of `tasks.receipt_ocr`'s, keeping every answer in `receipt_readings` so
/// they can be compared. The most complete becomes the current reading under
/// the usual rule: always on a first reading, otherwise only when it misses
/// less, never over a correction. `202`; `409` while it is being read or once
/// it is confirmed; `503` with no model to ask.
pub async fn read_with_each_model(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<serde_json::Value>>,
) -> impl IntoResponse {
    if !is_safe_id(&id) {
        return error_response(StatusCode::BAD_REQUEST, "invalid id").into_response();
    }
    let named: Option<Vec<String>> = body
        .as_ref()
        .and_then(|b| b.get("models"))
        .and_then(|m| m.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        });
    let models: Vec<String> = named
        .unwrap_or_else(|| state.ai().ids(maia_read::config::Task::ReceiptOcr))
        .into_iter()
        .filter(|m| state.ai().models.get(m).is_some_and(|m| m.vision()))
        .collect();
    if models.is_empty() {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "no model to read it with: add one to the pipeline Read receipts, in Settings › Models & pipelines",
        )
        .into_response();
    }
    let (path, mime) = match stored_picture(&state, &id) {
        Ok(found) => found,
        Err(response) => return response,
    };
    let moved = {
        let conn = state.db.get().unwrap();
        move_receipt(
            &state,
            &conn,
            &id,
            reads::Event::ReadEach {
                models: models.clone(),
            },
        )
    };
    if let Err(e) = moved {
        return refused(e);
    }
    tokio::spawn(run_job(
        state,
        id.clone(),
        path,
        mime,
        reads::Effect::ReadEach(models.clone()),
        Cause::Each,
    ));
    (
        StatusCode::ACCEPTED,
        Json(json!({ "id": id, "status": "parsing", "models": models, "server_time": db::server_time_ms() })),
    )
        .into_response()
}

/// The models a read with each model asks: the named ones that read images,
/// else `tasks.receipt_ocr`'s; `None` when that leaves none.
fn each_models(state: &AppState, body: Option<&serde_json::Value>) -> Option<Vec<String>> {
    let named: Option<Vec<String>> = body
        .and_then(|b| b.get("models"))
        .and_then(|m| m.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        });
    let models: Vec<String> = named
        .unwrap_or_else(|| state.ai().ids(maia_read::config::Task::ReceiptOcr))
        .into_iter()
        .filter(|m| state.ai().models.get(m).is_some_and(|m| m.vision()))
        .collect();
    (!models.is_empty()).then_some(models)
}

/// `POST /receipt-pictures/read-each {ids, models?}`
///
/// Reads many receipts with each model, model by model ([run_batch]), so a
/// local server loads each model once. Every receipt that can be read moves to
/// Rereading at once; the others are answered in `refused` with why (being
/// read, confirmed, no picture). `202` with `accepted` and `refused`; `503`
/// with no model to ask.
pub async fn read_many_with_each_model(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> impl IntoResponse {
    let Some(models) = each_models(&state, Some(&body)) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "no model to read them with: add one to the pipeline Read receipts, in Settings › Models & pipelines",
        )
        .into_response();
    };
    let ids: Vec<String> = body
        .get("ids")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let mut jobs = Vec::new();
    let mut refused = Vec::new();
    for id in ids {
        if !is_safe_id(&id) {
            refused.push(json!({ "id": id, "error": "invalid id" }));
            continue;
        }
        let Ok((path, mime)) = stored_picture(&state, &id) else {
            refused.push(json!({ "id": id, "error": "the receipt has no stored picture" }));
            continue;
        };
        let moved = {
            let conn = state.db.get().unwrap();
            move_receipt(
                &state,
                &conn,
                &id,
                reads::Event::ReadEach {
                    models: models.clone(),
                },
            )
        };
        match moved {
            Ok(_) => jobs.push((id, path, mime)),
            Err(e) => refused.push(json!({ "id": id, "error": e.to_string() })),
        }
    }
    let accepted: Vec<&String> = jobs.iter().map(|(id, _, _)| id).collect();
    let answer = json!({ "accepted": accepted, "refused": refused, "models": models, "server_time": db::server_time_ms() });
    if !jobs.is_empty() {
        tokio::spawn(run_batch(state, jobs, models));
    }
    (StatusCode::ACCEPTED, Json(answer)).into_response()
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
            return error_response(StatusCode::NOT_FOUND, format!("receipt {id} not found"))
                .into_response();
        }
        Err(e) => {
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
                .into_response();
        }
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
        assert_eq!(
            extension_for_mime("image/png", None),
            ("png".into(), "image/png")
        );
        assert_eq!(
            extension_for_mime("image/jpeg", None),
            ("jpg".into(), "image/jpeg")
        );
        // Parameters are ignored.
        assert_eq!(
            extension_for_mime("image/PNG; charset=binary", None).0,
            "png"
        );
        // Falls back to the filename extension when the mime is unhelpful.
        assert_eq!(extension_for_mime("", Some("receipt.webp")).0, "webp");
        // And to jpg when neither helps.
        assert_eq!(
            extension_for_mime("application/octet-stream", None).0,
            "jpg"
        );
    }

    #[test]
    fn extension_rejects_hostile_filenames() {
        // A traversal attempt in the extension position must not escape.
        let (ext, _) = extension_for_mime("", Some("x../../evil"));
        assert!(is_safe_id(&ext), "unexpected extension {ext}");
    }
}
