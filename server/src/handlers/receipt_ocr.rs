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
    reads::{self, ReadFailure},
    receipt_ocr::ParsedReceipt,
    receipt_readings::{self, Cause},
    server::AppState,
};
use maia_read::ai_setup::ReadKind;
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
    // "Read new receipts" turned off: the picture is kept, unread, for
    // "Read what is left" or Read ▾, and no strategy is needed.
    let read_on_arrival = {
        let conn = state.db.get().unwrap();
        maia_read::workflows::get(&conn, READ_NEW_RECEIPTS)
            .ok()
            .flatten()
            .is_some_and(|w| w.enabled)
    };
    let strategy = automatic(&state);
    if read_on_arrival && strategy.is_none() {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, NO_STRATEGY).into_response();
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

    let Some((bytes, ext, _mime)) = picture else {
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

    // The phone deletes its copy once this answers 202, so it is said only
    // when the picture is stored here.
    let (busy, corrected, stored_here) = {
        let conn = state.db.get().unwrap();
        let live: bool = conn
            .query_row(
                "SELECT deleted_at IS NULL FROM receipts WHERE id = ?1",
                [&id],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None)
            .unwrap_or(false);
        let row = match record(&state, &conn, &id) {
            Ok(row) => row,
            Err(e) => return refused(e.into()),
        };
        (
            row.as_ref().is_some_and(|r| r.state.busy()),
            live && row.is_some_and(|r| r.current_reading_id.as_deref() == Some("corrected")),
            has_picture(&state, &id),
        )
    };
    // Sent again while a model reads it, or after the user corrected it: kept
    // as it is.
    let kept = |status: &str| {
        let now = db::server_time_ms();
        (
            StatusCode::ACCEPTED,
            Json(json!({ "id": id, "status": status, "server_time": now })),
        )
            .into_response()
    };
    let status = if busy { "parsing" } else { "parsed" };
    if (busy || corrected) && stored_here {
        return kept(status);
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
    if !read_on_arrival {
        let conn = state.db.get().unwrap();
        // An unread receipt keeps what it had; only its picture changes.
        return match conn.execute(
            "INSERT INTO receipts (id, local_path, remote_path, upload_status, parsed, created_at, updated_at)
             VALUES (?1, '', ?2, ?3, 0, ?4, ?4)
             ON CONFLICT(id) DO UPDATE SET remote_path = excluded.remote_path,
                                           updated_at = excluded.updated_at,
                                           deleted_at = NULL",
            rusqlite::params![id, relative, UPLOAD_STATUS_UPLOADED, now],
        ) {
            Ok(_) => kept("uploaded"),
            Err(e) => error_response(StatusCode::INTERNAL_SERVER_ERROR, format!("db: {e}"))
                .into_response(),
        };
    }
    if busy || corrected {
        // Its picture was lost; now it is back.
        let conn = state.db.get().unwrap();
        return match conn.execute(
            "UPDATE receipts SET remote_path = ?2, updated_at = ?3 WHERE id = ?1",
            rusqlite::params![id, relative, now],
        ) {
            Ok(_) => kept(status),
            Err(e) => error_response(StatusCode::INTERNAL_SERVER_ERROR, format!("db: {e}"))
                .into_response(),
        };
    }
    // Read by "Read new receipts", which the event wakes.
    let Some(strategy) = strategy else {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, NO_STRATEGY).into_response();
    };
    // The state, the row and the event together: none stands without the
    // others.
    let queued = (|| {
        let conn = state.db.get().map_err(|e| reads::MoveError::Db(e.into()))?;
        let tx = conn.unchecked_transaction()?;
        move_receipt(&state, &tx, &id, reads::Event::Read { strategy })?;
        reads::set_current(&tx, reads::Kind::Receipt, &id, None, None, None)?;
        tx.execute(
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
            rusqlite::params![id, relative, UPLOAD_STATUS_PARSING, now, now],
        )?;
        crate::events::publish(
            &tx,
            &crate::events::Event::signal(UPLOADED).about("receipts", &id),
            now,
        )?;
        tx.commit()?;
        Ok::<_, reads::MoveError>(())
    })();
    match queued {
        Ok(()) => {}
        // Another request queued it meanwhile; its picture is this one.
        Err(reads::MoveError::Refused(_)) => return kept("parsing"),
        Err(e) => return refused(e),
    }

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
            .incomplete(state.ai().setup.reading.min_missing)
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

/// The strategy that reads a receipt as it arrives, when one is chosen and
/// can run.
fn automatic(state: &AppState) -> Option<String> {
    state
        .ai()
        .automatic(ReadKind::Receipt)
        .map(|s| s.id.clone())
}

const NO_STRATEGY: &str = "no strategy reads receipts: choose one in AI › Strategies";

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

/// One receipt a read is for.
pub(crate) struct Job {
    pub(crate) id: String,
    path: PathBuf,
    mime: String,
}

/// `POST /receipt-pictures/:id/parse`
///
/// Reads a stored receipt again with the strategy that reads new receipts.
/// Same `202` as the upload's. A new reading becomes current only when it
/// misses less, never over a correction. `409` while it is being read or once
/// it is confirmed; `503` with no strategy.
pub async fn reparse_receipt_picture(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !is_safe_id(&id) {
        return error_response(StatusCode::BAD_REQUEST, "invalid id").into_response();
    }
    let Some(strategy) = automatic(&state) else {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, NO_STRATEGY).into_response();
    };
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
        move_receipt(&state, &conn, &id, reads::Event::Read { strategy })
    };
    if let Err(e) = moved {
        return refused(e);
    }
    read_and_record(
        state,
        vec![Job {
            id: id.clone(),
            path,
            mime,
        }],
        Cause::Reread,
    );
    (
        StatusCode::ACCEPTED,
        Json(json!({ "id": id, "status": "parsing", "server_time": db::server_time_ms() })),
    )
        .into_response()
}

/// Carries on with every receipt a model was at work on when the last server
/// process ended: the same strategy, from the steps it had not done. Called
/// once at startup.
pub fn resume_unfinished(state: &AppState) {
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
    let mut jobs = Vec::new();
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
            Ok((path, mime)) => jobs.push(Job { id, path, mime }),
            Err(_) => finish(
                state,
                &id,
                Some(ReadFailure::no_picture("the receipt has no stored picture")),
            ),
        }
    }
    if !jobs.is_empty() {
        read_and_record(state.clone(), jobs, Cause::Resume);
    }
}

/// The seeded workflow that reads receipts as they arrive; reads started
/// apart from it (Read ▾, Read again, a restart's resume) are recorded as its
/// runs too.
pub use maia_read::workflows::READ_NEW_RECEIPTS;

/// The signal an upload publishes once its receipt waits to be read.
pub const UPLOADED: &str = "receipt.uploaded";

/// What reading [ids] did, by how each rests now.
fn summary(state: &AppState, ids: &[String]) -> crate::scheduled_reading::KindSummary {
    let mut summary = crate::scheduled_reading::KindSummary {
        chosen: ids.len() as u32,
        ..Default::default()
    };
    let Ok(conn) = state.db.get() else {
        return summary;
    };
    for id in ids {
        let (rests, failure) =
            crate::scheduled_reading::ended(state, &conn, ReadKind::Receipt, id);
        crate::scheduled_reading::tally(&mut summary, rests, failure.as_ref());
    }
    summary
}

/// A read as a step's outcome: whether it read any, and what it did in words.
pub(crate) fn outcome(summary: &crate::scheduled_reading::KindSummary) -> (bool, serde_json::Value) {
    let mut value = serde_json::to_value(summary).unwrap_or_default();
    value["words"] = json!(
        summary
            .words("receipt")
            .unwrap_or_else(|| "No new receipts to read".to_string())
    );
    (summary.read > 0, value)
}

/// The step `read_receipt`: the receipts [ids] that still wait to be read
/// with the strategy they were queued with; every waiting one when [ids] is
/// empty (Run now). One that another read holds, or that is no longer
/// waiting, is left alone. Waits until each rests.
pub(crate) async fn read_new(
    state: &AppState,
    ids: Vec<String>,
) -> crate::scheduled_reading::KindSummary {
    let mut jobs = Vec::new();
    let mut no_picture = Vec::new();
    {
        let Ok(conn) = state.db.get() else {
            return Default::default();
        };
        let waiting: Vec<String> = if ids.is_empty() {
            reads::busy(&conn, reads::Kind::Receipt)
                .unwrap_or_default()
                .into_iter()
                .filter(|(_, r)| r.state == reads::State::Queued)
                .map(|(id, _)| id)
                .collect()
        } else {
            let mut seen = std::collections::HashSet::new();
            ids.into_iter()
                .filter(|id| seen.insert(id.clone()))
                .filter(|id| {
                    record(state, &conn, id)
                        .ok()
                        .flatten()
                        .is_some_and(|r| r.state == reads::State::Queued)
                })
                .collect()
        };
        for id in waiting {
            match stored_picture(state, &id) {
                Ok((path, mime)) => jobs.push(Job { id, path, mime }),
                Err(_) => no_picture.push(id),
            }
        }
    }
    let claimed = claim(state, jobs);
    for id in &no_picture {
        if let Some(_place) = state.ocr_queue.claim(id) {
            finish(
                state,
                id,
                Some(ReadFailure::no_picture("the receipt has no stored picture")),
            );
        }
    }
    let mut ids = claimed.ids();
    ids.extend(no_picture);
    // Each its own read, as when an upload started it: they go at once as
    // far as the job and model slots allow.
    let reads: Vec<_> = claimed
        .jobs
        .into_iter()
        .zip(claimed.places)
        .map(|(job, place)| {
            let one = Claimed {
                jobs: vec![job],
                places: vec![place],
            };
            tokio::spawn(run_claimed(state.clone(), one, Cause::Upload))
        })
        .collect();
    for read in reads {
        if let Err(e) = read.await {
            tracing::warn!(error = %e, "a new receipt's read stopped");
        }
    }
    summary(state, &ids)
}

/// Reads [jobs] apart from the engine, recorded as a run of "Read new
/// receipts" started by `resume` (a restart's) or `read` (by hand). Their
/// places are taken now, before this returns.
fn read_and_record(state: AppState, jobs: Vec<Job>, cause: Cause) {
    let claimed = claim(&state, jobs);
    if claimed.jobs.is_empty() {
        return;
    }
    let trigger = match cause {
        Cause::Resume => "resume",
        _ => "read",
    };
    tokio::spawn(async move {
        let started = db::server_time_ms();
        let ids = claimed.ids();
        run_claimed(state.clone(), claimed, cause).await;
        let (changed, summary) = outcome(&summary(&state, &ids));
        if let Err(e) = crate::workflows::record(
            &state,
            READ_NEW_RECEIPTS,
            trigger,
            started,
            "read_receipt",
            changed,
            summary,
        ) {
            tracing::warn!(error = %format!("{e:#}"), "the receipts' read was not recorded as a run");
        }
    });
}

/// Reads queued receipts with their strategies, step by step: each step
/// reads every receipt that still needs it before the next step starts, so a
/// local server loads each model once for the whole batch. A receipt drops
/// out when its strategy stops (`ai_setup::stops`); each answer may become
/// its current reading at once ([answered]); the steps done are kept, so a
/// restart carries on. One job slot for the batch; pictures are read from
/// disk as their turn comes. Every receipt ends resting ([finish]).
pub(crate) async fn run_strategy(state: AppState, jobs: Vec<Job>, cause: Cause) {
    let claimed = claim(&state, jobs);
    run_claimed(state, claimed, cause).await
}

/// Receipts whose places in the reading queue are held: no other read takes
/// them until these end.
pub(crate) struct Claimed {
    jobs: Vec<Job>,
    places: Vec<crate::reading_queue::Place>,
}

impl Claimed {
    pub(crate) fn ids(&self) -> Vec<String> {
        self.jobs.iter().map(|j| j.id.clone()).collect()
    }
}

/// Takes [jobs]' places in the reading queue; one another read holds is
/// left to it.
pub(crate) fn claim(state: &AppState, jobs: Vec<Job>) -> Claimed {
    let mut claimed = Claimed {
        jobs: Vec::new(),
        places: Vec::new(),
    };
    for job in jobs {
        match state.ocr_queue.claim(&job.id) {
            Some(place) => {
                claimed.jobs.push(job);
                claimed.places.push(place);
            }
            None => tracing::info!(id = %job.id, "receipt left to the read that holds it"),
        }
    }
    claimed
}

async fn run_claimed(state: AppState, claimed: Claimed, cause: Cause) {
    let Claimed { jobs, places } = claimed;
    // Only a closed semaphore fails, and nothing closes this one.
    let _slot = state.ocr_slots.acquire().await;
    let ai = state.ai();
    // Each receipt with its strategy and the steps it has done.
    let mut groups: std::collections::BTreeMap<String, Vec<(usize, Vec<usize>)>> =
        Default::default();
    for (i, job) in jobs.iter().enumerate() {
        let started = {
            let conn = state.db.get().unwrap();
            move_receipt(&state, &conn, &job.id, reads::Event::Start)
        };
        let record = match started {
            Ok((record, _)) => record,
            Err(e) => {
                tracing::warn!(id = %job.id, error = %e, "receipt read not started");
                continue;
            }
        };
        let strategy = record
            .strategy_id
            .filter(|id| ai.setup.strategy(id).is_some())
            .or_else(|| automatic(&state));
        match strategy {
            Some(strategy) => groups
                .entry(strategy)
                .or_default()
                .push((i, record.steps_done)),
            None => finish(&state, &job.id, Some(ReadFailure::no_strategy(NO_STRATEGY))),
        }
    }
    for (strategy_id, members) in groups {
        let Some(strategy) = ai.setup.strategy(&strategy_id) else {
            continue;
        };
        let mut open: Vec<bool> = vec![true; members.len()];
        let mut answered_any = vec![false; members.len()];
        let mut failed: Vec<Vec<reads::failure::Attempt>> = vec![Vec::new(); members.len()];
        let mut resting: Vec<Vec<crate::ai_setup::Resting>> = vec![Vec::new(); members.len()];
        let mut not_saved: Vec<Option<String>> = vec![None; members.len()];
        let mut no_picture: Vec<Option<String>> = vec![None; members.len()];
        for (position, route) in ai.steps(strategy, &[]) {
            tracing::info!(strategy = %strategy.name, step = position, model = %route.model_id, "reading receipts with one step");
            for (m, (i, done)) in members.iter().enumerate() {
                if !open[m] || done.contains(&position) {
                    continue;
                }
                let job = &jobs[*i];
                // Asked by hand, a resting model is tried all the same.
                if cause != Cause::Reread
                    && let Some(rest) = ai.rested(&route).await
                {
                    tracing::info!(id = %job.id, model = %rest.model_id, until = ?rest.until, "step skipped: its model is resting");
                    resting[m].push(rest);
                    continue;
                }
                let bytes = match tokio::fs::read(&job.path).await {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        no_picture[m] = Some(format!("cannot read the picture: {e}"));
                        open[m] = false;
                        continue;
                    }
                };
                let observe = |model: &str, stage: ai::Stage| places[*i].observe(model, stage);
                tracing::info!(id = %job.id, bytes = bytes.len(), ?cause, "reading a receipt");
                let (result, row) =
                    read_route(&state, &route, &job.id, &bytes, &job.mime, cause, &observe).await;
                let ok = match &result {
                    Ok(_) => true,
                    Err(e) => {
                        failed[m].extend(reads::failure::attempts(e));
                        false
                    }
                };
                let (ok, passes) = match answered(&state, &job.id, result, row) {
                    Ok(passes) => (ok, passes.unwrap_or(false)),
                    Err(e) => {
                        tracing::error!(id = %job.id, error = %e, "receipt reading not saved");
                        not_saved[m] = Some(e.to_string());
                        (false, false)
                    }
                };
                answered_any[m] |= ok;
                let marked = state
                    .db
                    .get()
                    .map_err(anyhow::Error::from)
                    .and_then(|conn| {
                        Ok(reads::step_done(
                            &conn,
                            reads::Kind::Receipt,
                            &job.id,
                            position,
                        )?)
                    });
                if let Err(e) = marked {
                    tracing::warn!(id = %job.id, error = %e, "step not marked as done");
                }
                if crate::ai_setup::stops(strategy.logic, ok, passes) {
                    open[m] = false;
                }
            }
        }
        for (m, (i, _)) in members.iter().enumerate() {
            let failure = (!answered_any[m]).then(|| match no_picture[m].take() {
                Some(why) => ReadFailure::no_picture(why),
                None => match not_saved[m].take() {
                    Some(why) => ReadFailure::not_saved(why),
                    None => ReadFailure::unread(
                        std::mem::take(&mut failed[m]),
                        std::mem::take(&mut resting[m]),
                    ),
                },
            });
            finish(&state, &jobs[*i].id, failure);
        }
    }
}

/// One step of a strategy over the picture: one model, or two steps
/// (transcribe, then fill). `Empty` when its models cannot run.
#[allow(clippy::too_many_arguments)]
async fn read_route(
    state: &AppState,
    route: &maia_read::ai_setup::Route,
    id: &str,
    bytes: &[u8],
    mime: &str,
    cause: Cause,
    observe: ai::Observer<'_>,
) -> (
    Result<ai::Generated<ParsedReceipt>, ai::ChainError>,
    Option<String>,
) {
    match &route.ocr_model_id {
        None => match vision_chain(state, &route.model_id) {
            Some(chain) => read_once(state, &chain, id, bytes, mime, cause, observe).await,
            None => (Err(ai::ChainError::Empty), None),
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
    // whether the strategy goes on, the record and the current reading all
    // see the same.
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

/// The model of [id] alone, when it can read images.
fn vision_chain(state: &AppState, id: &str) -> Option<ai::ModelChain> {
    state
        .ai()
        .models
        .get(id)
        .filter(|m| m.vision())
        .map(|m| ai::ModelChain::new(vec![m.clone()]))
}

/// The receipt's readings merged by field trust, recorded as a reading of
/// its own. `None` without trust, or when every group is the most complete
/// reading's own: that reading needs no merge.
fn merged_reading(
    conn: &rusqlite::Connection,
    id: &str,
    today: chrono::NaiveDate,
    now: i64,
) -> Option<(ParsedReceipt, String)> {
    use maia_read::{ai_setup::trust, config::Task};
    let groups = trust(conn, Task::ReceiptOcr).ok()?;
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

/// Takes one step's answer. It becomes the current reading when the receipt
/// has none, otherwise only when it misses less, and never over the user's
/// correction; the current reading is matched again when it changes. With
/// field trust set, the answer merged with the other models' latest readings
/// is what competes, and it wins unless the current one misses more. Returns
/// whether the current reading passes now, `None` when there is none.
fn answered(
    state: &AppState,
    id: &str,
    result: Result<ai::Generated<ParsedReceipt>, ai::ChainError>,
    row: Option<String>,
) -> Result<Option<bool>, reads::MoveError> {
    let conn = state.db.get().map_err(|e| reads::MoveError::Db(e.into()))?;
    let tx = conn.unchecked_transaction()?;
    let now = db::server_time_ms();
    let current: Option<String> = tx
        .query_row(
            "SELECT parsed_json FROM receipts WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let Ok(generated) = result else {
        return Ok(current.as_deref().map(|json| passes(state, json)));
    };
    let from = record(state, &tx, id)?;
    let today = chrono::Utc::now().date_naive();
    let of = |json: &str| {
        serde_json::from_str::<ParsedReceipt>(json)
            .ok()
            .map(|r| crate::receipt_completeness::of(&r, today))
    };
    let corrected =
        from.as_ref().and_then(|r| r.current_reading_id.as_deref()) == Some("corrected");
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
    let json_text = serde_json::to_string(&generated.value).unwrap_or_default();
    let kept = reads::machine::keeps(current.is_some(), better);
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
        reads::set_current(&tx, reads::Kind::Receipt, id, row.as_deref(), None, None)?;
    }
    tx.commit()?;
    let settled = if kept { Some(json_text) } else { current };
    Ok(settled.as_deref().map(|json| passes(state, json)))
}

/// Ends a receipt's read: it rests by the reading it has now. [failure]: why
/// no step answered; `None` when one did.
fn finish(state: &AppState, id: &str, failure: Option<ReadFailure>) {
    if let Some(failure) = &failure {
        tracing::warn!(id = %id, error = %failure.summary, "no step read the receipt");
    }
    let conn = state.db.get().unwrap();
    let current: Option<String> = conn
        .query_row(
            "SELECT parsed_json FROM receipts WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .ok()
        .flatten();
    let mut from = record(state, &conn, id).ok().flatten();
    // A read that ended before its job started.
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
            Ok((started, _)) => from = Some(started),
            Err(e) => return tracing::warn!(id = %id, error = %e, "receipt read not finished"),
        }
    }
    let from = from.map(|r| reads::Record {
        last_failure: failure,
        ..r
    });
    let event = reads::Event::Finished {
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
        tracing::warn!(id = %id, error = %e, "receipt read not finished");
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadWith {
    ids: Vec<String>,
    /// An `ai_strategies` id; the one that reads new receipts when absent.
    strategy: Option<String>,
}

/// `POST /receipt-pictures/read {ids, strategy?}`
///
/// Reads receipts with a strategy, step by step ([run_strategy]). Every
/// receipt that can be read is queued at once; the others come back in
/// `refused` with why (being read, confirmed, no picture). A new reading
/// becomes current only when the receipt has none or it misses less, never
/// over a correction. `202` with `accepted` and `refused`; `404` for an
/// unknown strategy or one that reads statements; `503` when none of its
/// steps can run.
pub async fn read_receipts(
    State(state): State<AppState>,
    Json(body): Json<ReadWith>,
) -> impl IntoResponse {
    let Some(strategy) = body.strategy.or_else(|| automatic(&state)) else {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, NO_STRATEGY).into_response();
    };
    let ai = state.ai();
    let Some(found) = ai
        .setup
        .strategy(&strategy)
        .filter(|s| s.kind == ReadKind::Receipt)
    else {
        return error_response(
            StatusCode::NOT_FOUND,
            format!("no receipt strategy {strategy}"),
        )
        .into_response();
    };
    if !ai.can_run(found) {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            format!(
                "no step of {} can run: its models are off or missing",
                found.name
            ),
        )
        .into_response();
    }
    let (jobs, refused) = queue_receipts(&state, body.ids, &strategy);
    let refused: Vec<serde_json::Value> = refused
        .into_iter()
        .map(|(id, error)| json!({ "id": id, "error": error }))
        .collect();
    let accepted: Vec<&String> = jobs.iter().map(|j| &j.id).collect();
    let answer = json!({ "accepted": accepted, "refused": refused, "strategy": found.name, "server_time": db::server_time_ms() });
    if !jobs.is_empty() {
        read_and_record(state.clone(), jobs, Cause::Reread);
    }
    (StatusCode::ACCEPTED, Json(answer)).into_response()
}

/// Queues each of [ids] to be read with [strategy]: the jobs to hand to
/// [run_strategy], and those refused with why (no picture, being read,
/// confirmed).
pub(crate) fn queue_receipts(
    state: &AppState,
    ids: Vec<String>,
    strategy: &str,
) -> (Vec<Job>, Vec<(String, String)>) {
    let mut jobs = Vec::new();
    let mut refused = Vec::new();
    for id in ids {
        if !is_safe_id(&id) {
            refused.push((id, "invalid id".to_string()));
            continue;
        }
        let Ok((path, mime)) = stored_picture(state, &id) else {
            refused.push((id, "the receipt has no stored picture".to_string()));
            continue;
        };
        let moved = {
            let conn = state.db.get().unwrap();
            move_receipt(
                state,
                &conn,
                &id,
                reads::Event::Read {
                    strategy: strategy.to_string(),
                },
            )
        };
        match moved {
            Ok(_) => jobs.push(Job { id, path, mime }),
            Err(e) => refused.push((id, e.to_string())),
        }
    }
    (jobs, refused)
}

/// Whether a stored picture of receipt [id] is where it was.
pub(crate) fn has_picture(state: &AppState, id: &str) -> bool {
    stored_picture(state, id).is_ok_and(|(path, _)| path.is_file())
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
        f.sync_all().await?;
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
