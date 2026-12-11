//! A statement PDF's readings: every model's JSON, reading it again with
//! another model, and choosing or merging the reading it is staged from.
//! Firstrade PDFs only; a CSV has no reading.

use std::path::PathBuf;
use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    error::ErrorBody,
    reads,
    server::AppState,
    statement_readings::{self, Cause},
    statements::{self, DocumentKind, RawDocument, firstrade_pdf},
};

type ApiError = (StatusCode, Json<ErrorBody>);

fn error(status: StatusCode, message: impl Into<String>) -> ApiError {
    (
        status,
        Json(ErrorBody {
            message: message.into(),
        }),
    )
}

fn internal(e: impl std::fmt::Display) -> ApiError {
    error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

/// What the readings of one statement hang on.
struct File {
    source_hash: String,
    /// Where the bytes are: the file itself, else the raw-store copy.
    path: PathBuf,
    /// The statement kept a raw-store copy (an upload).
    stored: bool,
}

fn file_of(state: &AppState, id: &str) -> Result<File, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let row: Option<(String, String, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT source, source_hash, source_path, stored_path FROM bank_statements WHERE id = ?1",
            rusqlite::params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .ok();
    let Some((source, hash, source_path, stored_path)) = row else {
        return Err(error(
            StatusCode::NOT_FOUND,
            format!("statement {id} not found"),
        ));
    };
    if source != "firstrade" {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "only Firstrade PDF statements have readings",
        ));
    }
    let path = [source_path, stored_path.clone()]
        .into_iter()
        .flatten()
        .map(PathBuf::from)
        .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) && p.is_file())
        .ok_or_else(|| {
            error(
                StatusCode::NOT_FOUND,
                "the statement's PDF is not where it was",
            )
        })?;
    let source_hash = hash;
    Ok(File {
        source_hash,
        path,
        stored: stored_path.is_some(),
    })
}

async fn prepared(
    state: &AppState,
    file: &File,
) -> Result<(firstrade_pdf::Prepared, Vec<u8>), ApiError> {
    let bytes = tokio::fs::read(&file.path).await.map_err(internal)?;
    let docs = vec![RawDocument::file(
        DocumentKind::Pdf,
        bytes.clone(),
        file.path.clone(),
    )];
    let prepared = firstrade_pdf::prepare(state, &docs)
        .await
        .map_err(|e| error(StatusCode::UNPROCESSABLE_ENTITY, e.to_string()))?
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "not a PDF"))?;
    Ok((prepared, bytes))
}

/// The models that can read a statement, for the page's "Read with …".
fn models(state: &AppState) -> Vec<Value> {
    let chains = [
        (
            &state.chain(maia_read::config::Task::StatementExtraction),
            false,
        ),
        (
            &state.chain(maia_read::config::Task::StatementExtractionBetter),
            true,
        ),
    ];
    let mut seen = std::collections::HashSet::new();
    chains
        .into_iter()
        .flat_map(|(chain, better)| chain.as_deref().map(|c| c.models().to_vec()).unwrap_or_default().into_iter().map(move |m| (m, better)))
        .filter(|(m, _)| seen.insert(m.id().to_string()))
        .map(|(m, better)| json!({ "id": m.id(), "model": m.name(), "available": m.status().available, "better": better }))
        .collect()
}

fn moved(e: reads::MoveError) -> ApiError {
    match e {
        reads::MoveError::Refused(r) => error(StatusCode::CONFLICT, r.to_string()),
        reads::MoveError::Db(e) => internal(e),
    }
}

/// `GET /statements/:id/readings`: every reading of the statement's PDF, with
/// the model's JSON and text and the page text it was sent; where reading it
/// stands (`state`, and `reading` while a model is at it); which reading it is
/// staged from (`current`).
pub async fn list(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let file = file_of(&state, &id)?;
    let conn = state.db.get().map_err(internal)?;
    let readings = statement_readings::list(&conn, &file.source_hash, true).map_err(internal)?;
    let row = firstrade_pdf::record(&state, &conn, &file.source_hash).map_err(internal)?;
    let current = row.as_ref().and_then(firstrade_pdf::current_of);
    Ok(Json(json!({
        "statementId": id,
        "readings": readings,
        "state": row.as_ref().map(|r| r.state),
        "lastError": row.as_ref().and_then(|r| r.last_error.clone()),
        "current": row.as_ref().and_then(|r| r.current_reading_id.clone()),
        "header": current.map(|r| json!({
            "periodStart": r.period_start, "periodEnd": r.period_end,
            "openingCash": r.opening_cash, "closingCash": r.closing_cash,
        })),
        "reading": row.as_ref().is_some_and(|r| r.state.busy()),
        "models": models(&state),
    })))
}

#[derive(Deserialize, Default)]
pub struct ReadAgain {
    #[serde(default)]
    pub model: Option<String>,
}

/// `POST /statements/:id/read {model?}`: reads the PDF again with that model,
/// else the better list, else the usual one. `202`: the reading lands in the
/// list, and the statement is staged from it when it adds up better than the
/// one it has. `409` while a model is reading it.
pub async fn read_again(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<ReadAgain>>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let file = file_of(&state, &id)?;
    let wanted = body.and_then(|Json(b)| b.model);
    let chain = match &wanted {
        Some(model) => {
            let m = state
                .ai()
                .models
                .get(model)
                .cloned()
                .ok_or_else(|| error(StatusCode::NOT_FOUND, format!("no model {model}")))?;
            Arc::new(ai::ModelChain::new(vec![m.clone()]))
        }
        None => state
            .chain(maia_read::config::Task::StatementExtractionBetter)
            .clone()
            .or_else(|| state.chain(maia_read::config::Task::StatementExtraction))
            .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "no model reads statements"))?,
    };
    let (prepared, bytes) = prepared(&state, &file).await?;
    {
        let conn = state.db.get().map_err(internal)?;
        firstrade_pdf::move_statement(
            &state,
            &conn,
            &file.source_hash,
            reads::Event::Reread { model: wanted },
        )
        .map_err(moved)?;
    }
    let worker = state.clone();
    tokio::spawn(async move {
        let result = firstrade_pdf::read(&worker, &prepared, &chain, Cause::Reread).await;
        let before = current_id(&worker, &prepared.source_hash);
        if let Err(e) = firstrade_pdf::answer(&worker, &prepared, result) {
            return tracing::warn!(error = %e, "statement could not be read again");
        }
        // Staged again only when the answer became the current reading.
        let after = current_id(&worker, &prepared.source_hash);
        if after != before {
            if let Some(reading) = current_reading(&worker, &prepared.source_hash) {
                if let Err(e) = statements::restage_firstrade_pdf(
                    &worker,
                    file.path,
                    bytes,
                    file.stored,
                    reading,
                )
                .await
                {
                    tracing::warn!(error = %e, "statement read again, but staging it failed");
                }
            }
        }
    });
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "statementId": id, "reading": true })),
    ))
}

fn current_id(state: &AppState, source_hash: &str) -> Option<String> {
    let conn = state.db.get().ok()?;
    firstrade_pdf::record(state, &conn, source_hash)
        .ok()??
        .current_reading_id
}

fn current_reading(state: &AppState, source_hash: &str) -> Option<firstrade_pdf::PdfExtract> {
    let conn = state.db.get().ok()?;
    firstrade_pdf::current_of(&firstrade_pdf::record(state, &conn, source_hash).ok()??)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    /// Stage from this reading as the model returned it.
    #[serde(default)]
    pub reading_id: Option<String>,
    /// Or from these rows, put together from several readings.
    #[serde(default)]
    pub transactions: Option<Value>,
}

/// `PUT /statements/:id/reading {readingId | transactions}`: the statement is
/// staged again from that reading, or from the merged rows. Lines already
/// imported or skipped stay as they are. `409` while a model is reading it.
pub async fn choose(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(choice): Json<Choice>,
) -> Result<Json<Value>, ApiError> {
    let file = file_of(&state, &id)?;
    let (rows, reading_id, by) = match (choice.reading_id, choice.transactions) {
        (Some(reading), None) => {
            let conn = state.db.get().map_err(internal)?;
            let (hash, value) = statement_readings::answer(&conn, &reading)
                .map_err(internal)?
                .ok_or_else(|| {
                    error(
                        StatusCode::NOT_FOUND,
                        format!("no usable reading {reading}"),
                    )
                })?;
            if hash != file.source_hash {
                return Err(error(
                    StatusCode::BAD_REQUEST,
                    "that reading is of another file",
                ));
            }
            let by: Option<String> = conn
                .query_row(
                    "SELECT model_id || ' (' || model || ')' FROM statement_readings WHERE id = ?1",
                    [&reading],
                    |r| r.get(0),
                )
                .ok();
            (value, reading, by)
        }
        (None, Some(rows)) => (
            json!({ "transactions": rows }),
            "merged".to_string(),
            Some("merged by you".to_string()),
        ),
        _ => {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "send readingId or transactions",
            ));
        }
    };
    let rows =
        statement_readings::transactions(&rows).map_err(|e| error(StatusCode::BAD_REQUEST, e))?;
    let (prepared, bytes) = prepared(&state, &file).await?;
    let (mut reading, problems) = statement_readings::checked(&prepared.header, rows);
    reading.reading_id = Some(reading_id);
    reading.extracted_by = by;
    let event = reads::Event::Choose {
        passes: problems.is_empty(),
    };
    // Asked before anything changes, so a refusal stages nothing.
    {
        let conn = state.db.get().map_err(internal)?;
        let from = firstrade_pdf::record(&state, &conn, &file.source_hash).map_err(internal)?;
        reads::machine::transition(from.map(|r| r.state), event.clone())
            .map_err(|r| error(StatusCode::CONFLICT, r.to_string()))?;
    }
    let outcomes =
        statements::restage_firstrade_pdf(&state, file.path, bytes, file.stored, reading.clone())
            .await
            .map_err(internal)?;
    let conn = state.db.get().map_err(internal)?;
    let tx = conn.unchecked_transaction().map_err(internal)?;
    firstrade_pdf::move_statement(&state, &tx, &file.source_hash, event).map_err(moved)?;
    firstrade_pdf::set_current(&tx, &prepared, &reading).map_err(internal)?;
    tx.commit().map_err(internal)?;
    Ok(Json(
        json!({ "statementId": id, "warnings": problems, "staged": outcomes.len() }),
    ))
}
