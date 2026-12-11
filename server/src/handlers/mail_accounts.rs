//! The Outlook and Gmail accounts: listing, connecting and disconnecting.
//! The work is in [`crate::mail_accounts`].

use std::net::SocketAddr;

use axum::{
    Json, Router,
    extract::{ConnectInfo, Path, Query, Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::matching::{ApiError, error, internal};
use crate::{
    mail_accounts::{self, CALLBACK_PATH, Callback, provider::Provider},
    server::AppState,
};

/// Every mail route goes in here: the server listens on the network for the
/// phone, whose key must not open the mailbox.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/mail-accounts", get(list))
        .route("/mail-accounts/connect", post(connect))
        .route("/mail-accounts/:id", delete(disconnect))
        .route(CALLBACK_PATH, get(callback))
        .route_layer(middleware::from_fn(this_machine_only))
}

async fn this_machine_only(request: Request, next: Next) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip().to_canonical());
    if peer.is_some_and(|ip| ip.is_loopback()) {
        return next.run(request).await;
    }
    error(
        StatusCode::FORBIDDEN,
        "mail is only available on the computer maia runs on",
    )
    .into_response()
}

async fn list(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let accounts = maia_read::mail::accounts(&conn).map_err(internal)?;
    // Which providers have a client id, so can be connected to.
    let ready: Map<String, Value> = Provider::ALL
        .into_iter()
        .map(|p| {
            (
                p.as_str().to_string(),
                json!(state.accounts.client(p).is_some()),
            )
        })
        .collect();
    Ok(Json(json!({ "accounts": accounts, "ready": ready })))
}

#[derive(Deserialize)]
struct Connect {
    provider: Provider,
}

/// Answers with the address to open in the browser.
async fn connect(
    State(state): State<AppState>,
    Json(request): Json<Connect>,
) -> Result<Json<Value>, ApiError> {
    let provider = request.provider;
    match state
        .accounts
        .start(provider, state.config.port())
        .map_err(internal)?
    {
        Some(url) => Ok(Json(json!({ "url": url }))),
        None => Err(error(
            StatusCode::CONFLICT,
            format!("add maia's {} client id in Settings first", provider.name()),
        )),
    }
}

async fn disconnect(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    if mail_accounts::disconnect(&state, &id)
        .await
        .map_err(internal)?
    {
        Ok(Json(json!({ "id": id })))
    } else {
        Err(error(StatusCode::NOT_FOUND, "mail account not found"))
    }
}

/// Where the provider sends the browser, which has no sync key: `auth` lets it
/// through, and the sign-in's one-time `state` stands in for the key.
async fn callback(State(state): State<AppState>, Query(callback): Query<Callback>) -> Response {
    let (status, title, text) = match mail_accounts::finish(&state, callback).await {
        Ok(address) => (
            StatusCode::OK,
            "Connected",
            format!("{address} is connected to maia."),
        ),
        Err(why) => (
            StatusCode::BAD_REQUEST,
            "Not connected",
            format!("{why} You can try again from maia."),
        ),
    };
    let page = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>maia: {title}</title>\
         <style>body{{font:16px system-ui;max-width:32rem;margin:20vh auto;padding:0 1rem;color-scheme:light dark}}</style>\
         <h1>{title}</h1><p>{}</p><p>You can close this page.</p></html>",
        escape(&text)
    );
    let headers = [
        (header::CONTENT_TYPE, "text/html; charset=utf-8"),
        (header::CACHE_CONTROL, "no-store"),
        // The address still holds the code.
        (header::REFERRER_POLICY, "no-referrer"),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; style-src 'unsafe-inline'",
        ),
    ];
    (status, headers, page).into_response()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
