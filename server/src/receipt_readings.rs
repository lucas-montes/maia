//! Every attempt at reading a receipt, kept for comparing models and prompts.
//!
//! One row per model call, usable or not: what it answered, why it was
//! refused, how long it took and what it cost. `receipts.parsed_json` stays
//! the current reading and the only one matching uses; nothing here feeds back
//! into it. Server-only, never synced.

use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::receipt_checks::{self, Check};
use crate::receipt_completeness::{self, Completeness};
use crate::receipt_normalize::Fix;
use crate::receipt_ocr::ParsedReceipt;

pub const OK: &str = "ok";

/// What asked for the reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    Upload,
    Reread,
    /// A read a server restart cut short.
    Resume,
    /// A better model, after a reading that missed too much, or on request.
    Escalate,
    /// One of several models asked in turn, each answer kept.
    Each,
}

impl Cause {
    fn as_str(self) -> &'static str {
        match self {
            Cause::Upload => "upload",
            Cause::Reread => "reread",
            Cause::Resume => "resume",
            Cause::Escalate => "escalate",
            Cause::Each => "each",
        }
    }
}

/// What every attempt of one run has in common.
#[derive(Debug, Clone)]
pub struct Run {
    pub receipt_id: String,
    pub cause: Cause,
    pub image_bytes: usize,
    pub image_mime: String,
}

/// One attempt, as the API returns it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    pub id: String,
    /// Shared by the attempts of one read; `position` is the fallback order.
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
    pub prompt_hash: String,
    pub schema_hash: String,
    pub image_bytes: i64,
    pub image_mime: String,
    pub created_at: i64,
    /// The checks as they came out when it was read.
    pub checks: Option<Vec<Check>>,
    /// What it missed when it was read; `ok` rows since v27.
    pub missing: Option<Completeness>,
    /// The model's own text and the reading made of it. Only in the full list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parsed: Option<Value>,
}

/// Short fingerprints of the instruction and the schema. Hashes rather than
/// version numbers, because nobody can forget to bump a hash.
/// The `cleaned` check: failed when the cleaning dropped or moved a value,
/// saying which. It is kept with the attempt only; the reading's own checks
/// (`receipt_checks::run`) do not see it, so it does not count as missing.
fn cleaned(fixes: &[Fix]) -> Check {
    let detail: Vec<String> = fixes
        .iter()
        .map(|f| format!("{} “{}” {}", f.field, f.seen.trim(), f.done))
        .collect();
    Check {
        name: "cleaned".into(),
        status: if fixes.is_empty() {
            receipt_checks::Status::Ok
        } else {
            receipt_checks::Status::Failed
        },
        detail: detail.join("; "),
    }
}

fn fingerprint(text: &str) -> String {
    hex::encode(&Sha256::digest(text.as_bytes())[..6])
}

/// Records a run: the attempts that failed, then the one that answered, with
/// what the cleaning dropped or moved ([fixes]) as its `cleaned` check.
/// Returns the id of the answer's row.
pub fn record(
    conn: &Connection,
    run: &Run,
    result: &Result<ai::Generated<ParsedReceipt>, ai::ChainError>,
    fixes: &[Fix],
    now: i64,
) -> anyhow::Result<Option<String>> {
    let (failed, answered): (&[ai::Attempt], _) = match result {
        Ok(generated) => (&generated.attempts, Some(generated)),
        Err(ai::ChainError::AllFailed(attempts)) => (attempts, None),
        Err(ai::ChainError::Empty) => (&[], None),
    };
    let prompt_hash = fingerprint(<ParsedReceipt as ai::StructuredOutput>::instruction());
    let schema_hash =
        fingerprint(&<ParsedReceipt as ai::StructuredOutput>::to_schema().to_string());
    let run_id = uuid::Uuid::now_v7().to_string();

    let tx = conn.unchecked_transaction()?;
    let insert = |position: usize,
                  model: &ai::ModelRef,
                  call: &ai::Call,
                  outcome: &str,
                  error: Option<&str>,
                  reading: Option<&ParsedReceipt>,
                  fixes: &[Fix]|
     -> anyhow::Result<String> {
        let id = uuid::Uuid::now_v7().to_string();
        let parsed = reading.map(serde_json::to_string).transpose()?;
        let checks = reading.map(|r| receipt_checks::run(r, chrono::Utc::now().date_naive()));
        let missing = reading
            .zip(checks.as_deref())
            .map(|(r, c)| serde_json::to_string(&receipt_completeness::assess(r, c)))
            .transpose()?;
        let checks = checks
            .map(|mut c| {
                c.push(cleaned(fixes));
                serde_json::to_string(&c)
            })
            .transpose()?;
        tx.execute(
            "INSERT INTO receipt_readings
                (id, receipt_id, run_id, position, cause, model_id, provider, model, outcome, error,
                 raw_text, parsed_json, checks_json, duration_ms, input_tokens, output_tokens,
                 thought_tokens, prompt_hash, schema_hash, image_bytes, image_mime, created_at, missing_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23)",
            params![
                id,
                run.receipt_id,
                run_id,
                position as i64,
                run.cause.as_str(),
                model.id,
                call.provider.as_str(),
                model.name,
                outcome,
                error,
                call.raw_text,
                parsed,
                checks,
                call.duration.as_millis() as i64,
                call.usage.input_tokens.map(|n| n as i64),
                call.usage.output_tokens.map(|n| n as i64),
                call.usage.thought_tokens.map(|n| n as i64),
                prompt_hash,
                schema_hash,
                run.image_bytes as i64,
                run.image_mime,
                now,
                missing,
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
            &[],
        )?;
    }
    let answered = answered
        .map(|g| {
            insert(
                failed.len(),
                &g.model,
                &g.call,
                OK,
                None,
                Some(&g.value),
                fixes,
            )
        })
        .transpose()?;
    tx.commit()?;
    Ok(answered)
}

/// A receipt's attempts, latest run first, each run in fallback order. `full`
/// adds the model's text and the reading, which the receipt page leaves out.
pub fn list(conn: &Connection, receipt_id: &str, full: bool) -> rusqlite::Result<Vec<Reading>> {
    let mut stmt = conn.prepare(
        "SELECT id, run_id, position, cause, model_id, provider, model, outcome, error, duration_ms,
                input_tokens, output_tokens, thought_tokens, prompt_hash, schema_hash, image_bytes,
                image_mime, created_at, checks_json,
                CASE WHEN ?2 THEN raw_text END, CASE WHEN ?2 THEN parsed_json END, missing_json
           FROM receipt_readings WHERE receipt_id = ?1
          ORDER BY created_at DESC, run_id DESC, position",
    )?;
    stmt.query_map(params![receipt_id, full], |r| {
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
            prompt_hash: r.get(13)?,
            schema_hash: r.get(14)?,
            image_bytes: r.get(15)?,
            image_mime: r.get(16)?,
            created_at: r.get(17)?,
            checks: r
                .get::<_, Option<String>>(18)?
                .and_then(|j| serde_json::from_str(&j).ok()),
            raw_text: r.get(19)?,
            parsed: r
                .get::<_, Option<String>>(20)?
                .and_then(|j| serde_json::from_str(&j).ok()),
            missing: r
                .get::<_, Option<String>>(21)?
                .and_then(|j| serde_json::from_str(&j).ok()),
        })
    })?
    .collect()
}
