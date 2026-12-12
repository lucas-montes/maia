//! The phone's backups: `POST /backup` keeps each one (`crate::phone_backups`),
//! `GET /backup/latest` hands back the newest, and `GET`/`PUT /backup/keep`
//! is how many are kept.

use axum::{
    Json,
    body::Body,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;

use crate::phone_backups;
use crate::server::AppState;

/// Name the newest backup is downloaded as.
const DOWNLOAD_NAME: &str = "fitfat-backup.json.gz";

/// Stores the compressed JSON backup uploaded by the phone as a new entry in
/// the history, and prunes past the keep count.
pub async fn post_backup(State(state): State<AppState>, body: axum::body::Bytes) -> Response {
    let received_at = crate::db::server_time_ms();
    let task_state = state.clone();
    let bytes = body.len();
    // Unpacking a large archive to count its rows is blocking work.
    let stored = tokio::task::spawn_blocking(move || {
        let conn = task_state.db.get()?;
        phone_backups::store(&conn, &task_state.config.db_path, &body, received_at)
    })
    .await;
    let stored = match stored {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("storing backup: {e}"),
            );
        }
        Err(e) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("storing backup: {e}"),
            );
        }
    };
    tracing::info!(bytes, file = %stored.file.display(), error = ?stored.summary.error, "stored backup");
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "server_time": received_at,
            "bytes": bytes,
            "id": stored.id,
        })),
    )
        .into_response()
}

/// Returns the most recently stored backup, if any.
pub async fn get_backup(State(state): State<AppState>) -> Response {
    let latest = match state
        .db
        .get()
        .map_err(|e| e.to_string())
        .and_then(|conn| phone_backups::latest_file(&conn).map_err(|e| e.to_string()))
    {
        Ok(Some(file)) => file,
        Ok(None) => return error(StatusCode::NOT_FOUND, "no backup"),
        Err(e) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("reading backup: {e}"),
            );
        }
    };
    match tokio::fs::read(&latest).await {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/gzip")
            .header(
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{DOWNLOAD_NAME}\""),
            )
            .body(Body::from(bytes))
            .expect("static response is well formed"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            error(StatusCode::NOT_FOUND, "the newest backup's file is missing")
        }
        Err(e) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("reading backup: {e}"),
        ),
    }
}

#[derive(Deserialize)]
pub struct Keep {
    count: i64,
}

/// `GET /backup/keep`: `{count}`, how many backups are kept.
pub async fn get_keep(State(state): State<AppState>) -> Response {
    match state
        .db
        .get()
        .map_err(|e| e.to_string())
        .and_then(|conn| phone_backups::keep(&conn).map_err(|e| e.to_string()))
    {
        Ok(count) => Json(serde_json::json!({ "count": count })).into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

/// `PUT /backup/keep {count}`: 1 to 365; older backups go at once.
/// Answers `{count, removed}`.
pub async fn put_keep(State(state): State<AppState>, Json(body): Json<Keep>) -> Response {
    let conn = match state.db.get() {
        Ok(c) => c,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    match phone_backups::set_keep(&conn, body.count) {
        Ok(true) => {}
        Ok(false) => {
            return error(
                StatusCode::BAD_REQUEST,
                &format!("keep 1 to {} backups", phone_backups::MAX_KEEP),
            );
        }
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
    match phone_backups::prune(&conn) {
        Ok(removed) => {
            Json(serde_json::json!({ "count": body.count, "removed": removed })).into_response()
        }
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(serde_json::json!({ "message": message }))).into_response()
}
