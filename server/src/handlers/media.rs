use std::path::PathBuf;

use axum::{
    body::Body,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};

use crate::server::AppState;

pub async fn get_image(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if !is_safe_id(&id) {
        return (
            StatusCode::BAD_REQUEST,
            axum::Json(serde_json::json!({"message":"invalid id"})),
        )
            .into_response();
    }
    let path = state.config.media_dir.join(format!("{id}.jpg"));
    serve_file(path, "image/jpeg").await
}

pub async fn get_video(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if !is_safe_id(&id) {
        return (
            StatusCode::BAD_REQUEST,
            axum::Json(serde_json::json!({"message":"invalid id"})),
        )
            .into_response();
    }
    let path = state.config.media_dir.join(format!("{id}.mp4"));
    serve_file(path, "video/mp4").await
}

pub async fn get_media(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if id.ends_with(".jpg") {
        let base = id.trim_end_matches(".jpg");
        if !is_safe_id(base) {
            return (
                StatusCode::BAD_REQUEST,
                axum::Json(serde_json::json!({"message":"invalid id"})),
            )
                .into_response();
        }
        let path = state.config.media_dir.join(format!("{base}.jpg"));
        return serve_file(path, "image/jpeg").await;
    } else if id.ends_with(".mp4") {
        let base = id.trim_end_matches(".mp4");
        if !is_safe_id(base) {
            return (
                StatusCode::BAD_REQUEST,
                axum::Json(serde_json::json!({"message":"invalid id"})),
            )
                .into_response();
        }
        let path = state.config.media_dir.join(format!("{base}.mp4"));
        return serve_file(path, "video/mp4").await;
    }
    (
        StatusCode::NOT_FOUND,
        axum::Json(serde_json::json!({"message":"not found"})),
    )
        .into_response()
}

pub(crate) async fn serve_file(path: PathBuf, content_type: &str) -> Response {
    match tokio::fs::read(&path).await {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, content_type)
            .body(Body::from(bytes))
            .unwrap(),
        Err(_) => (
            StatusCode::NOT_FOUND,
            axum::Json(serde_json::json!({"message":"not found"})),
        )
            .into_response(),
    }
}

/// Rejects ids that could escape their directory when used as a path segment.
pub(crate) fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_' || c == '.')
}

/// Content type for a file extension, used when serving stored receipts.
pub(crate) fn content_type_for_ext(ext: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "heif" => "image/heif",
        _ => "application/octet-stream",
    }
}
