use axum::{Json, http::StatusCode, response::IntoResponse};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ErrorBody {
    pub message: String,
}

pub fn error_response(status: StatusCode, message: impl Into<String>) -> impl IntoResponse {
    let body = ErrorBody {
        message: message.into(),
    };
    (status, Json(body))
}
