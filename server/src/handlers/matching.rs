//! The receipt's page and every action on it (`crate::matching`).
//!
//! `GET /receipt-pictures/:id/matching` is what the desktop's receipt page
//! shows: the reading, the store and what to do about it, the transaction and
//! its candidates, each line and its ingredient, and every change the receipt
//! made, each with what it points at so the page can open it. The other
//! routes are the page's actions; each runs in one database transaction and
//! records its effect, so it can be undone from the same page.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    db,
    error::ErrorBody,
    handlers::attempts_json,
    matching::{self, MANUAL, effects, products, stores, transactions},
    receipt_checks,
    receipt_ocr::ParsedReceipt,
    receipt_readings,
    server::AppState,
};

pub(super) type ApiError = (StatusCode, Json<ErrorBody>);

pub(super) fn error(status: StatusCode, message: impl Into<String>) -> ApiError {
    (
        status,
        Json(ErrorBody {
            message: message.into(),
        }),
    )
}

pub(super) fn internal(e: impl std::fmt::Display) -> ApiError {
    error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

pub(super) fn bad(e: impl std::fmt::Display) -> ApiError {
    error(StatusCode::BAD_REQUEST, e.to_string())
}

/// Who an accept says decided: the user, or the user taking the AI's proposal.
pub fn decided_by(source: Option<&str>) -> Result<&'static str, ApiError> {
    match source {
        None | Some("manual") => Ok(MANUAL),
        Some("ai") => Ok(matching::AI),
        Some(other) => Err(bad(format!("source must be manual or ai, not {other}"))),
    }
}

/// The model to file an accept under: only an AI accept has one, and a blank
/// value is none.
pub fn proposed_by(source: &str, model: Option<&str>) -> Option<String> {
    (source == matching::AI)
        .then(|| {
            model
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(str::to_owned)
        })
        .flatten()
}

pub(super) fn ensure_receipt(conn: &rusqlite::Connection, id: &str) -> Result<(), ApiError> {
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM receipts WHERE id = ?1 AND deleted_at IS NULL)",
            rusqlite::params![id],
            |r| r.get(0),
        )
        .map_err(internal)?;
    if exists {
        Ok(())
    } else {
        Err(error(
            StatusCode::NOT_FOUND,
            format!("receipt {id} not found"),
        ))
    }
}

/// An effect with what its target is called now, and whether it still exists.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectView {
    #[serde(flatten)]
    pub effect: effects::Effect,
    pub target_label: Option<String>,
    pub target_live: bool,
}

pub(super) fn describe(
    conn: &rusqlite::Connection,
    e: effects::Effect,
) -> rusqlite::Result<EffectView> {
    use rusqlite::OptionalExtension;
    let (label, live): (Option<String>, bool) = match e.target_table.as_str() {
        "stores" => conn
            .query_row(
                "SELECT name, deleted_at IS NULL FROM stores WHERE id = ?1",
                rusqlite::params![e.target_id],
                |r| Ok((Some(r.get(0)?), r.get(1)?)),
            )
            .optional()?
            .unwrap_or((None, false)),
        "transactions" => conn
            .query_row(
                "SELECT COALESCE(NULLIF(note, ''), category, type) || ' · ' || printf('%.2f', amount) || ' ' || currency_code,
                        deleted_at IS NULL
                 FROM transactions WHERE id = ?1",
                rusqlite::params![e.target_id],
                |r| Ok((Some(r.get(0)?), r.get(1)?)),
            )
            .optional()?
            .unwrap_or((None, false)),
        "ingredient_prices" => conn
            .query_row(
                "SELECT i.name || ' · ' || printf('%.2f', p.price) || ' ' || p.currency_code, p.deleted_at IS NULL
                 FROM ingredient_prices p JOIN ingredients i ON i.id = p.ingredient_id WHERE p.id = ?1",
                rusqlite::params![e.target_id],
                |r| Ok((Some(r.get(0)?), r.get(1)?)),
            )
            .optional()?
            .unwrap_or((None, false)),
        "store_aliases" => (Some(e.target_id.clone()), true),
        "product_keys" => (
            e.after.get("printed").and_then(Value::as_str).map(str::to_string),
            true,
        ),
        _ => (None, false),
    };
    Ok(EffectView {
        effect: e,
        target_label: label,
        target_live: live,
    })
}

/// The strategies a receipt can be read with, for the page's Read menu:
/// each with whether one of its steps can run and whether it reads new
/// receipts; and how much a reading may miss.
pub(super) fn reading_strategies(state: &AppState) -> Value {
    let ai = state.ai();
    let automatic = ai.setup.automatic.receipt.clone();
    let strategies: Vec<Value> = ai
        .setup
        .strategies
        .iter()
        .filter(|s| s.kind == maia_read::ai_setup::ReadKind::Receipt)
        .map(|s| {
            json!({
                "id": s.id, "name": s.name, "logic": s.logic,
                "available": ai.can_run(s), "automatic": automatic.as_deref() == Some(s.id.as_str()),
            })
        })
        .collect();
    json!({ "minMissing": ai.setup.reading.min_missing, "strategies": strategies })
}
/// `GET /receipt-pictures/:id/matching`
pub async fn get_matching(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    ensure_receipt(&conn, &id)?;
    let reading = matching::reading(&conn, &id).map_err(internal)?;
    let (store_id, store_source) = stores::current(&conn, &id)
        .map_err(internal)?
        .unwrap_or((None, None));
    let store = match &store_id {
        Some(s) => stores::load(&conn, s).map_err(internal)?,
        None => None,
    };
    let (transaction_id, link_source, read_by, confirmed_at, corrected): (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<i64>,
        bool,
    ) = conn
        .query_row(
            "SELECT transaction_id, link_source, parsed_model, confirmed_at, model_json IS NOT NULL FROM receipts WHERE id = ?1",
            rusqlite::params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .map_err(internal)?;
    let (recommendations, candidates, lines) = match &reading {
        Some(r) => (
            stores::recommendations(&conn, &id, r).map_err(internal)?,
            transactions::candidates(&conn, &id, r)
                .map_err(internal)?
                .into_iter()
                .take(15)
                .collect(),
            products::lines(&conn, &id, r).map_err(internal)?,
        ),
        None => (vec![], vec![], vec![]),
    };
    let effects: Vec<EffectView> = effects::for_receipt(&conn, &id)
        .map_err(internal)?
        .into_iter()
        .map(|e| describe(&conn, e))
        .collect::<Result<_, _>>()
        .map_err(internal)?;
    Ok(Json(json!({
        "receiptId": id,
        "read": reading.is_some(),
        // The model that read the image, `"<id> (<model>)"`; null for a
        // reading older than the column.
        "readBy": read_by,
        "confirmedAt": confirmed_at,
        // The user changed what the model read.
        "corrected": corrected,
        // Run on the current reading, so one older than the checks has them too.
        "checks": reading.as_ref().map(|r| receipt_checks::run(r, chrono::Utc::now().date_naive())).unwrap_or_default(),
        // What the current reading misses.
        "completeness": reading.as_ref().map(|r| {
            let c = crate::receipt_completeness::of(r, chrono::Utc::now().date_naive());
            let incomplete = c.incomplete(state.ai().setup.reading.min_missing);
            json!({ "report": c, "incomplete": incomplete })
        }),
        "readWith": reading_strategies(&state),
        // Where reading it stands (`reads::machine::State`), and why the last read failed.
        "readState": super::receipt_ocr::record(&state, &conn, &id).map_err(internal)?,
        // Every model call made to read it, without the texts.
        "readings": receipt_readings::list(&conn, &id, false).map_err(internal)?,
        "store": store,
        "storeSource": store_source,
        "recommendations": recommendations,
        "transactionId": transaction_id,
        "linkSource": link_source,
        "transactionCandidates": candidates,
        "lines": lines,
        "effects": effects,
    })))
}

/// `GET /receipt-pictures/progress`: what the desktop's list needs beyond the
/// receipt rows. Who is being read and who waits, and for each receipt to review
/// the checks that failed and how many sold lines have no product; for
/// each confirmed receipt that leaves something open, what (`stillOpen`).
pub async fn get_progress(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let today = chrono::Utc::now().date_naive();
    let rows: Vec<(String, String)> = conn
        .prepare(
            "SELECT id, parsed_json FROM receipts
              WHERE deleted_at IS NULL AND confirmed_at IS NULL AND parsed = 1 AND parsed_json IS NOT NULL",
        )
        .and_then(|mut stmt| stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .map_err(internal)?;
    let mut review = serde_json::Map::new();
    for (id, text) in rows {
        let Ok(reading) = serde_json::from_str::<ParsedReceipt>(&text) else {
            continue;
        };
        let failed: Vec<_> = receipt_checks::run(&reading, today)
            .into_iter()
            .filter(|c| c.status == receipt_checks::Status::Failed)
            .collect();
        let unmatched =
            matching::catalog::lines_without_product(&conn, &id, &reading).map_err(internal)?;
        review.insert(
            id,
            json!({ "failedChecks": failed, "unmatchedLines": unmatched }),
        );
    }
    // Confirmed receipts that still wait for a transaction or for products of their lines.
    let still_open: serde_json::Map<String, Value> = matching::catalog::still_open(&conn)
        .map_err(internal)?
        .into_iter()
        .map(|(id, open)| (id, json!(open)))
        .collect();
    let reading: Vec<Value> = state
        .ocr_queue
        .reading()
        .into_iter()
        .map(|(id, ms, model)| json!({ "id": id, "elapsedMs": ms, "model": model }))
        .collect();
    let waiting_for: serde_json::Map<String, Value> = state
        .ocr_queue
        .waiting_for()
        .into_iter()
        .map(|(id, model)| (id, json!(model)))
        .collect();
    Ok(Json(json!({
        "reading": reading,
        "waiting": state.ocr_queue.waiting(),
        "waitingFor": waiting_for,
        "review": review,
        "stillOpen": still_open,
    })))
}

/// What a change to a confirmed receipt is answered with.
pub(super) const LOCKED: &str = "the receipt is confirmed; reopen it to change it";

/// Runs a page action in one transaction, then answers with the fresh page. A
/// confirmed receipt refuses it.
async fn act<F>(
    state: AppState,
    id: String,
    model: Option<String>,
    action: F,
) -> Result<Json<Value>, ApiError>
where
    F: FnOnce(&rusqlite::Connection, i64) -> Result<(), ApiError>,
{
    {
        let conn = state.db.get().map_err(internal)?;
        ensure_receipt(&conn, &id)?;
        if matching::is_confirmed(&conn, &id).map_err(internal)? {
            return Err(error(StatusCode::CONFLICT, LOCKED));
        }
        let tx = conn.unchecked_transaction().map_err(internal)?;
        let now = db::server_time_ms();
        action(&tx, now)?;
        if let Some(model) = model.as_deref() {
            effects::tag_model(&tx, &id, now, model).map_err(internal)?;
        }
        tx.commit().map_err(internal)?;
    }
    get_matching(State(state), Path(id)).await
}

#[derive(Deserialize)]
pub struct CorrectedReading {
    /// The `parsed_json` the correction was made from. `from` counts its lines,
    /// so a reading that changed meanwhile refuses it.
    pub base: String,
    pub reading: ParsedReceipt,
    /// For each line, which line of `base` it was; null for a new one.
    pub from: Vec<Option<usize>>,
}

/// `PUT /receipt-pictures/:id/reading` — the user corrects what was read.
pub async fn put_reading(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut body): Json<CorrectedReading>,
) -> Result<Json<Value>, ApiError> {
    let receipt = id.clone();
    let machine = state.clone();
    act(state, id, None, move |conn, now| {
        let current: Option<String> = conn
            .query_row(
                "SELECT parsed_json FROM receipts WHERE id = ?1",
                rusqlite::params![receipt],
                |r| r.get(0),
            )
            .map_err(internal)?;
        if current.as_deref() != Some(body.base.as_str()) {
            return Err(error(
                StatusCode::CONFLICT,
                "the reading changed meanwhile; open it again",
            ));
        }
        let old = matching::reading(conn, &receipt)
            .map_err(internal)?
            .ok_or_else(|| bad("the receipt has not been read"))?;
        matching::correct::validate(&mut body.reading, &body.from, old.items.len()).map_err(bad)?;
        // A correction is the user choosing the reading: refused while a model
        // is reading it. Rolled back with the rest when anything below fails.
        let passes = super::receipt_ocr::passes(
            &machine,
            &serde_json::to_string(&body.reading).unwrap_or_default(),
        );
        super::receipt_ocr::move_receipt(
            &machine,
            conn,
            &receipt,
            crate::reads::Event::Choose { passes },
        )
        .map_err(|e| match e {
            crate::reads::MoveError::Refused(r) => error(StatusCode::CONFLICT, r.to_string()),
            crate::reads::MoveError::Db(e) => internal(e),
        })?;
        crate::reads::set_current(
            conn,
            crate::reads::Kind::Receipt,
            &receipt,
            Some("corrected"),
            None,
            None,
        )
        .map_err(internal)?;
        matching::correct::apply(conn, &receipt, &body.reading, &body.from, now).map_err(internal)
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreChoice {
    pub store_id: String,
    #[serde(default)]
    pub source: Option<String>,
    /// The model that proposed it, as `assist` returned it. Kept only with
    /// `source: "ai"`.
    #[serde(default)]
    pub model: Option<String>,
}

/// `PUT /receipt-pictures/:id/store` — this receipt is from that store.
pub async fn put_store(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<StoreChoice>,
) -> Result<Json<Value>, ApiError> {
    let source = decided_by(body.source.as_deref())?;
    let model = proposed_by(source, body.model.as_deref());
    let receipt = id.clone();
    act(state, id, model, move |conn, now| {
        let reading = matching::reading(conn, &receipt).map_err(internal)?;
        let issuer = reading.as_ref().map(stores::Issuer::of);
        stores::assign(
            conn,
            &receipt,
            body.store_id.trim(),
            issuer.as_ref(),
            source,
            now,
        )
        .map_err(bad)?;
        // A known store can price the lines it has learned.
        if let Some(r) = &reading {
            products::resolve(conn, &receipt, r, now).map_err(internal)?;
        }
        Ok(())
    })
    .await
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewStore {
    #[serde(default)]
    pub name: Option<String>,
    /// Identifiers as the user checked them (camelCase columns, as `PUT
    /// /stores/:id/details`): they replace what the reading would fill; null
    /// or "" leaves the column empty.
    #[serde(default)]
    pub details: Option<serde_json::Map<String, Value>>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

/// `POST /receipt-pictures/:id/store` — a new store, built from the reading,
/// with the identifiers the user checked in `details` in place of the read ones.
/// The printed name is still what the store learns, so the next receipt finds it.
pub async fn post_store(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<NewStore>,
) -> Result<Json<Value>, ApiError> {
    let source = decided_by(body.source.as_deref())?;
    let model = proposed_by(source, body.model.as_deref());
    let receipt = id.clone();
    let details = body.details.clone().map(detail_columns).transpose()?;
    act(state, id, model, move |conn, now| {
        let reading = matching::reading(conn, &receipt)
            .map_err(internal)?
            .ok_or_else(|| bad("the receipt has not been read"))?;
        let store = stores::create(
            conn,
            &receipt,
            &stores::Issuer::of(&reading),
            body.name.as_deref(),
            source,
            now,
        )
        .map_err(bad)?;
        if let Some(details) = &details {
            stores::edit_details(conn, &store, details).map_err(|e| {
                if e.to_string().contains("UNIQUE") {
                    error(
                        StatusCode::CONFLICT,
                        "another store already has that tax number",
                    )
                } else {
                    bad(e)
                }
            })?;
        }
        Ok(())
    })
    .await
}

/// A store's identifiers as the desktop sends them (camelCase keys) as
/// columns; null clears one, as an empty string does.
fn detail_columns(
    body: serde_json::Map<String, Value>,
) -> Result<Vec<(String, Option<String>)>, ApiError> {
    body.into_iter()
        .map(|(key, value)| {
            let column: String = key
                .chars()
                .flat_map(|c| {
                    if c.is_ascii_uppercase() {
                        vec!['_', c.to_ascii_lowercase()]
                    } else {
                        vec![c]
                    }
                })
                .collect();
            match value {
                Value::Null => Ok((column, Some(String::new()))),
                Value::String(s) => Ok((column, Some(s))),
                other => Err(bad(format!("{key} must be text, not {other}"))),
            }
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rename {
    pub name: String,
    #[serde(default)]
    pub receipt_id: Option<String>,
}

/// `PUT /stores/:id/name` — renames a store; from a receipt's page, the rename
/// is one of that receipt's effects.
pub async fn put_store_name(
    State(state): State<AppState>,
    Path(store_id): Path<String>,
    Json(body): Json<Rename>,
) -> Result<Json<Value>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let tx = conn.unchecked_transaction().map_err(internal)?;
    stores::rename(
        &tx,
        &store_id,
        &body.name,
        body.receipt_id.as_deref(),
        MANUAL,
        db::server_time_ms(),
    )
    .map_err(bad)?;
    let store = stores::load(&tx, &store_id).map_err(internal)?;
    tx.commit().map_err(internal)?;
    Ok(Json(json!({ "store": store })))
}

/// `PUT /stores/:id/details` — what identifies a store, edited by hand.
/// A key left out is left alone; an empty string clears the column.
pub async fn put_store_details(
    State(state): State<AppState>,
    Path(store_id): Path<String>,
    Json(body): Json<serde_json::Map<String, Value>>,
) -> Result<Json<Value>, ApiError> {
    let details = detail_columns(body)?;
    let conn = state.db.get().map_err(internal)?;
    let tx = conn.unchecked_transaction().map_err(internal)?;
    stores::edit_details(&tx, &store_id, &details).map_err(bad)?;
    let store = stores::load(&tx, &store_id).map_err(internal)?;
    tx.commit().map_err(|e| {
        if e.to_string().contains("UNIQUE") {
            error(
                StatusCode::CONFLICT,
                "another store already has that tax number",
            )
        } else {
            internal(e)
        }
    })?;
    Ok(Json(json!({ "store": store })))
}

/// `POST /receipt-pictures/:id/effects/:effect/undo`
pub async fn undo_effect(
    State(state): State<AppState>,
    Path((id, effect_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let receipt = id.clone();
    act(state, id, None, move |conn, now| {
        let effect = effects::load(conn, &effect_id)
            .map_err(internal)?
            .filter(|e| e.receipt_id == receipt)
            .ok_or_else(|| {
                error(
                    StatusCode::NOT_FOUND,
                    format!("effect {effect_id} not found"),
                )
            })?;
        effects::undo(conn, &effect.id, now).map_err(|e| match e {
            effects::UndoError::NotFound(_) => error(StatusCode::NOT_FOUND, e.to_string()),
            effects::UndoError::Db(_) => internal(e),
            _ => error(StatusCode::CONFLICT, e.to_string()),
        })?;
        Ok(())
    })
    .await
}

/// `POST /receipt-pictures/:id/match` — runs every rule over one receipt.
pub async fn match_one(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let receipt = id.clone();
    act(state, id, None, move |conn, now| {
        matching::run(conn, &receipt, now).map_err(internal)?;
        Ok(())
    })
    .await
}

/// `POST /receipt-pictures/match` — the backfill: every read receipt, again.
pub async fn match_all(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let passes = matching::run_all(&conn, db::server_time_ms()).map_err(internal)?;
    Ok(Json(json!({ "receipts": passes })))
}

/// `GET /stores/:id/effects` — the receipts that made or changed a store, for
/// the "from receipt" back link. Also answers for `transactions` and
/// `ingredient_prices` through `GET /receipt-effects?table=…&id=…`.
pub async fn get_target_effects(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let (Some(table), Some(id)) = (q.get("table"), q.get("id")) else {
        return Err(bad("table and id are required"));
    };
    let conn = state.db.get().map_err(internal)?;
    let list = effects::for_target(&conn, table, id).map_err(internal)?;
    Ok(Json(json!({ "effects": list })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineChoice {
    pub ingredient_id: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub package_grams: Option<f64>,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

/// `PUT /receipt-pictures/:id/lines/:line` — this line is that ingredient:
/// records the price and teaches the store the printed name.
pub async fn put_line(
    State(state): State<AppState>,
    Path((id, line)): Path<(String, usize)>,
    Json(body): Json<LineChoice>,
) -> Result<Json<Value>, ApiError> {
    if body.package_grams.is_some_and(|g| !(g > 0.0)) {
        return Err(bad("a package weighs more than zero grams"));
    }
    let source = decided_by(body.source.as_deref())?;
    let model = proposed_by(source, body.model.as_deref());
    let receipt = id.clone();
    act(state, id, model, move |conn, now| {
        products::match_manually(
            conn,
            &receipt,
            line,
            body.ingredient_id.trim(),
            body.package_grams,
            body.source_url
                .as_deref()
                .map(str::trim)
                .filter(|u| !u.is_empty()),
            source,
            now,
        )
        .map_err(bad)?;
        Ok(())
    })
    .await
}

/// `DELETE /receipt-pictures/:id/lines/:line` — the line is not that
/// ingredient: drops its price and forgets the name.
pub async fn delete_line(
    State(state): State<AppState>,
    Path((id, line)): Path<(String, usize)>,
) -> Result<Json<Value>, ApiError> {
    let receipt = id.clone();
    act(state, id, None, move |conn, now| {
        products::unmatch(conn, &receipt, line, now).map_err(|e| match e {
            effects::UndoError::NotFound(_) => error(StatusCode::NOT_FOUND, e.to_string()),
            effects::UndoError::Db(_) => internal(e),
            _ => error(StatusCode::CONFLICT, e.to_string()),
        })
    })
    .await
}

/// `POST /receipt-pictures/:id/assist` — asks the model what the rules left
/// open. Returns proposals only; accepting one goes through the endpoint a
/// manual choice uses, with `source: "ai"`.
pub async fn assist(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let Some(models) = state.chain(maia_read::config::Task::ReceiptMatching) else {
        return Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "no model is assigned to receipt matching: add one in Settings",
        ));
    };
    let (prompt, known) = {
        let conn = state.db.get().map_err(internal)?;
        ensure_receipt(&conn, &id)?;
        let reading = matching::reading(&conn, &id)
            .map_err(internal)?
            .ok_or_else(|| bad("the receipt has not been read"))?;
        matching::assist::prompt(&conn, &id, &reading).map_err(internal)?
    };
    let result = models
        .generate_json(
            matching::assist::SYSTEM,
            &prompt,
            &matching::assist::schema(),
        )
        .await;
    let failed = match &result {
        Ok(generated) => generated.attempts.as_slice(),
        Err(ai::ChainError::AllFailed(attempts)) => attempts.as_slice(),
        Err(ai::ChainError::Empty) => &[],
    };
    if !failed.is_empty() {
        let source = format!("receipt:{id}");
        let origin = crate::model_errors::Origin {
            task: maia_read::config::Task::ReceiptMatching.key(),
            source: &source,
        };
        let logged = state
            .db
            .get()
            .map_err(anyhow::Error::from)
            .and_then(|conn| {
                Ok(crate::model_errors::log_attempts(
                    &conn,
                    &origin,
                    failed,
                    db::server_time_ms(),
                )?)
            });
        if let Err(e) = logged {
            tracing::warn!(id = %id, error = %e, "matching errors not logged");
        }
    }
    let generated = result.map_err(|e| error(StatusCode::BAD_GATEWAY, e.to_string()))?;
    Ok(Json(json!({
        "proposals": matching::assist::validate(&generated.value, &known),
        // Sent back with an accept, so the change is filed under it.
        "model": generated.model.to_string(),
        "attempts": attempts_json(&generated.attempts),
    })))
}

// ---- A line's product ----

/// Runs a change to a line's product. Products are not locked by confirming,
/// so this works on a confirmed receipt too.
async fn on_line_product<F>(state: AppState, id: String, action: F) -> Result<Json<Value>, ApiError>
where
    F: FnOnce(&rusqlite::Connection, &ParsedReceipt, i64) -> Result<(), matching::catalog::Refused>,
{
    {
        let conn = state.db.get().map_err(internal)?;
        ensure_receipt(&conn, &id)?;
        let reading = matching::reading(&conn, &id)
            .map_err(internal)?
            .ok_or_else(|| bad("the receipt has not been read"))?;
        let tx = conn.unchecked_transaction().map_err(internal)?;
        action(&tx, &reading, db::server_time_ms()).map_err(|e| match e {
            matching::catalog::Refused::NotFound => error(StatusCode::NOT_FOUND, "no such product"),
            matching::catalog::Refused::Invalid(why) => bad(why),
            matching::catalog::Refused::Db(e) => internal(e),
        })?;
        tx.commit().map_err(internal)?;
    }
    get_matching(State(state), Path(id)).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineProductChoice {
    pub product_id: String,
}

/// `PUT /receipt-pictures/:id/lines/:line/product` — the line is that product
/// of the shop; the shop learns how it is printed.
pub async fn put_line_product(
    State(state): State<AppState>,
    Path((id, line)): Path<(String, usize)>,
    Json(body): Json<LineProductChoice>,
) -> Result<Json<Value>, ApiError> {
    let receipt = id.clone();
    on_line_product(state, id, move |conn, reading, now| {
        matching::catalog::link_line(conn, &receipt, reading, line, body.product_id.trim(), now)
    })
    .await
}

#[derive(Deserialize)]
pub struct NewLineProduct {
    pub name: String,
    pub category: String,
}

/// `POST /receipt-pictures/:id/lines/:line/product` — the line is a product
/// the shop did not have: made with the name and category given.
pub async fn post_line_product(
    State(state): State<AppState>,
    Path((id, line)): Path<(String, usize)>,
    Json(body): Json<NewLineProduct>,
) -> Result<Json<Value>, ApiError> {
    let receipt = id.clone();
    on_line_product(state, id, move |conn, reading, now| {
        matching::catalog::create_for_line(
            conn,
            &receipt,
            reading,
            line,
            &body.name,
            &body.category,
            now,
        )
        .map(|_| ())
    })
    .await
}

/// `DELETE /receipt-pictures/:id/lines/:line/product` — the line is not that
/// product: the shop forgets the printing, and the line is open again.
pub async fn delete_line_product(
    State(state): State<AppState>,
    Path((id, line)): Path<(String, usize)>,
) -> Result<Json<Value>, ApiError> {
    let receipt = id.clone();
    on_line_product(state, id, move |conn, reading, now| {
        matching::catalog::unlink_line(conn, &receipt, reading, line, now)
    })
    .await
}
