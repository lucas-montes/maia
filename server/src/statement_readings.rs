//! Every model call made to read a statement PDF, kept so readings can be
//! compared and one chosen (context/statements/pdf-readings.md).
//!
//! One row per call, usable or not: the page text it was sent, the model's own
//! text, the JSON it returned (as returned, not passed through the parser's
//! struct), and how that reading came out against the statement's own totals.
//! Keyed by the file's `source_hash`, because a PDF is read before its
//! statement row exists. Server-only, never synced.

use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::Value;

use crate::statements::firstrade_pdf::{self, PdfExtract, PdfTransaction};

pub const OK: &str = "ok";

/// The reading id of rows the user fixed or put together from several readings.
pub const MERGED: &str = "merged";

/// What asked for the reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// The file arrived.
    Import,
    /// The user asked for it from the statement's page.
    Reread,
    /// A read a server restart cut short.
    Resume,
    /// The scheduled reading, in its window or from Run now.
    Scheduled,
}

impl Cause {
    pub fn as_str(self) -> &'static str {
        match self {
            Cause::Import => "import",
            Cause::Reread => "reread",
            Cause::Resume => "resume",
            Cause::Scheduled => "scheduled",
        }
    }
}

/// What every attempt of one run has in common.
#[derive(Debug, Clone)]
pub struct Run<'a> {
    pub source: &'a str,
    pub source_hash: &'a str,
    /// Fingerprint of what the model was given (`firstrade_pdf`).
    pub reader: &'a str,
    pub cause: Cause,
    pub input_text: &'a str,
    /// The period and cash read by code, to check each reading against.
    pub header: &'a PdfExtract,
}

/// One attempt, as the API returns it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    pub id: String,
    pub run_id: String,
    pub position: i64,
    pub cause: String,
    pub model_id: String,
    pub provider: String,
    pub model: String,
    /// `ok`, or an `ai::Failure`.
    pub outcome: String,
    pub error: Option<String>,
    pub duration_ms: i64,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub thought_tokens: Option<i64>,
    pub reader: String,
    pub created_at: i64,
    /// What does not add up in this reading; empty when it reconciles.
    pub checks: Option<Vec<String>>,
    /// The model's JSON, as it returned it. `ok` rows only.
    pub parsed: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_text: Option<String>,
}

/// The rows of a model's JSON, or why they do not fit.
pub fn transactions(value: &Value) -> Result<Vec<PdfTransaction>, String> {
    let rows = value
        .get("transactions")
        .cloned()
        .unwrap_or(Value::Array(vec![]));
    serde_json::from_value(rows).map_err(|e| e.to_string())
}

/// The holdings of a model's JSON. A reading from before holdings were
/// read has none; one that does not fit has none either, since the
/// holdings only check and name the activity, which stands without them.
pub fn holdings(value: &Value) -> Vec<firstrade_pdf::PdfHolding> {
    value
        .get("holdings")
        .cloned()
        .and_then(|rows| serde_json::from_value(rows).ok())
        .unwrap_or_default()
}

/// The header with [rows] as its activity, and what does not add up in it.
pub fn checked(header: &PdfExtract, rows: Vec<PdfTransaction>) -> (PdfExtract, Vec<String>) {
    let reading = PdfExtract {
        transactions: rows,
        ..header.clone()
    };
    let warnings = firstrade_pdf::reconcile(&reading);
    (reading, warnings)
}

/// Records a run: the attempts that failed, then the one that answered.
/// Returns the id of the answer's row.
pub fn record(
    conn: &Connection,
    run: &Run<'_>,
    result: &Result<ai::Generated<Value>, ai::ChainError>,
    now: i64,
) -> anyhow::Result<Option<String>> {
    let (failed, answered): (&[ai::Attempt], _) = match result {
        Ok(generated) => (&generated.attempts, Some(generated)),
        Err(ai::ChainError::AllFailed(attempts)) => (attempts, None),
        Err(ai::ChainError::Empty) => (&[], None),
    };
    let run_id = uuid::Uuid::now_v7().to_string();
    let tx = conn.unchecked_transaction()?;
    let insert = |position: usize,
                  model: &ai::ModelRef,
                  call: &ai::Call,
                  outcome: &str,
                  error: Option<&str>,
                  value: Option<&Value>|
     -> anyhow::Result<String> {
        let id = uuid::Uuid::now_v7().to_string();
        let checks = value.map(|v| match transactions(v) {
            Ok(rows) => checked(run.header, rows).1,
            Err(why) => vec![format!("the rows do not fit the schema: {why}")],
        });
        tx.execute(
            "INSERT INTO statement_readings
                (id, source, source_hash, reader, run_id, position, cause, model_id, provider, model,
                 outcome, error, raw_text, parsed_json, checks_json, input_text, duration_ms,
                 input_tokens, output_tokens, thought_tokens, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)",
            params![
                id,
                run.source,
                run.source_hash,
                run.reader,
                run_id,
                position as i64,
                run.cause.as_str(),
                model.id,
                call.provider.as_str(),
                model.name,
                outcome,
                error,
                call.raw_text,
                value.map(Value::to_string),
                checks.map(|c| serde_json::to_string(&c)).transpose()?,
                run.input_text,
                call.duration.as_millis() as i64,
                call.usage.input_tokens.map(|n| n as i64),
                call.usage.output_tokens.map(|n| n as i64),
                call.usage.thought_tokens.map(|n| n as i64),
                now,
            ],
        )?;
        Ok(id)
    };
    for (i, a) in failed.iter().enumerate() {
        insert(
            i,
            &a.model,
            &a.call,
            a.failure.as_str(),
            Some(&a.error),
            None,
        )?;
    }
    let answered = answered
        .map(|g| insert(failed.len(), &g.model, &g.call, OK, None, Some(&g.value)))
        .transpose()?;
    let source = format!("statement:{}", run.source);
    let origin = crate::model_errors::Origin {
        task: maia_read::config::Task::StatementExtraction.key(),
        source: &source,
    };
    crate::model_errors::log_attempts(&tx, &origin, failed, now)?;
    if let (Ok(g), Some(id)) = (result, &answered) {
        let notes = match transactions(&g.value) {
            Ok(rows) => checked(run.header, rows).1,
            Err(why) => vec![format!("the rows do not fit the schema: {why}")],
        };
        crate::model_errors::log_notes(&tx, &origin, &g.model.id, id, &notes, now)?;
    }
    tx.commit()?;
    Ok(answered)
}

/// A file's attempts, latest run first, each run in fallback order. `full`
/// adds the model's text and the page text it was sent.
pub fn list(conn: &Connection, source_hash: &str, full: bool) -> rusqlite::Result<Vec<Reading>> {
    let mut stmt = conn.prepare(
        "SELECT id, run_id, position, cause, model_id, provider, model, outcome, error, duration_ms,
                input_tokens, output_tokens, thought_tokens, reader, created_at, checks_json, parsed_json,
                CASE WHEN ?2 THEN raw_text END, CASE WHEN ?2 THEN input_text END
           FROM statement_readings WHERE source_hash = ?1
          ORDER BY created_at DESC, run_id DESC, position",
    )?;
    stmt.query_map(params![source_hash, full], |r| {
        Ok(Reading {
            id: r.get(0)?,
            run_id: r.get(1)?,
            position: r.get(2)?,
            cause: r.get(3)?,
            model_id: r.get(4)?,
            provider: r.get(5)?,
            model: r.get(6)?,
            outcome: r.get(7)?,
            error: r.get(8)?,
            duration_ms: r.get(9)?,
            input_tokens: r.get(10)?,
            output_tokens: r.get(11)?,
            thought_tokens: r.get(12)?,
            reader: r.get(13)?,
            created_at: r.get(14)?,
            checks: r
                .get::<_, Option<String>>(15)?
                .and_then(|j| serde_json::from_str(&j).ok()),
            parsed: r
                .get::<_, Option<String>>(16)?
                .and_then(|j| serde_json::from_str(&j).ok()),
            raw_text: r.get(17)?,
            input_text: r.get(18)?,
        })
    })?
    .collect()
}

/// One `ok` reading's JSON, by id, with the file it belongs to.
pub fn answer(conn: &Connection, id: &str) -> rusqlite::Result<Option<(String, Value)>> {
    use rusqlite::OptionalExtension;
    conn.query_row(
        "SELECT source_hash, parsed_json FROM statement_readings WHERE id = ?1 AND outcome = 'ok'",
        params![id],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
    )
    .optional()
    .map(|row| row.and_then(|(hash, json)| Some((hash, serde_json::from_str(&json?).ok()?))))
}
