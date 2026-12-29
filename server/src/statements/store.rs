//! Persistence for staged statements, duplicate detection, transfer matching
//! and explicit import into draft transactions.

use std::collections::{HashMap, HashSet};

use anyhow::{Context, bail};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use super::{
    LINE_NS, STATEMENT_NS, TRANSACTION_NS, TRANSFER_NS,
    draft::{
        LineKind, SaveOutcome, StatementDraft, StatementLineDraft, SuggestedType, TradeDetails,
        TradeSide,
    },
    root_for_source, stable_uuid,
};
use crate::db;

#[derive(Default, Debug, Clone, Copy)]
struct Counts {
    total: usize,
    pending: usize,
    imported: usize,
    skipped: usize,
    informational: usize,
    duplicate: usize,
    error: usize,
}

/// What a line stores in `metadata_json`: the source's own metadata, plus the
/// trade's structured details under `"trade"` when the line is one. The
/// details are written by the store rather than by each parser so every
/// source stores them under the same key, in the same shape.
fn line_metadata(line: &StatementLineDraft) -> serde_json::Value {
    let mut metadata = line.metadata.clone();
    if let Some(trade) = &line.trade {
        let details = serde_json::to_value(trade).unwrap_or(serde_json::Value::Null);
        match metadata.as_object_mut() {
            Some(object) => {
                object.insert("trade".to_string(), details);
            }
            None => metadata = serde_json::json!({ "trade": details }),
        }
    }
    metadata
}

/// The trade a stored line describes, read back from its `metadata_json`.
/// `None` for a line that is not a trade, or one staged before trades kept
/// their details.
pub fn stored_trade(metadata_json: Option<&str>) -> Option<TradeDetails> {
    let metadata: serde_json::Value = serde_json::from_str(metadata_json?).ok()?;
    serde_json::from_value(metadata.get("trade")?.clone()).ok()
}

/// Stage one statement and its lines.
///
/// Rules that make re-runs safe:
/// - The same `source_key` and `source_hash` is a no-op, as long as the
///   statement still holds an entry the user can act on (`pending`) or has
///   acted on (`imported`, `skipped`). One whose entries are all derived has
///   nothing to act on, and its verdicts may be stale -- another statement can
///   have been discarded since, which releases the claim its duplicates rest
///   on -- so it is read again.
/// - The same `source_key` with different bytes (a feed re-sync) updates the
///   header and replaces every derived line (`pending`, `informational`,
///   `duplicate`, `error`); imported and skipped lines survive, because those
///   are decisions the user already made.
/// - A line whose `dedupe_key` already exists in another **live** statement is
///   stored as `duplicate`, visible but not importable. A discarded
///   (`deleted_at`) or ignored statement claims nothing, so its lines stage as
///   `pending` and stay importable.
/// How [`save_statement_as`] treats bytes it has staged before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Staging {
    /// The rules above: the same bytes are a no-op.
    Normal,
    /// Read them again whatever they are: the reading they are staged from
    /// changed (a statement PDF whose reading the user chose).
    ReadAgain,
}

pub fn save_statement(tx: &Transaction<'_>, draft: StatementDraft) -> anyhow::Result<SaveOutcome> {
    save_statement_as(tx, draft, Staging::Normal)
}

pub fn save_statement_as(
    tx: &Transaction<'_>,
    draft: StatementDraft,
    staging: Staging,
) -> anyhow::Result<SaveOutcome> {
    let now = db::server_time_ms();
    let parsed_json = serde_json::to_string(&draft.parsed).unwrap_or_else(|_| "null".into());
    let warnings_json = serde_json::to_string(&draft.warnings).unwrap_or_else(|_| "[]".into());

    let existing: Option<(String, String, bool)> = tx
        .query_row(
            "SELECT id, source_hash, deleted_at IS NOT NULL
             FROM bank_statements WHERE source=?1 AND source_key=?2",
            params![draft.source.as_str(), draft.source_key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;

    // Whether the same bytes again changes nothing. It does not, as long as
    // the statement still holds an entry the user can act on or has acted on
    // -- and was read by a parser that kept what it holds. A trade staged
    // before trades kept their details cannot be booked, and the bytes are
    // all there is to recover them from, so a statement holding one is read
    // again. The file sources put the bytes in the `source_key`, so this is
    // the only way a live statement is ever read again -- and it has to be,
    // because a duplicate verdict rests on another statement still being
    // alive.
    let already_ingested = match &existing {
        Some((id, hash, false)) if hash == &draft.source_hash && staging == Staging::Normal => {
            has_user_entry(tx, id)? && !has_trade_without_details(tx, id)?
        }
        _ => false,
    };

    let (statement_id, skipped_reason) = match existing {
        // The same bytes for a statement the user still has something to do
        // with: leave it alone.
        Some((id, _, _)) if already_ingested => {
            let counts = counts(tx, &id)?;
            return Ok(SaveOutcome {
                statement_id: id,
                source: draft.source.as_str().to_string(),
                account_name: draft.account_name,
                account_number: draft.account_number,
                inserted_lines: 0,
                duplicate_lines: 0,
                pending_lines: counts.pending,
                informational_lines: counts.informational,
                warnings: draft.warnings,
                skipped_reason: Some("already ingested".to_string()),
            });
        }
        // The same bytes but nothing left to act on, different bytes, or a
        // statement that was discarded: read it again.
        Some((id, _, _)) => {
            // A deleted statement is not a no-op: dropping the file again is
            // how a user recovers one they dismissed by mistake. The row is
            // revived here rather than re-inserted, because
            // `(source, source_key)` is unique and the feed buckets must keep
            // one row per month.
            tx.execute(
                "UPDATE bank_statements SET
                    institution=?1, account_name=?2, account_number=?3,
                    currency_code=?4, period_start=?5, period_end=?6,
                    opening_balance=?7, closing_balance=?8, source_path=?9,
                    stored_path=?10, source_hash=?11, status='staged',
                    parsed_json=?12, parse_error=NULL, warnings=?13, updated_at=?14,
                    deleted_at=NULL
                 WHERE id=?15",
                params![
                    draft.institution,
                    draft.account_name,
                    draft.account_number,
                    draft.currency_code,
                    draft.period_start,
                    draft.period_end,
                    draft.opening_balance,
                    draft.closing_balance,
                    draft.source_path,
                    draft.stored_path,
                    draft.source_hash,
                    parsed_json,
                    warnings_json,
                    now,
                    id,
                ],
            )?;
            // Imported and skipped lines are decisions the user already made,
            // so they survive a re-read. Everything else — pending,
            // informational, duplicate and error — is derived from the file's
            // bytes and is recomputed on every re-read, so a stale derived line
            // must go before the fresh ones are inserted. Leaving it would
            // make the re-insert a no-op (the `(statement_id, fingerprint)`
            // uniqueness) and keep the old verdict forever.
            tx.execute(
                "DELETE FROM bank_statement_lines
                 WHERE statement_id=?1 AND status IN ('pending','informational','duplicate','error')",
                params![id],
            )?;
            (id, None)
        }
        None => {
            let id = stable_uuid(
                STATEMENT_NS,
                &format!("statement:{}:{}", draft.source.as_str(), draft.source_key),
            );
            tx.execute(
                "INSERT INTO bank_statements
                    (id, source, institution, account_name, account_number, account_id,
                     currency_code, period_start, period_end, opening_balance,
                     closing_balance, source_path, stored_path, source_hash, source_key,
                     status, parsed_json, parse_error, warnings, created_at, updated_at)
                 VALUES (?1,?2,?3,?4,?5,NULL,?6,?7,?8,?9,?10,?11,?12,?13,?14,
                         'staged',?15,NULL,?16,?17,?17)",
                params![
                    id,
                    draft.source.as_str(),
                    draft.institution,
                    draft.account_name,
                    draft.account_number,
                    draft.currency_code,
                    draft.period_start,
                    draft.period_end,
                    draft.opening_balance,
                    draft.closing_balance,
                    draft.source_path,
                    draft.stored_path,
                    draft.source_hash,
                    draft.source_key,
                    parsed_json,
                    warnings_json,
                    now,
                ],
            )?;
            (id, None)
        }
    };

    let mut inserted = 0usize;
    let mut duplicate_lines = 0usize;
    for line in &draft.lines {
        let duplicate_of: Option<String> = tx
            .query_row(
                // Only a live statement claims content. A discarded
                // (`deleted_at`) or ignored statement is not something the user
                // still holds, so its lines must not turn a fresh entry into a
                // duplicate — otherwise re-dropping a discarded file stages
                // every entry as `duplicate` and there is nothing to import.
                "SELECT l.id FROM bank_statement_lines l
                 JOIN bank_statements s ON s.id = l.statement_id
                 WHERE l.dedupe_key=?1 AND l.statement_id<>?2 AND l.status<>'duplicate'
                   AND s.deleted_at IS NULL AND s.status <> 'ignored'
                 ORDER BY l.created_at LIMIT 1",
                params![line.dedupe_key, statement_id],
                |r| r.get(0),
            )
            .optional()?;

        let status = if line.is_informational() {
            "informational"
        } else if duplicate_of.is_some() {
            "duplicate"
        } else {
            "pending"
        };
        let id = stable_uuid(
            LINE_NS,
            &format!("line:{}:{}", statement_id, line.fingerprint),
        );
        let metadata =
            serde_json::to_string(&line_metadata(line)).unwrap_or_else(|_| "null".into());

        let changed = tx.execute(
            "INSERT OR IGNORE INTO bank_statement_lines
                (id, statement_id, source_ref, posted_at, description, amount,
                 currency_code, balance_after, category_hint, line_kind,
                 suggested_type, suggested_category, metadata_json, fingerprint,
                 dedupe_key, duplicate_of, status, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?18)",
            params![
                id,
                statement_id,
                line.source_ref,
                line.posted_at,
                line.description,
                line.amount,
                line.currency_code,
                line.balance_after,
                line.category_hint,
                line.line_kind.as_str(),
                line.suggested_type.map(|t| t.as_str()),
                line.suggested_category,
                metadata,
                line.fingerprint,
                line.dedupe_key,
                duplicate_of,
                status,
                now,
            ],
        )?;
        if changed == 0 {
            // Same fingerprint already present, normally an imported line from a
            // previous partial import. The decision wins over the re-parse.
            continue;
        }
        match status {
            "pending" => inserted += 1,
            "duplicate" => duplicate_lines += 1,
            _ => {}
        }
    }

    // Resolve the provider account if the user already mapped it. If not, the
    // review screen shows "new account" and import creates it.
    if let Some(external_id) = draft.account_number.as_deref() {
        let account_id: Option<String> = tx
            .query_row(
                "SELECT id FROM accounts WHERE source=?1 AND external_id=?2",
                params![draft.source.as_str(), external_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(account_id) = account_id {
            tx.execute(
                "UPDATE bank_statements SET account_id=?1 WHERE id=?2",
                params![account_id, statement_id],
            )?;
        }
    }

    resolve_holdings(
        tx,
        draft.source.as_str(),
        &draft.parsed,
        &draft.currency_code,
        now,
    )?;

    refresh_statement_status(tx, &statement_id, now)?;
    let counts = counts(tx, &statement_id)?;
    Ok(SaveOutcome {
        statement_id,
        source: draft.source.as_str().to_string(),
        account_name: draft.account_name,
        account_number: draft.account_number,
        inserted_lines: inserted,
        duplicate_lines,
        pending_lines: counts.pending,
        informational_lines: counts.informational,
        warnings: draft.warnings,
        skipped_reason,
    })
}

/// The securities a statement says were held (`parsed.holdings`, from a
/// Firstrade PDF) name their instruments: a ticker learns its CUSIP and
/// name, so a later row printing only the CUSIP finds it.
fn resolve_holdings(
    tx: &Transaction<'_>,
    source: &str,
    parsed: &serde_json::Value,
    currency_code: &str,
    now: i64,
) -> anyhow::Result<()> {
    let Some(holdings) = parsed.get("holdings").and_then(serde_json::Value::as_array) else {
        return Ok(());
    };
    for holding in holdings {
        let text = |key: &str| {
            holding
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        let security = crate::instruments::SecurityRef {
            symbol: text("symbol"),
            isin: text("isin"),
            cusip: text("cusip"),
            name: text("name"),
            currency_code: crate::instruments::source_currency(source, currency_code)
                .map(str::to_owned),
        };
        crate::instruments::resolve(tx, source, &security, now)?;
    }
    Ok(())
}

/// Release the entries a dead statement was holding.
///
/// A `duplicate` means another statement holds the same content. The lookup
/// that marks one only honours a live statement — a discarded or ignored
/// statement claims nothing — but an entry marked that way keeps the verdict
/// it was given, so an entry whose claimer has since been discarded stays
/// unimportable for good. This releases those entries: they go back to
/// `pending`, with the claim cleared, and the statements that held them are
/// refreshed so one whose badge said "imported" stops saying it once it has
/// entries waiting.
pub fn release_stale_duplicates(conn: &Connection) -> anyhow::Result<()> {
    let now = db::server_time_ms();
    // Collected before the release: afterwards the released entries no longer
    // say who was holding them.
    let mut stmt = conn.prepare(
        "SELECT DISTINCT l.statement_id FROM bank_statement_lines l
         WHERE l.status='duplicate' AND l.duplicate_of IN (
             SELECT c.id FROM bank_statement_lines c
             JOIN bank_statements s ON s.id = c.statement_id
             WHERE s.deleted_at IS NOT NULL OR s.status='ignored')",
    )?;
    let statements: Vec<String> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    conn.execute(
        "UPDATE bank_statement_lines
         SET status='pending', duplicate_of=NULL, updated_at=?1
         WHERE status='duplicate' AND duplicate_of IN (
             SELECT c.id FROM bank_statement_lines c
             JOIN bank_statements s ON s.id = c.statement_id
             WHERE s.deleted_at IS NOT NULL OR s.status='ignored')",
        params![now],
    )?;

    for id in &statements {
        refresh_statement_status(conn, id, now)?;
    }
    Ok(())
}

/// Whether the statement still holds an entry the user can act on or has
/// acted on.
///
/// `imported` and `skipped` are the user's own decisions and `pending` is work
/// they have not done yet. A statement with none of them holds only derived
/// entries, and those can be stale without the file changing: a `duplicate`
/// rests on another statement still being alive, and that statement can have
/// been discarded since.
fn has_user_entry(conn: &Connection, statement_id: &str) -> anyhow::Result<bool> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM bank_statement_lines
         WHERE statement_id=?1 AND status IN ('pending','imported','skipped')",
        params![statement_id],
        |r| r.get(0),
    )?;
    Ok(count > 0)
}

/// Whether the statement holds a trade staged before trades kept their
/// details: informational for want of them, though the file has them.
fn has_trade_without_details(conn: &Connection, statement_id: &str) -> anyhow::Result<bool> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM bank_statement_lines
         WHERE statement_id=?1 AND line_kind='trade' AND status='informational'
           AND json_extract(metadata_json, '$.trade') IS NULL",
        params![statement_id],
        |r| r.get(0),
    )?;
    Ok(count > 0)
}

fn counts(conn: &Connection, statement_id: &str) -> anyhow::Result<Counts> {
    let mut counts = Counts::default();
    let mut stmt = conn.prepare(
        "SELECT status, COUNT(*) FROM bank_statement_lines
         WHERE statement_id=?1 GROUP BY status",
    )?;
    let mut rows = stmt.query(params![statement_id])?;
    while let Some(row) = rows.next()? {
        let status: String = row.get(0)?;
        let count: i64 = row.get(1)?;
        let count = count.max(0) as usize;
        counts.total += count;
        match status.as_str() {
            "pending" => counts.pending += count,
            "imported" => counts.imported += count,
            "skipped" => counts.skipped += count,
            "informational" => counts.informational += count,
            "duplicate" => counts.duplicate += count,
            "error" => counts.error += count,
            _ => {}
        }
    }
    Ok(counts)
}

fn refresh_statement_status(conn: &Connection, statement_id: &str, now: i64) -> anyhow::Result<()> {
    let counts = counts(conn, statement_id)?;
    let status = if counts.pending > 0 {
        if counts.imported > 0 || counts.skipped > 0 {
            "partial"
        } else {
            "staged"
        }
    } else if counts.imported > 0 || counts.skipped > 0 {
        "imported"
    } else {
        "staged"
    };
    conn.execute(
        "UPDATE bank_statements SET status=?1, updated_at=?2 WHERE id=?3",
        params![status, now, statement_id],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Transfer matching
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct PendingLine {
    id: String,
    posted_at: i64,
    amount: f64,
    currency_code: String,
    description: String,
    metadata: serde_json::Value,
    source: String,
    account_number: Option<String>,
    account_id: Option<String>,
}

/// Find internal and cross-source transfer pairs among `pending` lines.
///
/// Greedy by confidence: each line participates in at most one match, so a
/// repeated amount cannot auto-link one debit to two credits. Existing matches
/// (including dismissed ones) are left alone. A trade never matches: its other
/// side is the broker's own securities account, not a line of any statement,
/// and a buy must not pair with a deposit that happens to share its amount.
pub fn match_pending(tx: &Transaction<'_>) -> anyhow::Result<()> {
    let mut stmt = tx.prepare(
        "SELECT l.id, l.posted_at, l.amount, l.currency_code, l.description,
                l.metadata_json, s.source, s.account_number, s.account_id
         FROM bank_statement_lines l
         JOIN bank_statements s ON s.id = l.statement_id
         WHERE l.status='pending' AND s.deleted_at IS NULL AND l.line_kind <> 'trade'
           AND NOT EXISTS (
             SELECT 1 FROM transfer_matches m
             WHERE (m.debit_line_id=l.id OR m.credit_line_id=l.id)
               AND m.status IN ('auto','suggested','linked')
           )
         ORDER BY l.posted_at",
    )?;
    let lines = stmt
        .query_map([], |row| {
            let metadata: Option<String> = row.get(5)?;
            Ok(PendingLine {
                id: row.get(0)?,
                posted_at: row.get(1)?,
                amount: row.get(2)?,
                currency_code: row.get(3)?,
                description: row.get(4)?,
                metadata: metadata
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or(serde_json::Value::Null),
                source: row.get(6)?,
                account_number: row.get(7)?,
                account_id: row.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut candidates: Vec<(usize, usize, f64, String)> = Vec::new();
    for i in 0..lines.len() {
        for j in (i + 1)..lines.len() {
            let a = &lines[i];
            let b = &lines[j];
            if a.amount == 0.0 || b.amount == 0.0 {
                continue;
            }
            if a.amount.signum() == b.amount.signum() {
                continue;
            }
            if !a.currency_code.eq_ignore_ascii_case(&b.currency_code) {
                continue;
            }
            if (a.amount.abs() - b.amount.abs()).abs() > 0.01 {
                continue;
            }
            if (a.posted_at - b.posted_at).abs() > 3 * 86_400_000 {
                continue;
            }
            if same_account(a, b) {
                continue;
            }
            if let Some((score, reason)) = score_pair(a, b) {
                candidates.push((i, j, score, reason));
            }
        }
    }
    // Highest confidence first; ties keep the earlier line pair.
    candidates.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));

    let mut used: HashSet<usize> = HashSet::new();
    let now = db::server_time_ms();
    for (i, j, score, reason) in candidates {
        if used.contains(&i) || used.contains(&j) {
            continue;
        }
        used.insert(i);
        used.insert(j);
        let (debit, credit) = if lines[i].amount < 0.0 {
            (&lines[i], &lines[j])
        } else {
            (&lines[j], &lines[i])
        };
        let status = if score >= 0.95 { "auto" } else { "suggested" };
        let id = stable_uuid(TRANSFER_NS, &format!("match:{}:{}", debit.id, credit.id));
        tx.execute(
            "INSERT INTO transfer_matches
                (id, debit_line_id, credit_line_id, transaction_id, confidence,
                 reason, status, created_at, updated_at)
             VALUES (?1,?2,?3,NULL,?4,?5,?6,?7,?7)
             ON CONFLICT(debit_line_id, credit_line_id) DO NOTHING",
            params![id, debit.id, credit.id, score, reason, status, now],
        )?;
    }
    Ok(())
}

fn same_account(a: &PendingLine, b: &PendingLine) -> bool {
    match (&a.account_id, &b.account_id) {
        (Some(a), Some(b)) => a == b,
        _ => match (&a.account_number, &b.account_number) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        },
    }
}

fn score_pair(a: &PendingLine, b: &PendingLine) -> Option<(f64, String)> {
    let mut score: f64 = 0.55;
    let mut reasons = vec!["same amount and opposite signs".to_string()];

    if is_transfer_text(&a.description) && is_transfer_text(&b.description) {
        score += 0.20;
        reasons.push("both look like transfers".to_string());
    }
    if a.source == b.source && a.account_number != b.account_number {
        score += 0.15;
        reasons.push("same institution, different account".to_string());
    }
    if same_day(a.posted_at, b.posted_at) {
        score += 0.10;
        reasons.push("same day".to_string());
    }
    if let Some(reference) = metadata_reference(&b.metadata) {
        if a.description.contains(&reference) {
            score += 0.30;
            reasons.push(format!("reference {reference}"));
        }
    }
    if let Some(reference) = metadata_reference(&a.metadata) {
        if b.description.contains(&reference) {
            score += 0.30;
            reasons.push(format!("reference {reference}"));
        }
    }

    let score = score.min(0.99);
    (score >= 0.70).then(|| (score, reasons.join(", ")))
}

fn is_transfer_text(description: &str) -> bool {
    let lower = description.to_lowercase();
    // "Retrait" is an ATM withdrawal, not a transfer; including it would boost
    // unrelated same-amount pairs.
    ["virement", "transfer", "versement", "sepa"]
        .iter()
        .any(|needle| lower.contains(needle))
}

fn metadata_reference(metadata: &serde_json::Value) -> Option<String> {
    metadata
        .get("reference")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

fn same_day(a: i64, b: i64) -> bool {
    date_string(a) == date_string(b)
}

fn date_string(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "0000-00-00".to_string())
}

// ---------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct ImportRequest {
    /// Per-line decisions. Empty means "import every pending line with its
    /// suggestions".
    #[serde(default)]
    pub lines: Vec<ImportLine>,
    /// The institution the statement's entries go under. The user picks the
    /// institution, never the account: the server decides which of its
    /// accounts each entry lands in. `None` means the institution of the
    /// statement's own source, created on first import.
    #[serde(rename = "rootId", default)]
    pub root_id: Option<String>,
    #[serde(rename = "counterpartAccountId", default)]
    pub counterpart_account_id: Option<String>,
    /// High-confidence pairs are expanded and imported together by default.
    #[serde(rename = "autoLink", default)]
    pub auto_link: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct ImportLine {
    pub id: String,
    #[serde(default)]
    pub action: ImportAction,
    #[serde(rename = "type", default)]
    pub type_: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(rename = "counterpartAccountId", default)]
    pub counterpart_account_id: Option<String>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportAction {
    #[default]
    Import,
    Skip,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    pub statement_id: String,
    pub created: usize,
    pub skipped: usize,
    pub errors: usize,
    pub lines: Vec<ImportLineOutcome>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportLineOutcome {
    pub line_id: String,
    pub status: String,
    pub transaction_id: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
struct LineRow {
    id: String,
    statement_id: String,
    posted_at: i64,
    description: String,
    amount: f64,
    currency_code: String,
    suggested_type: Option<SuggestedType>,
    suggested_category: Option<String>,
    status: String,
    dedupe_key: String,
    is_trade: bool,
    line_kind: LineKind,
    /// What the line bought or sold, when it is a trade that can be booked.
    trade: Option<TradeDetails>,
    /// The source's metadata, where the security a line names is read from.
    metadata: serde_json::Value,
}

#[derive(Debug, Clone)]
struct StatementRow {
    id: String,
    source: String,
    account_name: String,
    account_number: Option<String>,
    account_id: Option<String>,
}

const LINE_COLUMNS: &str = "l.id, l.statement_id, l.posted_at, l.description, l.amount,
            l.currency_code, l.suggested_type, l.suggested_category,
            l.status, l.dedupe_key, l.line_kind, l.metadata_json";

fn line_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<LineRow> {
    let suggested_type: Option<String> = r.get(6)?;
    let line_kind: String = r.get(10)?;
    let metadata_json: Option<String> = r.get(11)?;
    Ok(LineRow {
        id: r.get(0)?,
        statement_id: r.get(1)?,
        posted_at: r.get(2)?,
        description: r.get(3)?,
        amount: r.get(4)?,
        currency_code: r.get(5)?,
        suggested_type: suggested_type.as_deref().and_then(SuggestedType::parse),
        suggested_category: r.get(7)?,
        status: r.get(8)?,
        dedupe_key: r.get(9)?,
        is_trade: line_kind == "trade",
        line_kind: LineKind::parse(&line_kind),
        trade: if line_kind == "trade" {
            stored_trade(metadata_json.as_deref())
        } else {
            None
        },
        metadata: metadata_json
            .as_deref()
            .and_then(|m| serde_json::from_str(m).ok())
            .unwrap_or(serde_json::Value::Null),
    })
}

fn load_statement(tx: &Transaction<'_>, id: &str) -> anyhow::Result<StatementRow> {
    tx.query_row(
        "SELECT id, source, account_name, account_number, account_id
         FROM bank_statements WHERE id=?1 AND deleted_at IS NULL",
        params![id],
        |r| {
            Ok(StatementRow {
                id: r.get(0)?,
                source: r.get(1)?,
                account_name: r.get(2)?,
                account_number: r.get(3)?,
                account_id: r.get(4)?,
            })
        },
    )
    .optional()?
    .with_context(|| format!("statement {id} not found"))
}

fn load_line(tx: &Transaction<'_>, id: &str) -> anyhow::Result<LineRow> {
    tx.query_row(
        &format!(
            "SELECT {LINE_COLUMNS}
             FROM bank_statement_lines l
             WHERE l.id=?1"
        ),
        params![id],
        line_from_row,
    )
    .optional()?
    .with_context(|| format!("statement line {id} not found"))
}

/// Import selected lines into final transactions.
///
/// Idempotent by construction: every transaction id is a UUID v5 over the
/// line/pair identity, inserts use `ON CONFLICT DO NOTHING`, and a tombstoned
/// transaction is never resurrected.
pub fn import_statement(
    tx: &Transaction<'_>,
    statement_id: &str,
    request: ImportRequest,
    base_currency: &str,
) -> anyhow::Result<ImportOutcome> {
    let roots = root_choices([(statement_id, &request)]);
    import_statement_with(tx, statement_id, request, &roots, base_currency)
}

/// The institution chosen for each statement of a batch, by statement id.
///
/// A transfer pair can span two statements, and each side goes under its own
/// statement's institution, so the import of one statement has to know what
/// was chosen for the others in the same batch.
pub fn root_choices<'a>(
    requests: impl IntoIterator<Item = (&'a str, &'a ImportRequest)>,
) -> HashMap<String, String> {
    requests
        .into_iter()
        .filter_map(|(id, request)| {
            let root = request.root_id.as_deref()?.trim();
            (!root.is_empty()).then(|| (id.to_string(), root.to_string()))
        })
        .collect()
}

/// [`import_statement`], with the institutions chosen for every statement of
/// the batch it belongs to.
pub fn import_statement_with(
    tx: &Transaction<'_>,
    statement_id: &str,
    request: ImportRequest,
    roots: &HashMap<String, String>,
    base_currency: &str,
) -> anyhow::Result<ImportOutcome> {
    let statement = load_statement(tx, statement_id)?;
    let now = db::server_time_ms();

    // Load every line once so auto-pair expansion can reach counterparts.
    let mut stmt = tx.prepare(&format!(
        "SELECT {LINE_COLUMNS}
         FROM bank_statement_lines l
         WHERE l.statement_id=?1"
    ))?;
    let mut all_lines: HashMap<String, LineRow> = HashMap::new();
    let mut rows = stmt.query(params![statement_id])?;
    while let Some(r) = rows.next()? {
        let row = line_from_row(r)?;
        all_lines.insert(row.id.clone(), row);
    }

    // Resolve the requested set. An empty request means every pending line.
    let mut requested: Vec<ImportLine> = if request.lines.is_empty() {
        all_lines
            .values()
            .filter(|line| line.status == "pending")
            .map(|line| ImportLine {
                id: line.id.clone(),
                action: ImportAction::Import,
                type_: None,
                category: None,
                counterpart_account_id: None,
            })
            .collect()
    } else {
        request.lines
    };
    requested.sort_by_key(|line| line.id.clone());

    let by_id: HashMap<String, &ImportLine> = requested
        .iter()
        .map(|line| (line.id.clone(), line))
        .collect();

    // Expand high-confidence pairs: if one side is selected, the counterpart is
    // part of the same transfer. Explicit skips opt out.
    let auto_link = request.auto_link.unwrap_or(true);
    if auto_link {
        let mut additions = Vec::new();
        for line in &requested {
            if line.action == ImportAction::Skip {
                continue;
            }
            if let Some((match_id, counterpart_id)) = auto_match(tx, &line.id)? {
                let counterpart_skipped = by_id
                    .get(&counterpart_id)
                    .map(|entry| entry.action == ImportAction::Skip)
                    .unwrap_or(false);
                if counterpart_skipped {
                    tx.execute(
                        "UPDATE transfer_matches SET status='dismissed', updated_at=?1 WHERE id=?2",
                        params![now, match_id],
                    )?;
                    continue;
                }
                if !all_lines.contains_key(&counterpart_id) {
                    all_lines.insert(counterpart_id.clone(), load_line(tx, &counterpart_id)?);
                }
                // A counterpart can be imported with this line while it has
                // not been booked yet: `pending` is work not done, `error` is
                // work that failed and can be retried. A counterpart that was
                // already imported on its own (an earlier import with
                // auto-linking off) must not be paired -- that would create a
                // second transaction for money that is already booked and
                // repoint the old line at it. Dismiss the match instead: the
                // transfer did happen, but this import cannot represent it as
                // one row without duplicating a transaction.
                if all_lines
                    .get(&counterpart_id)
                    .is_none_or(|counterpart| !is_pairable(&counterpart.status))
                {
                    tx.execute(
                        "UPDATE transfer_matches SET status='dismissed', updated_at=?1 WHERE id=?2",
                        params![now, match_id],
                    )?;
                    continue;
                }
                if !by_id.contains_key(&counterpart_id) {
                    additions.push(ImportLine {
                        id: counterpart_id,
                        action: ImportAction::Import,
                        type_: None,
                        category: None,
                        counterpart_account_id: None,
                    });
                }
            }
        }
        for addition in additions {
            requested.push(addition);
        }
    }

    let mut outcome = ImportOutcome {
        statement_id: statement_id.to_string(),
        created: 0,
        skipped: 0,
        errors: 0,
        lines: Vec::new(),
    };
    let mut handled: HashSet<String> = HashSet::new();

    for request_line in &requested {
        if handled.contains(&request_line.id) {
            continue;
        }
        let Some(line) = all_lines.get(&request_line.id).cloned() else {
            outcome.errors += 1;
            outcome.lines.push(ImportLineOutcome {
                line_id: request_line.id.clone(),
                status: "error".to_string(),
                transaction_id: None,
                error: Some("line not found in statement".to_string()),
            });
            continue;
        };

        if request_line.action == ImportAction::Skip {
            handled.insert(line.id.clone());
            mark_skipped(tx, &line, now)?;
            dismiss_matches_for(tx, &line.id, now)?;
            outcome.skipped += 1;
            outcome.lines.push(ImportLineOutcome {
                line_id: line.id,
                status: "skipped".to_string(),
                transaction_id: None,
                error: None,
            });
            continue;
        }

        match line.status.as_str() {
            "imported" => {
                handled.insert(line.id.clone());
                outcome.skipped += 1;
                let transaction_id = transaction_for_line(tx, &line.id)?;
                outcome.lines.push(ImportLineOutcome {
                    line_id: line.id,
                    status: "imported".to_string(),
                    transaction_id,
                    error: None,
                });
                continue;
            }
            "informational" => {
                handled.insert(line.id.clone());
                outcome.skipped += 1;
                outcome.lines.push(ImportLineOutcome {
                    line_id: line.id,
                    status: "informational".to_string(),
                    transaction_id: None,
                    error: None,
                });
                continue;
            }
            "duplicate" => {
                handled.insert(line.id.clone());
                outcome.skipped += 1;
                outcome.lines.push(ImportLineOutcome {
                    line_id: line.id,
                    status: "duplicate".to_string(),
                    transaction_id: None,
                    error: None,
                });
                continue;
            }
            _ => {}
        }

        // A high-confidence pair is one transfer transaction, not two. With
        // auto-linking off the user asked for this line alone, so the pair is
        // left for a later import of the other side.
        if auto_link && !line.is_trade {
            if let Some((match_id, counterpart_id)) = auto_match(tx, &line.id)? {
                if !handled.contains(&counterpart_id) {
                    let counterpart = match all_lines.get(&counterpart_id).cloned() {
                        Some(counterpart) => counterpart,
                        None => load_line(tx, &counterpart_id)?,
                    };
                    // Same rule as the expansion above: never pair with a line
                    // that has already been booked, or an earlier single
                    // import would be duplicated by the transfer row. A line
                    // that failed keeps its place in the pair, so a retry
                    // books the transfer as one row again.
                    if !is_pairable(&counterpart.status) {
                        tx.execute(
                            "UPDATE transfer_matches SET status='dismissed', updated_at=?1 WHERE id=?2",
                            params![now, match_id],
                        )?;
                    } else {
                        handled.insert(counterpart.id.clone());
                        let result = import_pair(
                            tx,
                            &statement,
                            &line,
                            &counterpart,
                            &match_id,
                            roots,
                            base_currency,
                            now,
                        );
                        match result {
                            Ok(transaction_id) => {
                                outcome.created += 1;
                                outcome.lines.push(ImportLineOutcome {
                                    line_id: line.id.clone(),
                                    status: "imported".to_string(),
                                    transaction_id: Some(transaction_id.clone()),
                                    error: None,
                                });
                                outcome.lines.push(ImportLineOutcome {
                                    line_id: counterpart.id,
                                    status: "imported".to_string(),
                                    transaction_id: Some(transaction_id),
                                    error: None,
                                });
                            }
                            Err(error) => {
                                outcome.errors += 1;
                                mark_error(tx, &line.id, &error, now)?;
                                mark_error(tx, &counterpart.id, &error, now)?;
                                outcome.lines.push(ImportLineOutcome {
                                    line_id: line.id.clone(),
                                    status: "error".to_string(),
                                    transaction_id: None,
                                    error: Some(error.to_string()),
                                });
                            }
                        }
                        continue;
                    }
                }
            }
        }

        handled.insert(line.id.clone());
        let root_choice = roots.get(&statement.id).map(String::as_str);
        // A trade is booked between the broker's own two accounts, and its
        // type is not the user's to choose: whatever the request says, it is
        // a trade. One staged without its details is refused rather than
        // booked as an expense or an income -- the money did not leave.
        let result = if line.is_trade {
            match &line.trade {
                Some(trade) => import_trade(
                    tx,
                    &statement,
                    &line,
                    trade,
                    root_choice,
                    base_currency,
                    now,
                ),
                None => Err(anyhow::anyhow!(
                    "this trade was read without its details; drop the file again to read it again"
                )),
            }
        } else {
            import_single(
                tx,
                &statement,
                &line,
                request_line,
                root_choice,
                request.counterpart_account_id.as_deref(),
                base_currency,
                now,
            )
            .and_then(|transaction_id| {
                tie_income(tx, &statement, &line, &transaction_id, now)?;
                Ok(transaction_id)
            })
        };
        match result {
            Ok(transaction_id) => {
                outcome.created += 1;
                outcome.lines.push(ImportLineOutcome {
                    line_id: line.id,
                    status: "imported".to_string(),
                    transaction_id: Some(transaction_id),
                    error: None,
                });
            }
            Err(error) => {
                outcome.errors += 1;
                mark_error(tx, &line.id, &error, now)?;
                outcome.lines.push(ImportLineOutcome {
                    line_id: line.id,
                    status: "error".to_string(),
                    transaction_id: None,
                    error: Some(error.to_string()),
                });
            }
        }
    }

    refresh_statement_status(tx, statement_id, now)?;
    if outcome.created > 0 {
        crate::events::publish(
            tx,
            &crate::events::Event::change(
                "statement.imported",
                "bank_statements",
                statement_id,
                crate::events::ActorKind::User,
            )
            .data(serde_json::json!({
                "created": outcome.created,
                "skipped": outcome.skipped,
                "errors": outcome.errors,
            })),
            now,
        )?;
    }
    Ok(outcome)
}

/// Whether a line can still be imported as part of a transfer pair.
///
/// `pending` is work the user has not done yet and `error` is work that
/// failed and can be retried, so both can still be booked. `imported` and
/// `skipped` cannot: the money is already booked, and pairing it again would
/// duplicate the transaction.
fn is_pairable(status: &str) -> bool {
    matches!(status, "pending" | "error")
}

fn auto_match(tx: &Transaction<'_>, line_id: &str) -> anyhow::Result<Option<(String, String)>> {
    tx.query_row(
        "SELECT id, debit_line_id, credit_line_id FROM transfer_matches
         WHERE status='auto' AND (debit_line_id=?1 OR credit_line_id=?1)
         LIMIT 1",
        params![line_id],
        |r| {
            let id: String = r.get(0)?;
            let debit: String = r.get(1)?;
            let credit: String = r.get(2)?;
            Ok((id, if debit == line_id { credit } else { debit }))
        },
    )
    .optional()
    .map_err(Into::into)
}

fn transaction_for_line(tx: &Transaction<'_>, line_id: &str) -> anyhow::Result<Option<String>> {
    tx.query_row(
        "SELECT transaction_id FROM bank_statement_lines WHERE id=?1",
        params![line_id],
        |r| r.get(0),
    )
    .optional()
    .map(|v| v.flatten())
    .map_err(Into::into)
}

fn mark_skipped(tx: &Transaction<'_>, line: &LineRow, now: i64) -> anyhow::Result<()> {
    tx.execute(
        "UPDATE bank_statement_lines
         SET status='skipped', import_error=NULL, updated_at=?1 WHERE id=?2",
        params![now, line.id],
    )?;
    Ok(())
}

fn mark_error(
    tx: &Transaction<'_>,
    line_id: &str,
    error: &anyhow::Error,
    now: i64,
) -> anyhow::Result<()> {
    tx.execute(
        "UPDATE bank_statement_lines
         SET status='error', import_error=?1, updated_at=?2 WHERE id=?3",
        params![error.to_string(), now, line_id],
    )?;
    Ok(())
}

fn dismiss_matches_for(tx: &Transaction<'_>, line_id: &str, now: i64) -> anyhow::Result<()> {
    tx.execute(
        "UPDATE transfer_matches SET status='dismissed', updated_at=?1
         WHERE (debit_line_id=?2 OR credit_line_id=?2) AND status IN ('auto','suggested')",
        params![now, line_id],
    )?;
    Ok(())
}

fn import_single(
    tx: &Transaction<'_>,
    statement: &StatementRow,
    line: &LineRow,
    request: &ImportLine,
    root_choice: Option<&str>,
    statement_counterpart_override: Option<&str>,
    base_currency: &str,
    now: i64,
) -> anyhow::Result<String> {
    let account_id = resolve_account(tx, statement, root_choice, now)?
        .with_context(|| format!("no account for {}", statement.account_name))?;

    let type_ = request
        .type_
        .as_deref()
        .and_then(SuggestedType::parse)
        .or(line.suggested_type)
        .unwrap_or_else(|| {
            if line.amount < 0.0 {
                SuggestedType::Expense
            } else {
                SuggestedType::Income
            }
        });

    let category = request
        .category
        .clone()
        .or_else(|| line.suggested_category.clone());

    if type_ == SuggestedType::Transfer {
        let counterpart_override = request
            .counterpart_account_id
            .as_deref()
            .or(statement_counterpart_override);
        let counterpart_id = resolve_counterpart_account(tx, &account_id, counterpart_override)?;
        let Some(counterpart_id) = counterpart_id else {
            // No counterpart the user ever mapped: money moving with the
            // outside world, not between own accounts. Book it as a plain
            // expense (money leaving the account) or income (arriving from
            // outside) instead of a transfer to an invented account.
            let fallback = if line.amount < 0.0 {
                SuggestedType::Expense
            } else {
                SuggestedType::Income
            };
            let id = stable_uuid(TRANSACTION_NS, &format!("line:{}", line.dedupe_key));
            let rate = rate_for(tx, &line.currency_code, base_currency, line.posted_at)?;
            create_transaction(
                tx,
                &id,
                fallback.as_str(),
                line.amount.abs(),
                &line.currency_code,
                rate,
                &account_id,
                None,
                category.as_deref(),
                line.posted_at,
                &line.description,
                now,
            )?;
            mark_imported(tx, &line.id, &id, now)?;
            return Ok(id);
        };
        let id = stable_uuid(TRANSACTION_NS, &format!("line:{}", line.dedupe_key));
        let rate = rate_for(tx, &line.currency_code, base_currency, line.posted_at)?;
        create_transaction(
            tx,
            &id,
            "transfer",
            line.amount.abs(),
            &line.currency_code,
            rate,
            &account_id,
            Some(&counterpart_id),
            category.as_deref(),
            line.posted_at,
            &line.description,
            now,
        )?;
        mark_imported(tx, &line.id, &id, now)?;
        return Ok(id);
    }

    let id = stable_uuid(TRANSACTION_NS, &format!("line:{}", line.dedupe_key));
    let rate = rate_for(tx, &line.currency_code, base_currency, line.posted_at)?;
    create_transaction(
        tx,
        &id,
        type_.as_str(),
        line.amount.abs(),
        &line.currency_code,
        rate,
        &account_id,
        None,
        category.as_deref(),
        line.posted_at,
        &line.description,
        now,
    )?;
    mark_imported(tx, &line.id, &id, now)?;
    Ok(id)
}

/// Book a trade: one transfer between the broker's cash account and its
/// securities account, at the cash the trade moved, with the trade's details
/// recorded beside it.
///
/// A buy moves cash into securities and a sale moves it back. The cash
/// account is the statement's own, found the way any import finds it; the
/// securities account is its sibling under the same institution, created on
/// the first trade. Nothing about the trade's gain is decided here: a sale is
/// a movement, never income, and the positions are derived from the trades.
fn import_trade(
    tx: &Transaction<'_>,
    statement: &StatementRow,
    line: &LineRow,
    trade: &TradeDetails,
    root_choice: Option<&str>,
    base_currency: &str,
    now: i64,
) -> anyhow::Result<String> {
    let cash_id = resolve_account(tx, statement, root_choice, now)?
        .with_context(|| format!("no account for {}", statement.account_name))?;
    let root_id: String = tx
        .query_row(
            "SELECT root_id FROM accounts WHERE id=?1",
            params![cash_id],
            |r| r.get::<_, Option<String>>(0),
        )?
        .with_context(|| {
            format!(
                "{} is not filed under an institution",
                statement.account_name
            )
        })?;
    let securities_id = resolve_securities_account(tx, &root_id, &statement.source, now)?;
    if securities_id == cash_id {
        bail!(
            "{} is the securities account itself; a trade needs a cash account to come from",
            statement.account_name
        );
    }
    let (from, to) = match trade.side {
        TradeSide::Buy => (&cash_id, &securities_id),
        TradeSide::Sell => (&securities_id, &cash_id),
    };

    let id = stable_uuid(TRANSACTION_NS, &format!("line:{}", line.dedupe_key));
    let rate = rate_for(tx, &line.currency_code, base_currency, line.posted_at)?;
    create_transaction(
        tx,
        &id,
        "transfer",
        line.amount.abs(),
        &line.currency_code,
        rate,
        from,
        Some(to),
        None,
        line.posted_at,
        &line.description,
        now,
    )?;
    let instrument = resolve_instrument(tx, statement, line, now)?;
    let mut trade = trade.clone();
    if trade.symbol.is_empty()
        && let Some(symbol) = instrument.as_ref().and_then(|i| i.symbol.clone())
    {
        trade.symbol = symbol;
    }
    crate::trades::record_trade(
        tx,
        &id,
        &trade,
        instrument.as_ref().map(|i| i.instrument_id.as_str()),
        now,
    )?;
    mark_imported(tx, &line.id, &id, now)?;
    Ok(id)
}

/// The instrument a line names, read from its metadata: found, filled in or
/// created (`crate::instruments::resolve`). `None` when it names no security.
fn resolve_instrument(
    tx: &Transaction<'_>,
    statement: &StatementRow,
    line: &LineRow,
    now: i64,
) -> anyhow::Result<Option<crate::instruments::Resolution>> {
    Ok(crate::instruments::resolve(
        tx,
        &statement.source,
        &line_security(&statement.source, line),
        now,
    )?)
}

/// What a stored line says about its security.
fn line_security(source: &str, line: &LineRow) -> crate::instruments::SecurityRef {
    crate::instruments::SecurityRef::from_metadata(
        &line.metadata,
        crate::instruments::source_currency(source, &line.currency_code),
    )
}

/// Ties a booked income line to the security it is about.
fn tie_income(
    tx: &Transaction<'_>,
    statement: &StatementRow,
    line: &LineRow,
    transaction_id: &str,
    now: i64,
) -> anyhow::Result<()> {
    let currency = crate::instruments::source_currency(&statement.source, &line.currency_code);
    let Some(security) =
        crate::instruments::income_security(line.line_kind.as_str(), &line.metadata, currency)
    else {
        return Ok(());
    };
    if let Some(found) = crate::instruments::resolve(tx, &statement.source, &security, now)? {
        crate::instruments::tie_transaction(tx, transaction_id, &found.instrument_id)?;
    }
    Ok(())
}

/// The securities account of an institution, created on its first trade.
///
/// It has no provider number -- the broker gives the cash account one, not
/// the holdings -- so it is found as "the securities leaf of this root". A
/// deleted one is an error, like any deleted account an import reaches: the
/// user removed it, and bringing it back is theirs to decide.
fn resolve_securities_account(
    tx: &Transaction<'_>,
    root_id: &str,
    source: &str,
    now: i64,
) -> anyhow::Result<String> {
    let existing: Option<String> = tx
        .query_row(
            "SELECT id FROM accounts WHERE root_id=?1 AND type='securities'
             ORDER BY deleted_at IS NOT NULL, created_at LIMIT 1",
            params![root_id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        ensure_account_live(tx, &id)?;
        return Ok(id);
    }
    let (root_name, root_source): (String, Option<String>) = tx.query_row(
        "SELECT name, source FROM account_roots WHERE id=?1",
        params![root_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let id = uuid::Uuid::now_v7().to_string();
    tx.execute(
        "INSERT INTO accounts
            (id, name, type, opening_balance, note, created_at, updated_at,
             deleted_at, source, external_id, root_id)
         VALUES (?1,?2,'securities',0.0,NULL,?3,?3,NULL,?4,NULL,?5)",
        params![
            id,
            format!("{root_name} Securities"),
            now,
            root_source.as_deref().unwrap_or(source),
            root_id,
        ],
    )?;
    Ok(id)
}

fn import_pair(
    tx: &Transaction<'_>,
    statement: &StatementRow,
    a: &LineRow,
    b: &LineRow,
    match_id: &str,
    roots: &HashMap<String, String>,
    base_currency: &str,
    now: i64,
) -> anyhow::Result<String> {
    let (debit, credit) = if a.amount < 0.0 { (a, b) } else { (b, a) };
    if !debit
        .currency_code
        .eq_ignore_ascii_case(&credit.currency_code)
    {
        bail!("cross-currency transfers must be imported one side at a time");
    }
    let debit_statement = if debit.statement_id == statement.id {
        statement.clone()
    } else {
        load_statement(tx, &debit.statement_id)?
    };
    let credit_statement = if credit.statement_id == statement.id {
        statement.clone()
    } else {
        load_statement(tx, &credit.statement_id)?
    };
    // Each side goes under the institution chosen for its own statement, so a
    // pair books onto the same accounts as the rest of its statements. It
    // used to resolve both sides with no choice at all, and a pair landed
    // somewhere other than the statement it came from.
    let debit_account = resolve_account(
        tx,
        &debit_statement,
        roots.get(&debit_statement.id).map(String::as_str),
        now,
    )?
    .with_context(|| format!("no account for {}", debit_statement.account_name))?;
    let credit_account = resolve_account(
        tx,
        &credit_statement,
        roots.get(&credit_statement.id).map(String::as_str),
        now,
    )?
    .with_context(|| format!("no account for {}", credit_statement.account_name))?;

    let (first, second) = if debit.dedupe_key <= credit.dedupe_key {
        (&debit.dedupe_key, &credit.dedupe_key)
    } else {
        (&credit.dedupe_key, &debit.dedupe_key)
    };
    let id = stable_uuid(TRANSACTION_NS, &format!("transfer:{first}:{second}"));
    let rate = rate_for(tx, &debit.currency_code, base_currency, debit.posted_at)?;
    let note = format!("{} / {}", debit.description, credit.description);
    create_transaction(
        tx,
        &id,
        "transfer",
        debit.amount.abs(),
        &debit.currency_code,
        rate,
        &debit_account,
        Some(&credit_account),
        None,
        debit.posted_at,
        &note,
        now,
    )?;
    mark_imported(tx, &debit.id, &id, now)?;
    mark_imported(tx, &credit.id, &id, now)?;
    tx.execute(
        "UPDATE transfer_matches SET status='linked', transaction_id=?1, updated_at=?2
         WHERE id=?3",
        params![id, now, match_id],
    )?;
    Ok(id)
}

fn mark_imported(
    tx: &Transaction<'_>,
    line_id: &str,
    transaction_id: &str,
    now: i64,
) -> anyhow::Result<()> {
    tx.execute(
        "UPDATE bank_statement_lines
         SET status='imported', transaction_id=?1, import_error=NULL, updated_at=?2
         WHERE id=?3",
        params![transaction_id, now, line_id],
    )?;
    Ok(())
}

/// Create a final transaction (the user already approved these lines in the
/// review screen, so they book immediately — no draft state to reconcile
/// later). `ON CONFLICT DO NOTHING` makes re-import a no-op; a tombstoned row
/// is reported rather than revived.
#[allow(clippy::too_many_arguments)]
fn create_transaction(
    tx: &Transaction<'_>,
    id: &str,
    type_: &str,
    amount: f64,
    currency_code: &str,
    rate: f64,
    account_id: &str,
    to_account_id: Option<&str>,
    category: Option<&str>,
    date: i64,
    note: &str,
    now: i64,
) -> anyhow::Result<()> {
    let amount_base = amount * rate;
    let inserted = tx.execute(
        "INSERT INTO transactions
            (id, type, amount, currency_code, amount_base, rate_used, account_id,
             to_account_id, category, date, note, receipt_id, is_draft,
             created_at, updated_at, deleted_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,NULL,0,?12,?12,NULL)
         ON CONFLICT(id) DO NOTHING",
        params![
            id,
            type_,
            amount,
            currency_code,
            amount_base,
            rate,
            account_id,
            to_account_id,
            category,
            date,
            note,
            now,
        ],
    )?;
    let deleted: Option<i64> = tx.query_row(
        "SELECT deleted_at FROM transactions WHERE id=?1",
        params![id],
        |r| r.get(0),
    )?;
    if deleted.is_some() {
        bail!("transaction {id} was deleted; not resurrecting it");
    }
    if inserted == 1 {
        crate::events::publish(
            tx,
            &crate::events::Event::change(
                "transaction.added",
                "transactions",
                id,
                crate::events::ActorKind::User,
            )
            .after(serde_json::json!({
                "type": type_,
                "amount": amount,
                "currencyCode": currency_code,
                "accountId": account_id,
                "toAccountId": to_account_id,
                "date": date,
            }))
            .data(serde_json::json!({ "from": "statement" })),
            now,
        )?;
    }
    Ok(())
}

fn rate_for(tx: &Transaction<'_>, code: &str, base: &str, date_ms: i64) -> anyhow::Result<f64> {
    if code.eq_ignore_ascii_case(base) {
        return Ok(1.0);
    }
    let date = date_string(date_ms);
    tx.query_row(
        "SELECT rate_to_base FROM fx_rates
         WHERE code=?1 AND base_code=?2 AND rate_date<=?3 AND deleted_at IS NULL
         ORDER BY rate_date DESC LIMIT 1",
        params![code, base, date],
        |r| r.get(0),
    )
    .optional()?
    .with_context(|| format!("no {code}/{base} FX rate on or before {date}"))
}

/// The root a statement's accounts belong under, created if it is not there.
///
/// The root is found by its source, so the one an earlier import created is
/// the one this import finds: there is one root per institution, and the
/// accounts are its leaves. A root's id is minted, never derived — it means
/// nothing, and the source is what identifies it.
///
/// A deleted root is revived rather than duplicated: `idx_account_roots_source`
/// keeps one row per source, deleted or not, so inserting a second one would
/// fail, and the deleted one is the institution the import is about anyway.
pub(crate) fn resolve_root(tx: &Transaction<'_>, source: &str, now: i64) -> anyhow::Result<String> {
    if let Some((id, deleted)) = lookup_root(tx, source)? {
        if deleted {
            tx.execute(
                "UPDATE account_roots SET deleted_at=NULL, updated_at=?1 WHERE id=?2",
                params![now, id],
            )?;
        }
        return Ok(id);
    }
    let (name, kind) = root_for_source(source);
    let id = uuid::Uuid::now_v7().to_string();
    tx.execute(
        "INSERT INTO account_roots (id, name, kind, source, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![id, name, kind, source, now],
    )?;
    Ok(id)
}

/// The root for a source, if there is one, and whether it is deleted.
pub(crate) fn lookup_root(
    tx: &Transaction<'_>,
    source: &str,
) -> anyhow::Result<Option<(String, bool)>> {
    tx.query_row(
        "SELECT id, deleted_at IS NOT NULL FROM account_roots WHERE source=?1",
        params![source],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(Into::into)
}

/// The root a statement's entries go under: the one the user chose, or the
/// one of the statement's own source.
///
/// The user chooses an institution, never an account. The chosen root must be
/// the statement's institution — its source's root — or a root the user made
/// by hand, with no source yet. Choosing a hand-made root adopts it: it becomes
/// the institution of this source, and the accounts the user filed under it
/// become that institution's too. A root of another institution is refused.
pub(crate) fn resolve_target_root(
    tx: &Transaction<'_>,
    source: &str,
    chosen: Option<&str>,
    now: i64,
) -> anyhow::Result<String> {
    let Some(chosen) = chosen else {
        return resolve_root(tx, source, now);
    };
    let (name, root_source): (String, Option<String>) = tx
        .query_row(
            "SELECT name, source FROM account_roots WHERE id=?1 AND deleted_at IS NULL",
            params![chosen],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .with_context(|| format!("institution {chosen} not found"))?;
    match root_source.as_deref() {
        Some(root_source) if root_source == source => Ok(chosen.to_string()),
        Some(root_source) => bail!("{name} is a {root_source} institution, not a {source} one"),
        None => {
            if let Some((holder, _)) = lookup_root(tx, source)? {
                let holder_name: String = tx.query_row(
                    "SELECT name FROM account_roots WHERE id=?1",
                    params![holder],
                    |r| r.get(0),
                )?;
                bail!("{source} is already the institution {holder_name}; import into it instead");
            }
            tx.execute(
                "UPDATE account_roots SET source=?1, updated_at=?2 WHERE id=?3",
                params![source, now, chosen],
            )?;
            // A leaf's source must equal its root's: the accounts the user
            // filed under the hand-made root are now this institution's.
            tx.execute(
                "UPDATE accounts SET source=?1, updated_at=?2
                 WHERE root_id=?3 AND source IS NULL",
                params![source, now, chosen],
            )?;
            Ok(chosen.to_string())
        }
    }
}

/// Files an account under a root when it has none, and refuses one that sits
/// under another.
///
/// An account the import reaches without a root — one the user made, or one
/// the phone made and the user then gave a number — belongs to the
/// statement's institution from now on, so the tree stays complete.
fn file_under_root(
    tx: &Transaction<'_>,
    account_id: &str,
    root_id: &str,
    source: &str,
    now: i64,
) -> anyhow::Result<()> {
    let (name, current): (String, Option<String>) = tx.query_row(
        "SELECT name, root_id FROM accounts WHERE id=?1",
        params![account_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    match current.as_deref() {
        Some(current) if current == root_id => Ok(()),
        Some(_) => bail!("{name} belongs to another institution"),
        None => {
            tx.execute(
                "UPDATE accounts SET root_id=?1, source=COALESCE(source, ?2), updated_at=?3
                 WHERE id=?4",
                params![root_id, source, now, account_id],
            )?;
            Ok(())
        }
    }
}

/// Resolve the budget account for a statement, creating it on first import.
///
/// The user picks the institution; this picks the account inside it. Fetch,
/// then create: the account the statement already points at, then the exact
/// `(source, external_id)` lookup, and only then a new leaf under the root —
/// so reusing an account the user already has is always the first answer.
/// Whichever account it lands on is filed under the root if it had none.
///
/// A created account is an *ordinary* account — its id is a fresh
/// `Uuid::now_v7()` and means nothing. It used to be
/// `stable_uuid(ACCOUNT_NS, "account:<source>:<external_id>")`, which welded
/// the row's identity to the provider's: correcting an account number silently
/// re-pointed the next import at a different id and stranded everything
/// already imported onto the old one. The idempotency that derived id was
/// providing now comes from the partial unique index `idx_accounts_external`,
/// which is stronger — enforced by the database rather than by two call sites
/// agreeing on a hash.
///
/// A tombstoned account is an error, not something to revive.
fn resolve_account(
    tx: &Transaction<'_>,
    statement: &StatementRow,
    root_choice: Option<&str>,
    now: i64,
) -> anyhow::Result<Option<String>> {
    let root_id = resolve_target_root(tx, &statement.source, root_choice, now)?;

    if let Some(id) = statement.account_id.as_deref() {
        if account_exists(tx, id)? {
            ensure_account_live(tx, id)?;
            file_under_root(tx, id, &root_id, &statement.source, now)?;
            return Ok(Some(id.to_string()));
        }
    }
    let Some(external_id) = statement.account_number.as_deref() else {
        return Ok(None);
    };
    if let Some(id) = lookup_external_account(tx, &statement.source, external_id)? {
        ensure_account_live(tx, &id)?;
        file_under_root(tx, &id, &root_id, &statement.source, now)?;
        return Ok(Some(id));
    }

    let type_ = default_account_type(&statement.source, &statement.account_name);
    tx.execute(
        "INSERT INTO accounts
            (id, name, type, opening_balance, note, created_at, updated_at,
             deleted_at, source, external_id, root_id)
         VALUES (?1,?2,?3,0.0,NULL,?4,?4,NULL,?5,?6,?7)
         ON CONFLICT(source, external_id)
            WHERE source IS NOT NULL AND external_id IS NOT NULL
            DO NOTHING",
        params![
            uuid::Uuid::now_v7().to_string(),
            statement.account_name,
            type_,
            now,
            statement.source,
            external_id,
            root_id,
        ],
    )?;
    // Read the id back rather than trusting the one just minted: on the
    // conflict path (the same identity resolved twice inside one transaction)
    // nothing was inserted, and the account's real id is the existing row's.
    let id = lookup_external_account(tx, &statement.source, external_id)?
        .with_context(|| format!("account for {} {external_id} not created", statement.source))?;
    ensure_account_live(tx, &id)?;
    tx.execute(
        "UPDATE bank_statements SET account_id=?1 WHERE id=?2",
        params![id, statement.id],
    )?;
    Ok(Some(id))
}

/// The counterpart of a transfer-imported line, when the user mapped one.
///
/// Without an explicit mapping there is no counterpart: the caller books the
/// line as a plain expense/income on the source account instead. An earlier
/// version invented an `<account name> (external)` placeholder here, which
/// multiplied real accounts by ones the user never created and turned
/// other-people payments into self-transfers.
fn resolve_counterpart_account(
    tx: &Transaction<'_>,
    source_account: &str,
    override_id: Option<&str>,
) -> anyhow::Result<Option<String>> {
    let Some(id) = override_id else {
        return Ok(None);
    };
    ensure_account_live(tx, id)?;
    if id == source_account {
        bail!("transfer source and destination are the same account");
    }
    Ok(Some(id.to_string()))
}

fn account_exists(tx: &Transaction<'_>, id: &str) -> anyhow::Result<bool> {
    let exists: Option<String> = tx
        .query_row("SELECT id FROM accounts WHERE id=?1", params![id], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(exists.is_some())
}

fn ensure_account_live(tx: &Transaction<'_>, id: &str) -> anyhow::Result<()> {
    let deleted: Option<i64> = tx
        .query_row(
            "SELECT deleted_at FROM accounts WHERE id=?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    if deleted.is_some() {
        bail!("account {id} was deleted; restore it or map the statement to another account");
    }
    Ok(())
}

pub(crate) fn lookup_external_account(
    tx: &Transaction<'_>,
    source: &str,
    external_id: &str,
) -> anyhow::Result<Option<String>> {
    tx.query_row(
        "SELECT id FROM accounts WHERE source=?1 AND external_id=?2",
        params![source, external_id],
        |r| r.get(0),
    )
    .optional()
    .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::statements::{
        DocumentKind, ParseContext, Parser, RawDocument, ToDatabaseRecord, hash_documents,
        t212_csv::Trading212CsvSource,
    };

    const HEADER: &str = "Action,Time (UTC),ISIN,Ticker,Name,Notes,ID,No. of shares,Price / share,Currency (Price / share),Exchange rate,Total,Currency (Total),Currency conversion fee,Currency (Currency conversion fee),Merchant name,Merchant category";

    fn row(id: &str, when: &str, amount: f64) -> String {
        format!("Card debit,{when} 12:00:00+00:00,,,,,{id},,,,,{amount:.2},\"EUR\",,,,\n")
    }

    /// Stage one export the way the pipeline does — the file's own bytes decide
    /// its `source_hash`, and therefore its `source_key`.
    fn stage_export(pool: &crate::db::DbPool, csv: &str, name: &str) -> String {
        let docs = vec![RawDocument::file(
            DocumentKind::Csv,
            csv.as_bytes().to_vec(),
            PathBuf::from(name),
        )];
        let ctx = ParseContext {
            source_hash: hash_documents(&docs),
            stored_path: None,
            source_path: Some(name.to_string()),
            fetched_at: 0,
        };
        let parsed = Trading212CsvSource::new(PathBuf::from(name))
            .parse(&docs, &ctx)
            .expect("the fixture parses");
        let mut conn = pool.get().unwrap();
        let tx = conn.transaction().unwrap();
        let outcomes = parsed.save(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(outcomes.len(), 1, "one file is one statement");
        outcomes[0].statement_id.clone()
    }

    /// `(description, status)` of every line of a statement, by date.
    fn lines_of(pool: &crate::db::DbPool, statement_id: &str) -> Vec<(String, String)> {
        let conn = pool.get().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT description, status FROM bank_statement_lines
                 WHERE statement_id=?1 ORDER BY posted_at",
            )
            .unwrap();
        let rows = stmt
            .query_map(params![statement_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        rows
    }

    /// Lines posted in a given month across every live statement, whatever
    /// their status — the count the clobber used to silently reduce.
    fn lines_in_month(pool: &crate::db::DbPool, month: &str) -> i64 {
        let conn = pool.get().unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM bank_statement_lines l
             JOIN bank_statements s ON s.id = l.statement_id
             WHERE s.deleted_at IS NULL
               AND strftime('%Y-%m', l.posted_at/1000, 'unixepoch') = ?1",
            params![month],
            |r| r.get(0),
        )
        .unwrap()
    }

    /// Two exports whose ranges overlap. February used to be a single
    /// `trading212:csv:csv:2026-02` bucket: whichever file staged second
    /// deleted the other's pending February lines and repointed the bucket at
    /// itself, losing roughly three weeks of activity with no trace. The file
    /// is the unit now, and the overlap is resolved per line by `dedupe_key`.
    fn overlapping_exports() -> (String, String) {
        let early = format!(
            "{HEADER}\n{}{}",
            row("id-feb-01", "2026-02-01", -10.0),
            row("id-feb-03", "2026-02-03", -20.0),
        );
        let late = format!(
            "{HEADER}\n{}{}",
            row("id-feb-03", "2026-02-03", -20.0),
            row("id-feb-20", "2026-02-20", -30.0),
        );
        (early, late)
    }

    #[test]
    fn overlapping_exports_keep_every_line_when_the_later_file_stages_second() {
        let pool = crate::db::init_memory().unwrap();
        let (early, late) = overlapping_exports();

        let first = stage_export(&pool, &early, "from_2026-02-01_to_2026-02-03.csv");
        let second = stage_export(&pool, &late, "from_2026-02-03_to_2026-02-20.csv");
        assert_ne!(first, second, "two files, two statements");

        assert_eq!(
            lines_of(&pool, &first)
                .iter()
                .map(|(_, status)| status.as_str())
                .collect::<Vec<_>>(),
            ["pending", "pending"],
            "staging the second file must not touch the first file's lines"
        );
        assert_eq!(
            lines_of(&pool, &second)
                .iter()
                .map(|(_, status)| status.as_str())
                .collect::<Vec<_>>(),
            ["duplicate", "pending"],
            "the repeated 3 February line is visible as a duplicate, not imported twice"
        );
        assert_eq!(
            lines_in_month(&pool, "2026-02"),
            4,
            "three distinct days plus the duplicate; nothing was deleted"
        );
    }

    #[test]
    fn overlapping_exports_keep_every_line_in_the_other_order_too() {
        let pool = crate::db::init_memory().unwrap();
        let (early, late) = overlapping_exports();

        let first = stage_export(&pool, &late, "from_2026-02-03_to_2026-02-20.csv");
        let second = stage_export(&pool, &early, "from_2026-02-01_to_2026-02-03.csv");

        assert_eq!(
            lines_of(&pool, &first)
                .iter()
                .map(|(_, status)| status.as_str())
                .collect::<Vec<_>>(),
            ["pending", "pending"],
        );
        // Whichever file stages first owns the shared line; the other reports
        // it as a duplicate. The pair of assertions is deliberately symmetric
        // with the test above.
        assert_eq!(
            lines_of(&pool, &second)
                .iter()
                .map(|(_, status)| status.as_str())
                .collect::<Vec<_>>(),
            ["pending", "duplicate"],
        );
        assert_eq!(lines_in_month(&pool, "2026-02"), 4);
    }

    // -----------------------------------------------------------------------
    // Account identity
    // -----------------------------------------------------------------------

    fn import_all(pool: &crate::db::DbPool, statement_id: &str) -> ImportOutcome {
        let mut conn = pool.get().unwrap();
        let tx = conn.transaction().unwrap();
        let outcome = import_statement(
            &tx,
            statement_id,
            ImportRequest {
                lines: Vec::new(),
                root_id: None,
                counterpart_account_id: None,
                auto_link: Some(false),
            },
            "EUR",
        )
        .unwrap();
        tx.commit().unwrap();
        outcome
    }

    /// `(id, name, type)` of every live account.
    fn accounts_of(pool: &crate::db::DbPool) -> Vec<(String, String, String)> {
        let conn = pool.get().unwrap();
        let mut stmt = conn
            .prepare("SELECT id, name, type FROM accounts WHERE deleted_at IS NULL ORDER BY name")
            .unwrap();
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        rows
    }

    /// An imported account is an ordinary row: its id is minted, not derived
    /// from `(source, external_id)`, which is what makes the identity editable
    /// later without moving where the next import looks.
    #[test]
    fn an_imported_account_gets_a_minted_id_and_is_reused_by_identity() {
        let pool = crate::db::init_memory().unwrap();
        let (early, late) = overlapping_exports();

        let first = stage_export(&pool, &early, "one.csv");
        import_all(&pool, &first);
        let created = accounts_of(&pool);
        assert_eq!(created.len(), 1, "one identity, one account");
        let account_id = created[0].0.clone();
        assert_eq!(created[0].2, "cash");

        let derived = stable_uuid(
            uuid::Uuid::from_u128(0x0a1c_2e4f_6b8d_4f01_9a3c_5e7f_9b1d_2f40),
            "account:trading212:csv",
        );
        assert_ne!(
            account_id, derived,
            "the id must not be derived from the provider identity"
        );
        assert_eq!(
            uuid::Uuid::parse_str(&account_id)
                .unwrap()
                .get_version_num(),
            7,
            "ordinary accounts are v7, the project's convention"
        );

        // A second file of the same identity reuses the row by lookup, not by
        // recomputing an id.
        let second = stage_export(&pool, &late, "two.csv");
        import_all(&pool, &second);
        let after = accounts_of(&pool);
        assert_eq!(after.len(), 1, "still one account");
        assert_eq!(after[0].0, account_id);
    }

    /// An import must never overwrite an edit the user made. `resolve_account`
    /// only ever INSERTs, and `save_statement` writes the statement's own copy
    /// of the name — this pins that rather than relying on it staying true.
    #[test]
    fn an_edited_account_survives_a_later_import() {
        let pool = crate::db::init_memory().unwrap();
        let (early, late) = overlapping_exports();

        let first = stage_export(&pool, &early, "one.csv");
        import_all(&pool, &first);
        let account_id = accounts_of(&pool)[0].0.clone();

        {
            let conn = pool.get().unwrap();
            conn.execute(
                "UPDATE accounts SET name='My broker', type='bank', opening_balance=25.0,
                                     note='hand written' WHERE id=?1",
                params![account_id],
            )
            .unwrap();
        }

        let second = stage_export(&pool, &late, "two.csv");
        import_all(&pool, &second);

        let conn = pool.get().unwrap();
        let (id, name, type_, opening, note): (String, String, String, f64, Option<String>) = conn
            .query_row(
                "SELECT id, name, type, opening_balance, note FROM accounts",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(id, account_id, "the id never changes");
        assert_eq!(name, "My broker");
        assert_eq!(type_, "bank");
        assert_eq!(opening, 25.0);
        assert_eq!(note.as_deref(), Some("hand written"));
    }

    /// With a random id, the primary key can no longer be the conflict target
    /// that matters. Resolving the same identity twice inside one transaction
    /// must still yield one account.
    #[test]
    fn the_same_identity_resolved_twice_in_one_transaction_creates_one_account() {
        let pool = crate::db::init_memory().unwrap();
        let (early, late) = overlapping_exports();
        let first = stage_export(&pool, &early, "one.csv");
        let second = stage_export(&pool, &late, "two.csv");

        // Scoped: the test pool is one connection wide, so the read below has
        // to wait for this one to go back.
        {
            let mut conn = pool.get().unwrap();
            let tx = conn.transaction().unwrap();
            for id in [&first, &second] {
                import_statement(
                    &tx,
                    id,
                    ImportRequest {
                        lines: Vec::new(),
                        root_id: None,
                        counterpart_account_id: None,
                        auto_link: Some(false),
                    },
                    "EUR",
                )
                .unwrap();
            }
            tx.commit().unwrap();
        }

        assert_eq!(accounts_of(&pool).len(), 1);
    }

    /// Re-dropping identical bytes stays a no-op: same key, same hash.
    #[test]
    fn re_dropping_the_same_export_changes_nothing() {
        let pool = crate::db::init_memory().unwrap();
        let (early, _) = overlapping_exports();

        let first = stage_export(&pool, &early, "export.csv");
        let again = stage_export(&pool, &early, "export-renamed.csv");
        assert_eq!(
            first, again,
            "the bytes identify the statement, not the name"
        );
        assert_eq!(lines_in_month(&pool, "2026-02"), 2);
    }
}

/// The type a new account gets: what it *holds*, not what kind of institution
/// it is at.
///
/// The rule is the root's kind. A bank has savings products — a Livret A, an
/// LDD, an épargne — and everything else it holds is cash. A broker's account
/// is cash; the securities sit in a sibling leaf under the same root. A bank
/// without branches is cash too: it has no livrets to offer.
pub(crate) fn default_account_type(source: &str, name: &str) -> &'static str {
    let (_, kind) = root_for_source(source);
    match kind {
        "bank" => {
            let lower = name.to_lowercase();
            if ["ldd", "livret", "epargne", "épargne"]
                .iter()
                .any(|needle| lower.contains(needle))
            {
                "savings"
            } else {
                "cash"
            }
        }
        _ => "cash",
    }
}
