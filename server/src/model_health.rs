//! Keeps each model's health (`ai::health`) in `model_health`, so a model
//! that is cooling down, or whose key was refused, stays so across restarts.
//! Server-only.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

use crate::{db, error::ErrorBody, server::AppState};

/// The database side of `ai::HealthStore`.
pub struct Store(pub db::DbPool);

impl ai::HealthStore for Store {
    fn save(&self, record: &ai::HealthRecord) {
        let saved = self
            .0
            .get()
            .map_err(anyhow::Error::from)
            .and_then(|conn| save(&conn, record));
        if let Err(e) = saved {
            tracing::warn!(model = %record.model_id, error = %e, "could not save the model's health");
        }
    }
}

pub fn save(conn: &Connection, r: &ai::HealthRecord) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO model_health
            (model_id, state, failure, last_error, consecutive, cooling_until, key_hash, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(model_id) DO UPDATE SET
            state = excluded.state, failure = excluded.failure, last_error = excluded.last_error,
            consecutive = excluded.consecutive, cooling_until = excluded.cooling_until,
            key_hash = excluded.key_hash, updated_at = excluded.updated_at",
        params![
            r.model_id,
            r.state.as_str(),
            r.failure,
            r.last_error,
            r.consecutive,
            r.cooling_until,
            r.key_hash,
            r.updated_at
        ],
    )?;
    Ok(())
}

/// Every stored record. A row with an unknown state is left out: the model
/// starts as fine.
pub fn load(conn: &Connection) -> anyhow::Result<Vec<ai::HealthRecord>> {
    let mut stmt = conn.prepare(
        "SELECT model_id, state, failure, last_error, consecutive, cooling_until, key_hash, updated_at
           FROM model_health",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(1)?,
            ai::HealthRecord {
                model_id: r.get(0)?,
                state: ai::health::State::Ok,
                failure: r.get(2)?,
                last_error: r.get(3)?,
                consecutive: r.get(4)?,
                cooling_until: r.get(5)?,
                key_hash: r.get(6)?,
                updated_at: r.get(7)?,
            },
        ))
    })?;
    let mut records = Vec::new();
    for row in rows {
        let (state, mut record) = row?;
        if let Some(state) = ai::health::State::parse(&state) {
            record.state = state;
            records.push(record);
        }
    }
    Ok(records)
}

/// The models of [specs], their health restored from the database and saved
/// back to it on every change.
pub fn model_set(specs: &[ai::ModelSpec], pool: &db::DbPool) -> ai::ModelSet {
    let saved = match pool
        .get()
        .map_err(anyhow::Error::from)
        .and_then(|conn| load(&conn))
    {
        Ok(saved) => saved,
        Err(e) => {
            tracing::warn!(error = %e, "could not read the models' health; every model starts as fine");
            Vec::new()
        }
    };
    ai::ModelSet::with_store(specs, Arc::new(Store(pool.clone())), saved)
}

/// The tasks each model serves, by id.
fn tasks_of(state: &AppState, id: &str) -> Vec<&'static str> {
    let tasks = &state.config.tasks;
    [
        ("receiptOcr", &tasks.receipt_ocr),
        ("receiptOcrBetter", &tasks.receipt_ocr_better),
        ("receiptMatching", &tasks.receipt_matching),
        ("statementExtraction", &tasks.statement_extraction),
        (
            "statementExtractionBetter",
            &tasks.statement_extraction_better,
        ),
    ]
    .into_iter()
    .filter(|(_, ids)| ids.iter().any(|i| i == id))
    .map(|(name, _)| name)
    .collect()
}

/// `GET /models/health`: each model's state, last error, when it is tried
/// again, and the calls it has in flight.
pub async fn list(State(state): State<AppState>) -> Json<Value> {
    let models: Vec<Value> = state
        .models
        .models()
        .iter()
        .map(|m| {
            let mut status = serde_json::to_value(m.status()).unwrap_or_default();
            status["model"] = json!(m.name());
            status["tasks"] = json!(tasks_of(&state, m.id()));
            status
        })
        .collect();
    Json(json!({ "models": models, "now": db::server_time_ms() }))
}

/// `POST /models/:id/health/reset`: "Try now". The model is asked in its turn
/// again; a refused key is tried again too.
pub async fn reset(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, (StatusCode, Json<ErrorBody>)> {
    let Some(model) = state.models.get(&id) else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ErrorBody {
                message: format!("no model {id}"),
            }),
        ));
    };
    model.reset_health();
    Ok(Json(
        serde_json::to_value(model.status()).unwrap_or_default(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_round_trips_and_an_update_replaces_it() {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&conn).unwrap();
        let mut record = ai::HealthRecord::ok("local", 1);
        save(&conn, &record).unwrap();
        record.state = ai::health::State::Cooling;
        record.failure = Some("timeout".into());
        record.last_error = Some("timed out".into());
        record.consecutive = 2;
        record.cooling_until = Some(60_000);
        record.updated_at = 2;
        save(&conn, &record).unwrap();
        assert_eq!(load(&conn).unwrap(), vec![record]);
    }
}
