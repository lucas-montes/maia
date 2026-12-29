//! `/history`: what changed, who changed it and when, from the event log.
//! The reads are [`maia_read::history`].

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use maia_read::history::{self, Filter, Page};

use super::matching::{ApiError, error, internal};
use crate::server::AppState;

/// The tables an item's history can be asked for.
const ITEMS: [&str; 6] = [
    "receipts",
    "products",
    "ingredients",
    "stores",
    "transactions",
    "bank_statements",
];

/// `GET /history?subject&kind&actor&model&from&to&class&page&perPage`: every
/// change, newest first (`kind` ending in `.` is every kind of a subject;
/// `class` `signal` or `all` for more than changes), with the kinds and
/// models the filters can choose from.
pub async fn list(
    State(state): State<AppState>,
    Query(filter): Query<Filter>,
) -> Result<Json<Page>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    Ok(Json(history::list(&conn, &filter).map_err(internal)?))
}

/// `GET /history/:table/:id`, with the same filters: one item's history,
/// including what receipts did to it.
pub async fn of_item(
    State(state): State<AppState>,
    Path((table, id)): Path<(String, String)>,
    Query(filter): Query<Filter>,
) -> Result<Json<Page>, ApiError> {
    if !ITEMS.contains(&table.as_str()) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            format!("no history for “{table}”; one of {}", ITEMS.join(", ")),
        ));
    }
    let conn = state.db.get().map_err(internal)?;
    Ok(Json(
        history::of_item(&conn, &table, &id, &filter).map_err(internal)?,
    ))
}
