//! A statement PDF's readings: every model's JSON, reading it again with
//! another model, and choosing or merging the reading it is staged from.
//! Firstrade PDFs only; a CSV has no reading.

use std::path::PathBuf;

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

/// The strategies that can read a statement, for the page's Read menu.
fn strategies(state: &AppState) -> Vec<Value> {
    let ai = state.ai();
    let automatic = ai.setup.automatic.statement.clone();
    ai.setup
        .strategies
        .iter()
        .filter(|s| s.kind == maia_read::ai_setup::ReadKind::Statement)
        .map(|s| {
            json!({
                "id": s.id, "name": s.name, "logic": s.logic,
                "available": ai.can_run(s), "automatic": automatic.as_deref() == Some(s.id.as_str()),
            })
        })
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
        "lastFailure": row.as_ref().and_then(|r| r.last_failure.clone()),
        "current": row.as_ref().and_then(|r| r.current_reading_id.clone()),
        "header": current.as_ref().map(|r| json!({
            "periodStart": r.period_start, "periodEnd": r.period_end,
            "openingCash": r.opening_cash, "closingCash": r.closing_cash,
        })),
        // The reading the statement is staged from, the user's fixes included:
        // the page's final JSON.
        "final": current.as_ref().map(|r| json!({
            "transactions": r.transactions,
            "holdings": r.holdings,
            "readingId": r.reading_id,
            "by": r.extracted_by,
            "fixed": r.reading_id.as_deref() == Some(statement_readings::MERGED),
        })),
        "reading": row.as_ref().is_some_and(|r| r.state.busy()),
        "strategies": strategies(&state),
    })))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReadAgain {
    /// An `ai_strategies` id; the one that reads new statements when absent.
    #[serde(default)]
    pub strategy: Option<String>,
}

/// `POST /statements/:id/read {strategy?}`: reads the PDF again with that
/// strategy, else the one that reads new statements. `202`: each reading
/// lands in the list, and the statement is staged from the current one when
/// a reading that adds up better took its place. `404` for an unknown
/// strategy; `409` while a model is reading it; `503` when no step can run.
pub async fn read_again(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<ReadAgain>>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let file = file_of(&state, &id)?;
    let strategy = body
        .and_then(|Json(b)| b.strategy)
        .or_else(|| firstrade_pdf::automatic(&state))
        .ok_or_else(|| {
            error(
                StatusCode::SERVICE_UNAVAILABLE,
                "no strategy reads statements",
            )
        })?;
    {
        let ai = state.ai();
        let found = ai
            .setup
            .strategy(&strategy)
            .filter(|s| s.kind == maia_read::ai_setup::ReadKind::Statement)
            .ok_or_else(|| {
                error(
                    StatusCode::NOT_FOUND,
                    format!("no statement strategy {strategy}"),
                )
            })?;
        if !ai.can_run(found) {
            return Err(error(
                StatusCode::SERVICE_UNAVAILABLE,
                format!(
                    "no step of {} can run: its models are off or missing",
                    found.name
                ),
            ));
        }
    }
    let (prepared, bytes) = prepared(&state, &file).await?;
    {
        let conn = state.db.get().map_err(internal)?;
        firstrade_pdf::move_statement(
            &state,
            &conn,
            &file.source_hash,
            reads::Event::Read { strategy },
        )
        .map_err(moved)?;
    }
    tokio::spawn(read_and_restage(
        state,
        file,
        prepared,
        bytes,
        Cause::Reread,
    ));
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "statementId": id, "reading": true })),
    ))
}

/// Reads statement [id]'s PDF with [strategy] and waits until it is read and
/// staged again: the scheduled reading. Why it could not start, otherwise.
pub(crate) async fn read_scheduled(
    state: &AppState,
    id: &str,
    strategy: &str,
) -> Result<(), String> {
    let why = |(_, body): ApiError| body.0.message;
    let file = file_of(state, id).map_err(why)?;
    let (prepared, bytes) = prepared(state, &file).await.map_err(why)?;
    {
        let conn = state.db.get().map_err(|e| e.to_string())?;
        firstrade_pdf::move_statement(
            state,
            &conn,
            &file.source_hash,
            reads::Event::Read {
                strategy: strategy.to_string(),
            },
        )
        .map_err(|e| e.to_string())?;
    }
    read_and_restage(state.clone(), file, prepared, bytes, Cause::Scheduled).await;
    Ok(())
}

/// Runs a queued file's strategy, then stages the statement again when its
/// current reading changed.
async fn read_and_restage(
    state: AppState,
    file: File,
    prepared: firstrade_pdf::Prepared,
    bytes: Vec<u8>,
    cause: Cause,
) {
    let before = current_id(&state, &prepared.source_hash);
    if let Err(e) = firstrade_pdf::run(&state, &prepared, cause).await {
        return tracing::warn!(error = %e, "statement could not be read again");
    }
    let after = current_id(&state, &prepared.source_hash);
    if after == before {
        return;
    }
    if let Some(reading) = current_reading(&state, &prepared.source_hash) {
        if let Err(e) =
            statements::restage_firstrade_pdf(&state, file.path, bytes, file.stored, reading).await
        {
            tracing::error!(error = %e, "statement read again, but staging it failed");
            let noted = state
                .db
                .get()
                .map_err(anyhow::Error::from)
                .and_then(|conn| {
                    Ok(reads::note_failure(
                        &conn,
                        reads::Kind::Statement,
                        &prepared.source_hash,
                        reads::ReadFailure::not_saved(&e),
                        crate::db::server_time_ms(),
                    )?)
                });
            if let Err(e) = noted {
                tracing::error!(error = %e, "the staging failure could not be kept");
            }
        }
    }
}

/// Carries on with the files a restart cut short while being read again
/// from their page: the same strategy, from the steps not done. A file whose
/// statement or PDF is gone gives that read up and keeps its reading. A file
/// with no reading yet is an import that never finished: the next scan of
/// the dump folder carries on with it (`firstrade_pdf::extract`). Called once
/// at startup.
pub fn resume_unfinished(state: &AppState) {
    let Ok(conn) = state.db.get() else { return };
    for (hash, row) in reads::busy(&conn, reads::Kind::Statement).unwrap_or_default() {
        let Some(current) = firstrade_pdf::current_of(&row) else {
            continue;
        };
        let statement: Option<String> = conn
            .query_row(
                "SELECT id FROM bank_statements WHERE source_hash = ?1 LIMIT 1",
                [&hash],
                |r| r.get(0),
            )
            .ok();
        let file = statement.and_then(|id| file_of(state, &id).ok());
        let restarted = match &file {
            Some(_) => firstrade_pdf::move_statement(state, &conn, &hash, reads::Event::Restart),
            None => {
                let current = Some(firstrade_pdf::reconcile(&current).is_empty());
                firstrade_pdf::move_statement(
                    state,
                    &conn,
                    &hash,
                    reads::Event::Abandon { current },
                )
            }
        };
        if let Err(e) = restarted {
            tracing::warn!(hash = %hash, error = %e, "firstrade pdf: could not resume a read");
            continue;
        }
        let Some(file) = file else { continue };
        let state = state.clone();
        tokio::spawn(async move {
            let (prepared, bytes) = match prepared(&state, &file).await {
                Ok(found) => found,
                Err((_, body)) => {
                    tracing::warn!(hash = %file.source_hash, error = ?body.0, "firstrade pdf: cannot read the file again");
                    return;
                }
            };
            read_and_restage(state, file, prepared, bytes, Cause::Resume).await;
        });
    }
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
            statement_readings::MERGED.to_string(),
            Some("fixed by you".to_string()),
        ),
        _ => {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "send readingId or transactions",
            ));
        }
    };
    let holdings = statement_readings::holdings(&rows);
    let rows =
        statement_readings::transactions(&rows).map_err(|e| error(StatusCode::BAD_REQUEST, e))?;
    let (prepared, bytes) = prepared(&state, &file).await?;
    let (mut reading, problems) = statement_readings::checked(&prepared.header, rows);
    reading.reading_id = Some(reading_id);
    reading.extracted_by = by;
    reading.holdings = holdings;
    if reading.holdings.is_empty() {
        // Rows the user fixed carry no holdings: the current reading's stay.
        let conn = state.db.get().map_err(internal)?;
        reading.holdings = firstrade_pdf::record(&state, &conn, &file.source_hash)
            .map_err(internal)?
            .as_ref()
            .and_then(firstrade_pdf::current_of)
            .map(|current| current.holdings)
            .unwrap_or_default();
    }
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
