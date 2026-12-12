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
    /// `read`, or `ocr` / `extract` for the steps of a two-step route.
    pub step: String,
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

/// Which part of a route an attempt was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// One model read the picture into the schema.
    Read,
    /// The first step of a two-step route: the picture as text.
    Ocr,
    /// The second step: the schema filled from that text.
    Extract,
}

impl Step {
    fn as_str(self) -> &'static str {
        match self {
            Step::Read => "read",
            Step::Ocr => "ocr",
            Step::Extract => "extract",
        }
    }
}

/// What the OCR step of a two-step route is told beside the picture.
pub const TRANSCRIBE_INSTRUCTION: &str = "Transcribe all the text of this receipt, line by line, \
exactly as printed, keeping each line's text and amounts together. Output only the text.";

/// One part of a run, in the order it ran.
pub enum Part<'a> {
    /// A reading (one model, or the second step of a route), with what the
    /// cleaning dropped or moved.
    Reading {
        step: Step,
        result: &'a Result<ai::Generated<ParsedReceipt>, ai::ChainError>,
        fixes: &'a [Fix],
    },
    /// The first step of a two-step route.
    Transcript(&'a Result<ai::Generated<String>, ai::ChainError>),
}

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

/// Short fingerprints of the instruction and the schema. Hashes rather than
/// version numbers, because nobody can forget to bump a hash.
fn fingerprint(text: &str) -> String {
    hex::encode(&Sha256::digest(text.as_bytes())[..6])
}

/// Records a one-model run: the attempts that failed, then the one that
/// answered, with what the cleaning dropped or moved ([fixes]) as its
/// `cleaned` check. Returns the id of the answer's row.
pub fn record(
    conn: &Connection,
    run: &Run,
    result: &Result<ai::Generated<ParsedReceipt>, ai::ChainError>,
    fixes: &[Fix],
    now: i64,
) -> anyhow::Result<Option<String>> {
    record_parts(
        conn,
        run,
        &[Part::Reading {
            step: Step::Read,
            result,
            fixes,
        }],
        now,
    )
}

/// Records the parts of one run under one `run_id`, positions counting on
/// across them. Returns the id of the last reading that answered.
pub fn record_parts(
    conn: &Connection,
    run: &Run,
    parts: &[Part<'_>],
    now: i64,
) -> anyhow::Result<Option<String>> {
    let reading_prompt = fingerprint(<ParsedReceipt as ai::StructuredOutput>::instruction());
    let schema_hash =
        fingerprint(&<ParsedReceipt as ai::StructuredOutput>::to_schema().to_string());
    let transcribe_prompt = fingerprint(TRANSCRIBE_INSTRUCTION);
    let plain = fingerprint("");
    let run_id = uuid::Uuid::now_v7().to_string();

    let tx = conn.unchecked_transaction()?;
    let mut position = 0usize;
    let mut insert = |step: Step,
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
        let (prompt_hash, schema_hash) = match step {
            Step::Ocr => (&transcribe_prompt, &plain),
            Step::Read | Step::Extract => (&reading_prompt, &schema_hash),
        };
        tx.execute(
            "INSERT INTO receipt_readings
                (id, receipt_id, run_id, position, cause, model_id, provider, model, outcome, error,
                 raw_text, parsed_json, checks_json, duration_ms, input_tokens, output_tokens,
                 thought_tokens, prompt_hash, schema_hash, image_bytes, image_mime, created_at,
                 missing_json, step)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                     ?18, ?19, ?20, ?21, ?22, ?23, ?24)",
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
                step.as_str(),
            ],
        )?;
        position += 1;
        Ok(id)
    };
    let failures = |result_attempts: &[ai::Attempt],
                    step: Step,
                    insert: &mut dyn FnMut(
        Step,
        &ai::ModelRef,
        &ai::Call,
        &str,
        Option<&str>,
        Option<&ParsedReceipt>,
        &[Fix],
    ) -> anyhow::Result<String>|
     -> anyhow::Result<()> {
        for a in result_attempts {
            insert(
                step,
                &a.model,
                &a.call,
                a.failure.as_str(),
                Some(&a.error),
                None,
                &[],
            )?;
        }
        Ok(())
    };
    let mut answered = None;
    // For the error log, once every row is in.
    let mut failed: Vec<&ai::Attempt> = Vec::new();
    let mut read: Vec<(&ai::Generated<ParsedReceipt>, String, &[Fix])> = Vec::new();
    for part in parts {
        match part {
            Part::Transcript(result) => match result {
                Ok(g) => {
                    failures(&g.attempts, Step::Ocr, &mut insert)?;
                    failed.extend(&g.attempts);
                    insert(Step::Ocr, &g.model, &g.call, OK, None, None, &[])?;
                }
                Err(ai::ChainError::AllFailed(attempts)) => {
                    failures(attempts, Step::Ocr, &mut insert)?;
                    failed.extend(attempts);
                }
                Err(ai::ChainError::Empty) => {}
            },
            Part::Reading {
                step,
                result,
                fixes,
            } => match result {
                Ok(g) => {
                    failures(&g.attempts, *step, &mut insert)?;
                    failed.extend(&g.attempts);
                    let id = insert(*step, &g.model, &g.call, OK, None, Some(&g.value), fixes)?;
                    read.push((g, id.clone(), fixes));
                    answered = Some(id);
                }
                Err(ai::ChainError::AllFailed(attempts)) => {
                    failures(attempts, *step, &mut insert)?;
                    failed.extend(attempts);
                }
                Err(ai::ChainError::Empty) => {}
            },
        }
    }
    let task = match run.cause {
        Cause::Escalate => maia_read::config::Task::ReceiptOcrBetter.key(),
        _ => maia_read::config::Task::ReceiptOcr.key(),
    };
    let source = format!("receipt:{}", run.receipt_id);
    let origin = crate::model_errors::Origin {
        task,
        source: &source,
    };
    let failed: Vec<ai::Attempt> = failed.into_iter().cloned().collect();
    crate::model_errors::log_attempts(&tx, &origin, &failed, now)?;
    let today = chrono::Utc::now().date_naive();
    for (g, id, fixes) in read {
        crate::model_errors::log_fixes(&tx, &origin, &g.model.id, &id, fixes, now)?;
        let checks = receipt_checks::run(&g.value, today);
        crate::model_errors::log_checks(&tx, &origin, &g.model.id, &id, &checks, now)?;
    }
    tx.commit()?;
    Ok(answered)
}

/// The `model_id` of a merged reading's row, which no model can have
/// (`ai_setup::valid_id` refuses it).
pub const MERGED: &str = "merged";

/// Each model's latest reading of [receipt_id] that answered, cleaned again
/// (the cleaning repeats safely, and readings older than it were saved
/// without it). Transcripts and merged readings are left out.
pub fn candidates(
    conn: &Connection,
    receipt_id: &str,
    today: chrono::NaiveDate,
) -> rusqlite::Result<Vec<crate::receipt_merge::Candidate>> {
    let mut stmt = conn.prepare(
        "SELECT id, model_id, parsed_json FROM receipt_readings r
          WHERE receipt_id = ?1 AND outcome = 'ok' AND parsed_json IS NOT NULL
            AND step != 'ocr' AND model_id != ?2
            AND created_at = (SELECT max(created_at) FROM receipt_readings o
                               WHERE o.receipt_id = r.receipt_id AND o.model_id = r.model_id
                                 AND o.outcome = 'ok' AND o.parsed_json IS NOT NULL
                                 AND o.step != 'ocr')
          ORDER BY created_at, position",
    )?;
    let rows = stmt.query_map(params![receipt_id, MERGED], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (reading_id, model_id, json) = row?;
        let Ok(mut reading) = serde_json::from_str::<ParsedReceipt>(&json) else {
            continue;
        };
        crate::receipt_normalize::clean(&mut reading, today);
        out.push(crate::receipt_merge::Candidate {
            reading_id,
            model_id,
            reading,
        });
    }
    Ok(out)
}

/// Records [merged] as a reading of its own (`model_id` `merged`, cause
/// `merge`), its sources (`{base, groups: {group: {modelId, readingId}}}`) as
/// its `raw_text`. Returns its id.
pub fn record_merge(
    conn: &Connection,
    receipt_id: &str,
    merged: &crate::receipt_merge::Merged,
    now: i64,
) -> anyhow::Result<String> {
    let id = uuid::Uuid::now_v7().to_string();
    let today = chrono::Utc::now().date_naive();
    let checks = receipt_checks::run(&merged.reading, today);
    let missing = receipt_completeness::assess(&merged.reading, &checks);
    let groups: serde_json::Map<String, Value> = merged
        .sources
        .iter()
        .map(|(group, (model, reading))| {
            (
                group.clone(),
                serde_json::json!({"modelId": model, "readingId": reading}),
            )
        })
        .collect();
    let sources = serde_json::json!({"base": merged.base, "groups": groups});
    let label = merged
        .sources
        .iter()
        .map(|(group, (model, _))| format!("{group} from {model}"))
        .collect::<Vec<_>>()
        .join(", ");
    conn.execute(
        "INSERT INTO receipt_readings
            (id, receipt_id, run_id, position, cause, model_id, provider, model, outcome,
             raw_text, parsed_json, checks_json, duration_ms, prompt_hash, schema_hash,
             image_bytes, image_mime, created_at, missing_json, step)
         VALUES (?1, ?2, ?1, 0, 'merge', ?3, ?3, ?4, ?5, ?6, ?7, ?8, 0, '', '', 0, '', ?9, ?10, 'read')",
        params![
            id,
            receipt_id,
            MERGED,
            label,
            OK,
            sources.to_string(),
            serde_json::to_string(&merged.reading)?,
            serde_json::to_string(&checks)?,
            now,
            serde_json::to_string(&missing)?,
        ],
    )?;
    Ok(id)
}

/// A receipt's attempts, latest run first, each run in fallback order. `full`
/// adds the model's text and the reading, which the receipt page leaves out.
pub fn list(conn: &Connection, receipt_id: &str, full: bool) -> rusqlite::Result<Vec<Reading>> {
    let mut stmt = conn.prepare(
        "SELECT id, run_id, position, cause, model_id, provider, model, outcome, error, duration_ms,
                input_tokens, output_tokens, thought_tokens, prompt_hash, schema_hash, image_bytes,
                image_mime, created_at, checks_json,
                CASE WHEN ?2 THEN raw_text END, CASE WHEN ?2 THEN parsed_json END, missing_json,
                step
           FROM receipt_readings WHERE receipt_id = ?1
          ORDER BY created_at DESC, run_id DESC, position",
    )?;
    stmt.query_map(params![receipt_id, full], |r| {
        Ok(Reading {
            id: r.get(0)?,
            run_id: r.get(1)?,
            position: r.get(2)?,
            cause: r.get(3)?,
            step: r.get(22)?,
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
