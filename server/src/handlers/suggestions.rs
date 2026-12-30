//! `/suggestions`: what the matchers propose, to accept or reject. The rules
//! are in [`crate::suggestions`]; see `context/receipts/suggestions.md`.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::matching::{ApiError, error, internal};
use crate::{
    db,
    server::AppState,
    suggestions::{self, Filter, Page, Refusal},
};

fn refused(e: Refusal) -> ApiError {
    let status = match &e {
        Refusal::NotFound => StatusCode::NOT_FOUND,
        Refusal::NotOpen { .. } => StatusCode::CONFLICT,
        Refusal::Refused(_) => StatusCode::BAD_REQUEST,
        Refusal::Db(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    error(status, e.to_string())
}

/// `GET /suggestions?kind&state&origin&page&perPage`: open ones unless
/// `state` says (`all` for every one), newest first; open ones whose target
/// is gone or done are marked stale first.
pub async fn list(
    State(state): State<AppState>,
    Query(filter): Query<Filter>,
) -> Result<Json<Page>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    suggestions::sweep(&conn, db::server_time_ms()).map_err(internal)?;
    Ok(Json(suggestions::list(&conn, &filter).map_err(internal)?))
}

/// One decision in its own transaction; a refusal leaves nothing behind but
/// a suggestion found stale.
fn decide(
    state: &AppState,
    id: &str,
    accept: bool,
    made: Option<&str>,
) -> Result<Option<usize>, Refusal> {
    let conn = state.db.get().map_err(|e| Refusal::Db(e.into()))?;
    let tx = conn.unchecked_transaction()?;
    let now = db::server_time_ms();
    let out = if accept {
        suggestions::accept(&tx, id, made, now)
    } else {
        suggestions::reject(&tx, id, now).map(|_| None)
    };
    match out {
        Ok(priced) => {
            tx.commit()?;
            Ok(priced)
        }
        // Found stale: that much is kept.
        Err(e @ Refusal::NotOpen { .. }) => {
            tx.commit()?;
            Err(e)
        }
        Err(e) => Err(e),
    }
}

fn answer(state: &AppState, id: &str, priced: Option<usize>) -> Result<Json<Value>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let s = suggestions::get(&conn, id)
        .map_err(internal)?
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "no such suggestion"))?;
    let mut body = json!({ "suggestion": s });
    if let Some(n) = priced {
        body["priced"] = json!(n);
    }
    Ok(Json(body))
}

/// What accepting a new ingredient made: `{ingredientId}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Made {
    #[serde(default)]
    pub ingredient_id: Option<String>,
}

/// `POST /suggestions/:id/accept {ingredientId?}`: does what it proposes,
/// as the manual route would; a new ingredient needs the one the form made.
/// `409` when it is not open (or was found stale now).
pub async fn accept(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<Made>>,
) -> Result<Json<Value>, ApiError> {
    let made = body.and_then(|Json(m)| m.ingredient_id);
    let priced = decide(&state, &id, true, made.as_deref()).map_err(refused)?;
    answer(&state, &id, priced)
}

/// `POST /suggestions/:id/reject`: kept, never suggested again.
pub async fn reject(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    decide(&state, &id, false, None).map_err(refused)?;
    answer(&state, &id, None)
}

#[derive(Debug, Default, Deserialize)]
pub struct Decisions {
    #[serde(default)]
    pub accept: Vec<String>,
    #[serde(default)]
    pub reject: Vec<String>,
}

/// `POST /suggestions/decide {accept, reject}`: each on its own, so one
/// refused stops none of the others; answers what was done and what was
/// refused, and why.
pub async fn decide_many(
    State(state): State<AppState>,
    Json(body): Json<Decisions>,
) -> Result<Json<Value>, ApiError> {
    let mut accepted = Vec::new();
    let mut rejected = Vec::new();
    let mut refused_ = Vec::new();
    let mut priced = 0;
    for (ids, accept) in [(&body.accept, true), (&body.reject, false)] {
        for id in ids {
            match decide(&state, id, accept, None) {
                Ok(p) => {
                    priced += p.unwrap_or(0);
                    if accept { &mut accepted } else { &mut rejected }.push(id.clone());
                }
                Err(Refusal::Db(e)) => return Err(internal(e)),
                Err(e) => {
                    let (status, Json(why)) = refused(e);
                    refused_.push(
                        json!({ "id": id, "status": status.as_u16(), "message": why.message }),
                    );
                }
            }
        }
    }
    Ok(Json(json!({
        "accepted": accepted,
        "rejected": rejected,
        "refused": refused_,
        "priced": priced,
    })))
}

#[cfg(test)]
mod tests;

/// The matchers' settings: `{openFoodFacts}`, whether products are searched
/// for on Open Food Facts by name (`lookup_openfoodfacts`).
#[derive(Debug, serde::Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub open_food_facts: bool,
}

/// `GET /suggestions/settings`.
pub async fn settings(State(state): State<AppState>) -> Result<Json<Settings>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    Ok(Json(Settings {
        open_food_facts: crate::openfoodfacts::lookup_enabled(&conn).map_err(internal)?,
    }))
}

/// `PUT /suggestions/settings`.
pub async fn set_settings(
    State(state): State<AppState>,
    Json(body): Json<Settings>,
) -> Result<Json<Settings>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    crate::openfoodfacts::set_lookup_enabled(&conn, body.open_food_facts).map_err(internal)?;
    Ok(Json(body))
}
