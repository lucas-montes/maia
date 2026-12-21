//! Firstrade (Apex Clearing) PDF statements: text first, then the model.
//!
//! Firstrade's CSV export only reaches back so far. Older history exists only
//! as the monthly or quarterly PDF statements Apex Clearing issues. Reading
//! one takes four steps:
//!
//! 1. **PDF → text** with poppler's `pdftotext -layout`. This keeps the
//!    activity table's columns aligned, which is the only thing that tells a
//!    DEBIT from a CREDIT, and the `WH` withholding apart from either.
//! 2. **The header is read here, in Rust.** The period line
//!    (`March 1, 2023 - March 31, 2023`) and the `Cash account <opening>
//!    <closing>` line sit at fixed places, so the model is never trusted with
//!    them.
//! 3. **The activity is read by the model.** Only the pages carrying the
//!    holdings and activity tables are sent. The disclosures and brochures that
//!    make up most of each PDF are dropped, along with the account-number
//!    lines.
//! 4. **The reading is checked, not trusted.** Opening cash plus every row's
//!    net movement has to land on the closing cash. A mismatch becomes a
//!    statement warning the review screen shows.
//!
//! [`Parser::parse`](super::Parser::parse) is pure, so all of this runs before
//! it (see `statements::run_file_source` / `run_upload`). The reading is cached
//! beside the statement store under `<hash>.<reader>.extract.json`, where
//! `<reader>` fingerprints the text, instructions and schema the model was
//! given, so changing any of them reads the PDF again. Re-dropping a file
//! then neither pays for the model again nor risks a different reading of the
//! same bytes, and the line fingerprints are built from that reading.

use std::path::PathBuf;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use super::{DocumentKind, RawDocument, SourceError, SourceId};
use crate::reads::{self, ReadFailure, failure::Attempt};
use crate::server::AppState;
use crate::statement_readings::{self, Cause};

/// How the cash warning of [`reconcile`] starts.
const CASH_OFF: &str = "PDF totals do not reconcile";

/// Everything the parser needs from one PDF statement.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PdfExtract {
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    pub opening_cash: Option<f64>,
    pub closing_cash: Option<f64>,
    #[serde(default)]
    pub transactions: Vec<PdfTransaction>,
    /// The model that read the activity, `"<id> (<model>)"`. Cached with the
    /// reading, so a re-import shows the model that actually read it.
    #[serde(default)]
    pub extracted_by: Option<String>,
    /// The `statement_readings` row it came from; `merged` when the user put it
    /// together from several, `None` for one read before readings were kept.
    #[serde(default)]
    pub reading_id: Option<String>,
    /// What the statement says was held at the period end. Empty for a
    /// reading from before holdings were read.
    #[serde(default)]
    pub holdings: Vec<PdfHolding>,
}

/// One row of the holdings table, as the model read it. The SYMBOL/CUSIP
/// column prints the ticker when there is one, else the CUSIP.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PdfHolding {
    #[serde(default)]
    pub symbol: Option<String>,
    #[serde(default)]
    pub cusip: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub quantity: Option<f64>,
    #[serde(default)]
    pub price: Option<f64>,
    #[serde(default)]
    pub value: Option<f64>,
}

impl PdfHolding {
    /// Whether an activity row's description is about this holding: it
    /// starts with the holding's name, as both tables print it.
    pub fn names(&self, description: &str) -> bool {
        let words = |s: &str| {
            s.split_whitespace()
                .map(str::to_uppercase)
                .collect::<Vec<_>>()
        };
        let name = words(&self.name);
        !name.is_empty() && words(description).starts_with(&name)
    }
}

/// One activity row as the model read it. Amounts are positive magnitudes in
/// the column they were printed under.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PdfTransaction {
    /// `YYYY-MM-DD`.
    pub date: String,
    #[serde(default)]
    pub section: Option<String>,
    /// The TRANSACTION column verbatim: `BOUGHT`, `SOLD`, `DIVIDEND`,
    /// `INTEREST`, `WIRE`, `JOURNAL`, `REC`, …
    pub action: String,
    #[serde(default)]
    pub symbol: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub quantity: Option<f64>,
    #[serde(default)]
    pub price: Option<f64>,
    #[serde(default)]
    pub debit: Option<f64>,
    #[serde(default)]
    pub credit: Option<f64>,
    #[serde(default)]
    pub withheld: Option<f64>,
    #[serde(default)]
    pub cusip: Option<String>,
}

impl PdfTransaction {
    /// Net cash movement: credit, less debit, less tax withheld.
    pub fn net(&self) -> f64 {
        let magnitude = |value: Option<f64>| value.map(f64::abs).unwrap_or(0.0);
        magnitude(self.credit) - magnitude(self.debit) - magnitude(self.withheld)
    }

    /// True when the row moves no cash at all: a security received, delivered
    /// or journaled between account types.
    pub fn moves_no_cash(&self) -> bool {
        [self.debit, self.credit, self.withheld]
            .iter()
            .all(|value| value.map(|v| v.abs() < 0.005).unwrap_or(true))
    }
}

/// One PDF made ready for a model: its text pages kept, its header read by
/// code, and the fingerprint of what the model is given.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub source_hash: String,
    pub reader: String,
    pub activity: String,
    pub header: PdfExtract,
}

/// Turns the PDF in `docs` into text and reads its header. `None` when there
/// is no PDF (a CSV export needs nothing from here).
pub async fn prepare(
    state: &AppState,
    docs: &[RawDocument],
) -> Result<Option<Prepared>, SourceError> {
    let Some(doc) = docs.iter().find(|doc| doc.kind == DocumentKind::Pdf) else {
        return Ok(None);
    };
    let text = pdf_to_text(&state.config.pdftotext_bin, &doc.bytes).await?;
    let header = read_header(&text);
    if header.period_start.is_none() {
        return Err(SourceError::malformed(
            "this PDF has no Firstrade statement period; is it an account statement?",
        ));
    }
    let activity = activity_text(&text);
    Ok(Some(Prepared {
        source_hash: super::hash_documents(docs),
        reader: reader_fingerprint(&activity),
        activity,
        header,
    }))
}

// ---- The reading state machine, for statement PDFs (`crate::reads`) ----

/// The file's row in the machine; for a PDF read before the machine existed,
/// the one its saved reading file implies.
pub fn record(
    state: &AppState,
    conn: &rusqlite::Connection,
    source_hash: &str,
) -> rusqlite::Result<Option<reads::Record>> {
    reads::load_statement(conn, source_hash, || {
        let (reading, reader) = legacy_reading(state, source_hash)?;
        let passes = reconcile(&reading).is_empty();
        Some((serde_json::to_string(&reading).ok()?, reader, passes))
    })
}

/// The reading a row holds as current.
pub fn current_of(record: &reads::Record) -> Option<PdfExtract> {
    serde_json::from_str(record.current_json.as_deref()?).ok()
}

/// One move for a statement file, from where it stands.
pub fn move_statement(
    state: &AppState,
    conn: &rusqlite::Connection,
    source_hash: &str,
    event: reads::Event,
) -> Result<(reads::Record, Vec<reads::Effect>), reads::MoveError> {
    let from = record(state, conn, source_hash)?;
    reads::apply(
        conn,
        reads::Kind::Statement,
        source_hash,
        from,
        event,
        crate::db::server_time_ms(),
    )
}

/// Makes [reading] current for the file.
pub fn set_current(
    conn: &rusqlite::Connection,
    prepared: &Prepared,
    reading: &PdfExtract,
) -> rusqlite::Result<()> {
    let json = serde_json::to_string(reading).unwrap_or_default();
    reads::set_current(
        conn,
        reads::Kind::Statement,
        &prepared.source_hash,
        reading.reading_id.as_deref(),
        Some(&json),
        Some(&prepared.reader),
    )
}

fn db_error(e: impl std::fmt::Display) -> SourceError {
    SourceError::malformed(format!("recording the reading failed: {e}"))
}

/// The strategy that reads new statements, when one is chosen and can run.
pub fn automatic(state: &AppState) -> Option<String> {
    state
        .ai()
        .automatic(maia_read::ai_setup::ReadKind::Statement)
        .map(|s| s.id.clone())
}

const NO_STRATEGY: &str = "no strategy reads statements: choose one in AI › Strategies";

/// Reads the PDF in `docs` as an import does. The same bytes read the same
/// way keep the reading they have. An import a restart cut short carries on
/// with its strategy; otherwise the strategy that reads new statements reads
/// them ([run]). Every call is kept in `statement_readings`; the current
/// reading is the file's row in `document_reads`.
pub async fn extract(
    state: &AppState,
    docs: &[RawDocument],
) -> Result<Option<PdfExtract>, SourceError> {
    let Some(prepared) = prepare(state, docs).await? else {
        return Ok(None);
    };
    let hash = prepared.source_hash.clone();
    {
        let conn = state.db.get().map_err(db_error)?;
        let row = record(state, &conn, &hash).map_err(db_error)?;
        let current = row.as_ref().and_then(current_of);
        match (&row, current) {
            (Some(row), Some(current))
                if row.reader.as_deref() == Some(prepared.reader.as_str()) =>
            {
                tracing::info!(hash = %hash, "firstrade pdf: reusing its reading");
                return Ok(Some(current));
            }
            // Read again from the page now: it keeps the reading it has.
            (Some(row), Some(current)) if row.state.busy() => return Ok(Some(current)),
            // An import a restart cut short: carry on.
            (Some(row), None) if row.state.busy() => {
                move_statement(state, &conn, &hash, reads::Event::Restart).map_err(db_error)?;
            }
            _ => {
                let strategy = match (automatic(state), prepared.activity.is_empty()) {
                    (Some(id), _) => id,
                    // Nothing for a model to read: no strategy is needed.
                    (None, true) => String::new(),
                    (None, false) => return Err(SourceError::Config(NO_STRATEGY.into())),
                };
                move_statement(state, &conn, &hash, reads::Event::Read { strategy })
                    .map_err(db_error)?;
            }
        }
    }
    if prepared.activity.is_empty() {
        // Nothing for a model to read: the header is the reading.
        let conn = state.db.get().map_err(db_error)?;
        move_statement(state, &conn, &hash, reads::Event::Start).map_err(db_error)?;
        set_current(&conn, &prepared, &prepared.header).map_err(db_error)?;
        let passes = reconcile(&prepared.header).is_empty();
        move_statement(
            state,
            &conn,
            &hash,
            reads::Event::Finished {
                current: Some(passes),
            },
        )
        .map_err(db_error)?;
        return Ok(Some(prepared.header));
    }
    run(state, &prepared, Cause::Import).await?;
    let conn = state.db.get().map_err(db_error)?;
    let row = record(state, &conn, &hash).map_err(db_error)?;
    row.as_ref().and_then(current_of).map(Some).ok_or_else(|| {
        SourceError::malformed(
            row.and_then(|r| r.last_failure)
                .map(|f| f.summary)
                .unwrap_or_else(|| "no model could read it".into()),
        )
    })
}

/// Reads a queued file with its strategy (the one that reads new statements
/// when it has none): the steps it has not done, in order, each answer kept
/// when it adds up better ([answer]), until the strategy stops
/// (`ai_setup::stops`). The file then rests by the reading it has.
pub async fn run(state: &AppState, prepared: &Prepared, cause: Cause) -> Result<(), SourceError> {
    let hash = &prepared.source_hash;
    let ai = state.ai();
    let started = {
        let conn = state.db.get().map_err(db_error)?;
        move_statement(state, &conn, hash, reads::Event::Start).map_err(db_error)?
    };
    let record = started.0;
    let strategy = record
        .strategy_id
        .as_deref()
        .and_then(|id| ai.setup.strategy(id))
        .or_else(|| ai.automatic(maia_read::ai_setup::ReadKind::Statement));
    let Some(strategy) = strategy else {
        return finish(state, hash, Some(ReadFailure::no_strategy(NO_STRATEGY)));
    };
    let mut answered_any = false;
    let mut failed = Vec::new();
    let mut resting = Vec::new();
    for (position, route) in ai.steps(strategy, &record.steps_done) {
        let Some(model) = ai.models.get(&route.model_id) else {
            continue;
        };
        // An import asks a resting model all the same: a file that fails to
        // import is not tried again by itself.
        if cause == Cause::Scheduled
            && let Some(rest) = ai.rested(&route).await
        {
            resting.push(rest);
            continue;
        }
        tracing::info!(hash = %hash, strategy = %strategy.name, model = %route.model_id, "firstrade pdf: reading with one step");
        let chain = ai::ModelChain::new(vec![model.clone()]);
        let result = read(state, prepared, &chain, cause).await;
        let ok = result.is_ok();
        if let Err(attempts) = &result {
            failed.extend(attempts.iter().cloned());
        }
        answered_any |= ok;
        let passes = match answer(state, prepared, result) {
            Ok(passes) => passes.unwrap_or(false),
            Err(e) => {
                tracing::error!(hash = %hash, error = %e, "firstrade pdf: reading not saved");
                return finish(state, hash, Some(ReadFailure::not_saved(e)));
            }
        };
        let marked = state
            .db
            .get()
            .map_err(anyhow::Error::from)
            .and_then(|conn| {
                Ok(reads::step_done(
                    &conn,
                    reads::Kind::Statement,
                    hash,
                    position,
                )?)
            });
        if let Err(e) = marked {
            tracing::warn!(hash = %hash, error = %e, "firstrade pdf: step not marked as done");
        }
        if crate::ai_setup::stops(strategy.logic, ok, passes) {
            break;
        }
    }
    let failure = (!answered_any).then(|| ReadFailure::unread(failed, resting));
    finish(state, hash, failure)
}

/// Ends a file's read: it rests by the reading it has. [failure]: why no step
/// answered.
fn finish(state: &AppState, hash: &str, failure: Option<ReadFailure>) -> Result<(), SourceError> {
    let conn = state.db.get().map_err(db_error)?;
    let from = record(state, &conn, hash).map_err(db_error)?;
    let current = from
        .as_ref()
        .and_then(current_of)
        .map(|c| reconcile(&c).is_empty());
    if let Some(failure) = &failure {
        tracing::warn!(hash = %hash, error = %failure.summary, "firstrade pdf: no step read it");
    }
    let from = from.map(|r| reads::Record {
        last_failure: failure,
        ..r
    });
    reads::apply(
        &conn,
        reads::Kind::Statement,
        hash,
        from,
        reads::Event::Finished { current },
        crate::db::server_time_ms(),
    )
    .map_err(db_error)?;
    Ok(())
}

/// Takes one step's answer: it becomes current when the file has no reading,
/// otherwise only when it adds up better. Returns whether the current reading
/// adds up now, `None` when there is none.
pub fn answer(
    state: &AppState,
    prepared: &Prepared,
    result: Result<(PdfExtract, Vec<String>), Vec<Attempt>>,
) -> Result<Option<bool>, SourceError> {
    let conn = state.db.get().map_err(db_error)?;
    let from = record(state, &conn, &prepared.source_hash).map_err(db_error)?;
    let current = from.as_ref().and_then(current_of);
    let current_problems = current.as_ref().map(reconcile);
    let Ok((reading, problems)) = result else {
        return Ok(current_problems.map(|p| p.is_empty()));
    };
    // A reading the user fixed or put together stays: a model's answer is kept
    // among the readings to compare, never staged over it.
    let fixed = current
        .as_ref()
        .is_some_and(|c| c.reading_id.as_deref() == Some(statement_readings::MERGED));
    let better = !fixed
        && current_problems
            .as_ref()
            .is_none_or(|now| adds_up_better(&problems, now));
    if reads::machine::keeps(current.is_some(), better) {
        set_current(&conn, prepared, &reading).map_err(db_error)?;
        return Ok(Some(problems.is_empty()));
    }
    Ok(current_problems.map(|p| p.is_empty()))
}

/// Asks [models] for the activity of [prepared], records every call, and
/// returns the reading with what does not add up in it, or how each model
/// failed.
pub async fn read(
    state: &AppState,
    prepared: &Prepared,
    models: &ai::ModelChain,
    cause: Cause,
) -> Result<(PdfExtract, Vec<String>), Vec<Attempt>> {
    let header = &prepared.header;
    let prompt = format!(
        "Statement period: {} to {}.\n\n{}",
        header.period_start.as_deref().unwrap_or("?"),
        header.period_end.as_deref().unwrap_or("?"),
        prepared.activity,
    );
    let result = models
        .generate_json_waiting(SYSTEM, &prompt, &schema())
        .await;
    let run = statement_readings::Run {
        source: SourceId::Firstrade.as_str(),
        source_hash: &prepared.source_hash,
        reader: &prepared.reader,
        cause,
        input_text: &prepared.activity,
        header,
    };
    let reading_id = match state.db.get() {
        Ok(conn) => statement_readings::record(&conn, &run, &result, crate::db::server_time_ms())
            .inspect_err(
                |e| tracing::warn!(error = %e, "firstrade pdf: could not record the reading"),
            )
            .ok()
            .flatten(),
        Err(e) => {
            tracing::warn!(error = %e, "firstrade pdf: could not record the reading");
            None
        }
    };
    let generated = result.map_err(|error| reads::failure::attempts(&error))?;
    let rows = statement_readings::transactions(&generated.value).map_err(|error| {
        vec![Attempt {
            model_id: generated.model.id.clone(),
            model: generated.model.name.clone(),
            failure: ai::Failure::SchemaMismatch.as_str().into(),
            error: error.to_string(),
        }]
    })?;
    let (mut reading, problems) = statement_readings::checked(header, rows);
    reading.holdings = statement_readings::holdings(&generated.value);
    reading.extracted_by = Some(generated.model.to_string());
    reading.reading_id = reading_id;
    Ok((reading, problems))
}

/// Whether a reading with [these] problems adds up better than one with
/// [those]: the cash first, then the count.
pub fn adds_up_better(these: &[String], those: &[String]) -> bool {
    let cash = |problems: &[String]| problems.iter().any(|p| p.starts_with(CASH_OFF));
    (cash(these), these.len()) < (cash(those), those.len())
}

/// A short fingerprint of everything the model is given for one PDF.
fn reader_fingerprint(activity: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    for part in [SYSTEM, &schema().to_string(), activity] {
        digest.update(part.as_bytes());
        digest.update([0]);
    }
    hex::encode(&digest.finalize()[..6])
}

/// The reading a PDF was staged from before the machine kept it, saved as
/// `<store>/firstrade/<hash>[.<reader>].extract.json`: the newest one, and its
/// reader (empty for the oldest files, which had none in the name).
fn legacy_reading(state: &AppState, source_hash: &str) -> Option<(PdfExtract, String)> {
    let dir = state
        .config
        .statements
        .store
        .join(SourceId::Firstrade.as_str());
    let newest = std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let rest = name
                .strip_prefix(source_hash)?
                .strip_suffix(".extract.json")?;
            let reader = rest.strip_prefix('.').unwrap_or(rest).to_string();
            Some((
                entry.metadata().ok()?.modified().ok()?,
                entry.path(),
                reader,
            ))
        })
        .max_by_key(|(modified, _, _)| *modified)?;
    let reading = serde_json::from_slice(&std::fs::read(&newest.1).ok()?).ok()?;
    Some((reading, newest.2))
}

/// Runs `pdftotext -layout - -`, with the PDF on stdin and the text on stdout.
pub async fn pdf_to_text(bin: &str, bytes: &[u8]) -> Result<String, SourceError> {
    let mut child = tokio::process::Command::new(bin)
        .args(["-layout", "-enc", "UTF-8", "-", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                SourceError::Config(format!(
                    "`{bin}` was not found; install poppler-utils or set pdftotext_bin"
                ))
            } else {
                SourceError::Io {
                    path: bin.to_string(),
                    source: error,
                }
            }
        })?;
    let mut stdin = child.stdin.take().expect("stdin was piped");
    let input = bytes.to_vec();
    // Written from its own task: a large PDF can fill the pipe before
    // pdftotext starts writing, and waiting on both from one task would
    // deadlock.
    let writer = tokio::spawn(async move {
        let _ = stdin.write_all(&input).await;
        drop(stdin);
    });
    let output = child
        .wait_with_output()
        .await
        .map_err(|source| SourceError::Io {
            path: bin.to_string(),
            source,
        })?;
    let _ = writer.await;
    if !output.status.success() {
        return Err(SourceError::malformed(format!(
            "pdftotext failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The left margin prints `STATEMENT ACCOUNT` vertically, one letter per
/// line, so many lines start with a lone capital and a run of spaces. That
/// letter is noise to both this parser and the model.
fn strip_margin(line: &str) -> &str {
    let mut chars = line.char_indices();
    match (chars.next(), chars.next(), chars.next()) {
        (Some((_, c)), Some((_, ' ')), Some((_, ' '))) if c.is_ascii_uppercase() => {
            line[1..].trim_start()
        }
        (Some((_, c)), None, None) if c.is_ascii_uppercase() => "",
        _ => line.trim_start(),
    }
}

fn parse_long_date(raw: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(raw.trim(), "%B %d, %Y").ok()
}

/// `$2,350.47`, `-9.65`, `(1.00)` → a number.
fn parse_money(raw: &str) -> Option<f64> {
    let raw = raw.trim();
    let negative = raw.starts_with('-') || (raw.starts_with('(') && raw.ends_with(')'));
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    if cleaned.is_empty() || !cleaned.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let value: f64 = cleaned.parse().ok()?;
    Some(if negative { -value } else { value })
}

/// Period and cash balances from the summary page.
pub fn read_header(text: &str) -> PdfExtract {
    let mut out = PdfExtract::default();
    for line in text.lines() {
        let line = strip_margin(line);
        if out.period_start.is_none() {
            if let Some((start, end)) = line.split_once(" - ") {
                if let (Some(start), Some(end)) = (parse_long_date(start), parse_long_date(end)) {
                    out.period_start = Some(start.to_string());
                    out.period_end = Some(end.to_string());
                    continue;
                }
            }
        }
        if out.opening_cash.is_none() {
            if let Some(rest) = line.strip_prefix("Cash account") {
                let amounts: Vec<f64> = rest.split_whitespace().filter_map(parse_money).collect();
                if amounts.len() >= 2 {
                    out.opening_cash = Some(amounts[0]);
                    out.closing_cash = Some(amounts[1]);
                }
            }
        }
    }
    out
}

/// The holdings and activity tables, ready for the model.
///
/// A page (pdftotext separates them with a form feed) is kept when it carries
/// the holdings header (`SYMBOL/`) or the activity header (`TRANSACTION
/// DATE`). Anything from `IMPORTANT INFORMATION` onwards is dropped, and so are
/// the lines that repeat the account number.
///
/// "Executed Trades Pending Settlement" is cut out, from its `TRADE
/// SETTLEMENT` header to its `Total` line, across a page break if it runs on:
/// those trades have moved no cash yet, the statement's cash leaves them out,
/// and the next statement lists each one again under Buy / Sell, dated the day
/// it settled. Kept, they would be booked twice and break the cash check.
pub fn activity_text(text: &str) -> String {
    let mut kept = Vec::new();
    let mut pending = false;
    for page in text.split('\x0c') {
        let has_table = page.lines().any(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            words.windows(2).any(|pair| pair == ["TRANSACTION", "DATE"])
                || words.iter().any(|word| word.starts_with("SYMBOL/"))
        });
        if !has_table {
            continue;
        }
        let mut lines = Vec::new();
        for line in page.lines() {
            let line = strip_margin(line);
            if line.starts_with("IMPORTANT INFORMATION") {
                break;
            }
            if line.is_empty() || line.contains("ACCOUNT NUMBER") || line.starts_with("PAGE ") {
                continue;
            }
            if starts_pending(line) {
                pending = true;
            }
            if pending {
                // Its own total ends it; any other total means it ended unseen.
                if line.starts_with("Total ") {
                    pending = false;
                    if line.starts_with("Total Executed Trades Pending Settlement") {
                        continue;
                    }
                } else {
                    continue;
                }
            }
            lines.push(line.trim_end());
        }
        kept.push(lines.join("\n"));
    }
    kept.join("\n\n")
}

/// The pending section's title, or its header, the only one with a
/// settlement date column (`TRADE  SETTLEMENT  ACCOUNT`).
fn starts_pending(line: &str) -> bool {
    let words: Vec<&str> = line.split_whitespace().collect();
    line.starts_with("EXECUTED TRADES PENDING SETTLEMENT")
        || (words.contains(&"TRADE") && words.contains(&"SETTLEMENT"))
}

/// Checks that the reading accounts for the cash, and that every row falls
/// inside the period.
pub fn reconcile(reading: &PdfExtract) -> Vec<String> {
    let mut warnings = Vec::new();
    if let (Some(opening), Some(closing)) = (reading.opening_cash, reading.closing_cash) {
        let moved: f64 = reading.transactions.iter().map(PdfTransaction::net).sum();
        let off = opening + moved - closing;
        if off.abs() > 0.005 {
            warnings.push(format!(
                "PDF totals do not reconcile: opening ${opening:.2} + activity ${moved:.2} is off from closing ${closing:.2} by ${off:.2}; check the lines against the statement"
            ));
        }
    }
    let day = |s: &Option<String>| {
        s.as_deref()
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
    };
    if let (Some(start), Some(end)) = (day(&reading.period_start), day(&reading.period_end)) {
        for row in &reading.transactions {
            if let Some(date) = NaiveDate::parse_from_str(&row.date, "%Y-%m-%d").ok() {
                if date < start || date > end {
                    warnings.push(format!(
                        "{} {} on {} is outside the statement period {start} – {end}",
                        row.action, row.description, row.date
                    ));
                }
            }
        }
    }
    warnings
}

const SYSTEM: &str = "You read the account activity of a US brokerage statement (Firstrade, cleared by Apex Clearing). \
The text was extracted from a PDF with its column layout preserved. \
Return one entry per transaction row in the ACCOUNT ACTIVITY tables, in the order printed, in `transactions`, and one entry per security in the holdings table (the one with a SYMBOL/CUSIP column), in `holdings`. \
A row starts with a TRANSACTION word (BOUGHT, SOLD, DIVIDEND, INTEREST, WIRE, JOURNAL, REC, DEL, …) and a MM/DD/YY date. \
The indented lines under it continue its description: join them, with single spaces, into `description`, but put the CUSIP into `cusip` instead. \
Skip the 'Total …' rows, section titles and column headers. \
Copy every number exactly as printed, as a positive number without $ or commas. \
The amount columns are, left to right, QUANTITY, PRICE, DEBIT, CREDIT: put each number in the field of the column it is aligned under. \
A BOUGHT row has a debit; a SOLD, DIVIDEND or INTEREST row has a credit. \
The amount furthest right on a row is its debit or credit, never its price; a DIVIDEND's per-share rate (e.g. 0.125) is its `price`, not its quantity. \
An amount marked WH is tax withheld: put it in `withheld`, not in debit. \
A field whose column is empty on that row is null; never write 0 for it, never compute or guess one. \
Check before you answer: each section's rows add up to its 'Total …' row (debits and credits apart); when they do not, look again for a missed row or a misplaced amount. \
`date` is the row's date as YYYY-MM-DD (the years are 20YY). \
`symbol` is the ticker: take it from the holdings table when the same security is listed there, otherwise give the US ticker only if you are certain of it, otherwise null. \
`section` is the table the row is under. \
In `holdings`, `name` is the DESCRIPTION column; the SYMBOL/CUSIP column holds a ticker (put it in `symbol`) or, when there is none, a 9-character CUSIP (put it in `cusip`); `quantity`, `price` and `value` (MARKET VALUE) are copied as printed. Skip the Total rows and the cash lines. \
Write both lists even when one is empty.";

/// Gemini `responseSchema` dialect, hand-written for `nullable` and `enum` as
/// in `receipt_ocr`.
pub fn schema() -> Value {
    let number = |description: &str| json!({ "type": "number", "nullable": true, "description": description });
    let text = |description: &str| json!({ "type": "string", "description": description });
    let nullable_text = |description: &str| json!({ "type": "string", "nullable": true, "description": description });
    json!({
        "type": "object",
        "properties": {
            "transactions": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "date": text("YYYY-MM-DD"),
                        "section": {
                            "type": "string",
                            "nullable": true,
                            "enum": ["buy_sell", "dividends_interest", "funds", "securities", "misc"],
                        },
                        "action": text("the TRANSACTION column verbatim"),
                        "symbol": nullable_text("ticker"),
                        "description": text("description lines joined"),
                        "quantity": number("QUANTITY column, signed as printed"),
                        "price": number("PRICE column"),
                        "debit": number("DEBIT column"),
                        "credit": number("CREDIT column"),
                        "withheld": number("amount marked WH"),
                        "cusip": nullable_text("CUSIP"),
                    },
                    "required": ["date", "action", "description"],
                },
            },
            "holdings": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "name": text("DESCRIPTION column"),
                        "symbol": nullable_text("ticker, when the SYMBOL/CUSIP column shows one"),
                        "cusip": nullable_text("CUSIP, when the SYMBOL/CUSIP column shows one"),
                        "quantity": number("QUANTITY column"),
                        "price": number("PRICE column"),
                        "value": number("MARKET VALUE column"),
                    },
                    "required": ["name"],
                },
            },
        },
        "required": ["transactions", "holdings"],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A statement page as `pdftotext -layout` prints it, with the personal
    /// details replaced.
    fn fixture() -> String {
        std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/statements/firstrade-2023-03.txt"
        ))
        .expect("fixture")
    }

    #[test]
    fn reads_the_period_and_cash_from_the_summary() {
        let header = read_header(&fixture());
        assert_eq!(header.period_start.as_deref(), Some("2023-03-01"));
        assert_eq!(header.period_end.as_deref(), Some("2023-03-31"));
        assert_eq!(header.opening_cash, Some(726.86));
        assert_eq!(header.closing_cash, Some(2350.47));
    }

    #[test]
    fn keeps_only_the_tables_and_drops_the_account_number() {
        let text = activity_text(&fixture());
        assert!(text.contains("SOLD"), "{text}");
        assert!(text.contains("INTEREST ON CREDIT BALANCE"), "{text}");
        assert!(text.contains("VANGUARD S&P 500 ETF"), "{text}");
        assert!(!text.contains("ACCOUNT NUMBER"), "{text}");
        assert!(!text.contains("Statement of Financial Condition"), "{text}");
        assert!(!text.contains("PAGE 2 OF"), "{text}");
        // The vertical margin letters are gone.
        assert!(!text.lines().any(|line| line.len() == 1), "{text}");
    }

    /// As `pdftotext -layout` prints it: a pending section that starts on one
    /// page and ends on the next, between two kept sections.
    const PENDING: &str = "\
S                                   ACCOUNT
     TRANSACTION     DATE           TYPE    DESCRIPTION               QUANTITY      PRICE       DEBIT     CREDIT
     DI V I D E N D S A ND I NT E RE S T
T    INTEREST        09/16/22       C         INTEREST ON CREDIT BALANCE                                    0.03
     Total Dividends And Interest                                                                $6.02   $40.24
C                    TRADE       SETTLEMENT    ACCOUNT
     TRANSACTION     DATE        DATE          TYPE       DESCRIPTION      QUANTITY      PRICE        DEBIT   CREDIT
C    BOUGHT          09/29/22 10/03/22         C          INTEL CORP            10     $26.3968    $263.97
A                                                         CUSIP: 458140100
\x0c
T   EXECUTED TRADES PENDING SETTLEMENT (CONTINUED)
S                  TRADE      SETTLEMENT   ACCOUNT
     TRANSACTION     DATE        DATE          TYPE       DESCRIPTION      QUANTITY      PRICE        DEBIT   CREDIT
     SOLD            09/30/22 10/04/22         C          VANGUARD S&P 500       1    $360.00                 $360.00
U    Total Executed Trades Pending Settlement                                                      $263.97 $360.00
     F U N D S P A I D A N D R E C E I V E D
     WIRE            09/30/22       C         WIRE FUNDS RECEIVED                                            500.00
     Total Funds Paid And Received                                                                         $500.00
";

    #[test]
    fn trades_pending_settlement_are_cut_out_across_pages() {
        let text = activity_text(PENDING);
        assert!(text.contains("INTEREST ON CREDIT BALANCE"), "{text}");
        assert!(text.contains("Total Dividends And Interest"), "{text}");
        assert!(
            text.contains("WIRE FUNDS RECEIVED"),
            "the section after it is kept: {text}"
        );
        assert!(text.contains("Total Funds Paid And Received"), "{text}");
        for gone in [
            "BOUGHT",
            "SOLD",
            "SETTLEMENT",
            "INTEL",
            "VANGUARD",
            "263.97",
        ] {
            assert!(!text.contains(gone), "{gone} should be cut: {text}");
        }
    }

    #[test]
    fn a_pending_section_without_its_total_ends_at_the_next_total() {
        let text = activity_text(
            "     TRANSACTION DATE\n     TRADE  SETTLEMENT  ACCOUNT\n     BOUGHT 09/29/22 10/03/22 X 1 $1.00 $1.00\n     Total Buy / Sell Transactions $5.00\n     WIRE 09/30/22 C WIRE 5.00\n",
        );
        assert!(!text.contains("BOUGHT"), "{text}");
        assert!(text.contains("WIRE 09/30/22"), "{text}");
    }

    #[test]
    fn what_the_model_is_given_names_the_saved_reading() {
        assert_eq!(reader_fingerprint("a"), reader_fingerprint("a"));
        assert_ne!(reader_fingerprint("a"), reader_fingerprint("b"));
    }

    /// Over real statements: `MAIA_FIRSTRADE_PDFS=<dir> cargo test -p maia
    /// real_statements -- --ignored --nocapture`. Every dated row on an
    /// activity page reaches the model unless its line names a settlement
    /// date, and nothing of the pending section does.
    #[test]
    #[ignore]
    fn real_statements_keep_every_settled_row_and_no_pending_one() {
        let dir = std::env::var("MAIA_FIRSTRADE_PDFS").expect("set MAIA_FIRSTRADE_PDFS");
        // `BOUGHT 06/15/22 …`; a pending row has a second date: `09/29/22 10/03/22`.
        let date = |w: &str| w.len() == 8 && w.as_bytes()[2] == b'/' && w.as_bytes()[5] == b'/';
        let row = |line: &str| {
            let words: Vec<&str> = strip_margin(line).split_whitespace().collect();
            words.len() > 2 && words[0].chars().all(|c| c.is_ascii_uppercase()) && date(words[1])
        };
        let pending_row = |line: &str| {
            row(line) && date(strip_margin(line).split_whitespace().nth(2).unwrap_or(""))
        };
        let mut files = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "pdf") {
                continue;
            }
            let out = std::process::Command::new("pdftotext")
                .arg("-layout")
                .arg(&path)
                .arg("-")
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&out.stdout);
            let kept = activity_text(&text);
            let settled = text.lines().filter(|l| row(l) && !pending_row(l)).count();
            let pending = text.lines().filter(|l| pending_row(l)).count();
            let sent = kept.lines().filter(|l| row(l)).count();
            println!(
                "{}: {sent} rows sent, {pending} pending cut",
                path.file_name().unwrap().to_string_lossy()
            );
            assert!(!kept.contains("SETTLEMENT"), "{}", path.display());
            assert_eq!(sent, settled, "{}", path.display());
            files += 1;
        }
        assert!(files > 0);
    }

    #[test]
    fn a_statement_with_no_activity_has_no_activity_text() {
        assert!(
            activity_text("March 1, 2023 - March 31, 2023\n Cash account $1.00 $1.00\n").is_empty()
        );
    }

    fn row(
        action: &str,
        debit: Option<f64>,
        credit: Option<f64>,
        withheld: Option<f64>,
    ) -> PdfTransaction {
        PdfTransaction {
            date: "2023-03-16".into(),
            action: action.into(),
            debit,
            credit,
            withheld,
            ..Default::default()
        }
    }

    /// The real March 2023 activity: it lands exactly on the closing cash.
    fn march() -> PdfExtract {
        PdfExtract {
            period_start: Some("2023-03-01".into()),
            period_end: Some("2023-03-31".into()),
            opening_cash: Some(726.86),
            closing_cash: Some(2350.47),
            extracted_by: None,
            reading_id: None,
            holdings: vec![],
            transactions: vec![
                row("SOLD", None, Some(1568.70), None),
                row("DIVIDEND", None, Some(58.40), Some(8.76)),
                row("INTEREST", None, Some(0.21), None),
                row("DIVIDEND", None, Some(5.95), Some(0.89)),
            ],
        }
    }

    #[test]
    fn a_complete_reading_reconciles() {
        assert!(reconcile(&march()).is_empty(), "{:?}", reconcile(&march()));
    }

    #[test]
    fn a_missed_row_is_reported() {
        let mut reading = march();
        reading.transactions.remove(2);
        let warnings = reconcile(&reading);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("by $-0.21"), "{}", warnings[0]);
    }

    #[test]
    fn a_row_outside_the_period_is_reported() {
        let mut reading = march();
        reading.transactions[2].date = "2023-04-16".into();
        assert!(
            reconcile(&reading)
                .iter()
                .any(|w| w.contains("outside the statement period"))
        );
    }

    #[test]
    fn withholding_is_netted_and_security_moves_carry_no_cash() {
        assert!((row("DIVIDEND", None, Some(58.40), Some(8.76)).net() - 49.64).abs() < 1e-9);
        assert!(row("JOURNAL", None, None, None).moves_no_cash());
        assert!(!row("JOURNAL", Some(0.32), None, None).moves_no_cash());
    }

    #[test]
    fn money_parses_dollars_commas_and_signs() {
        assert_eq!(parse_money("$2,350.47"), Some(2350.47));
        assert_eq!(parse_money("-9.65"), Some(-9.65));
        assert_eq!(parse_money("(1.00)"), Some(-1.0));
        assert_eq!(parse_money("WH"), None);
    }
}
