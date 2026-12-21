//! Scheduled reading: in a daily window (or from Run now), receipts and
//! statement PDFs that failed, need review or were never read are read again
//! with the strategy chosen for it per kind (`Schedule` in
//! `maia_read::ai_setup`). Reading on arrival is untouched; this is a sweep
//! on top.
//!
//! A document is not read again by a strategy that already read it here,
//! until the strategy's steps change (its fingerprint); one that keeps
//! failing gets `max_tries`. A try that failed only because a daily cloud
//! limit was reached is not counted. A run reads receipts in small batches
//! (step by step, as Read ▾ does) and statements one at a time; it starts no
//! more once the window closes or once the daily cloud limits leave no step
//! of the strategy that can run. Then receipt matching runs, the summary is kept in
//! `scheduled_runs` and sent as a desktop notification.
//! context/receipts/reading.md#scheduled-reading.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{Local, TimeZone, Timelike};
use maia_read::ai_setup::{ReadKind, Schedule, Strategy};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::reads::failure::Reason;
use crate::reads::{ReadFailure, State};
use crate::{db, server::AppState};

/// Receipts read together, step by step: big enough that a local model is
/// loaded once for several, small enough that a closing window stops soon.
const RECEIPT_BATCH: usize = 8;
/// How often the window is looked at.
const TICK: Duration = Duration::from_secs(60);

/// What started a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Trigger {
    Window,
    Manual,
}

impl Trigger {
    fn as_str(self) -> &'static str {
        match self {
            Trigger::Window => "window",
            Trigger::Manual => "manual",
        }
    }
}

/// Why a run stopped before it read everything it chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Stop {
    WindowClosed,
    Budget,
    /// Every model of the strategy is resting after failing.
    Resting,
}

/// What a run did with one kind.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KindSummary {
    /// The strategy's name.
    pub strategy: String,
    /// Chosen to be read.
    pub chosen: u32,
    /// Read, and how each ended.
    pub read: u32,
    pub settled: u32,
    pub needs_review: u32,
    pub failed: u32,
    /// Could not be started (no picture or PDF, being read), with why.
    pub refused: u32,
    /// Chosen but not read: the window closed, the budget ran out or the
    /// models are resting.
    pub left: u32,
}

/// What a run did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub receipts: Option<KindSummary>,
    pub statements: Option<KindSummary>,
    /// Calls to cloud models while it ran, by anyone.
    pub cloud_calls: u32,
    pub stopped: Option<Stop>,
}

impl Summary {
    /// The notification's text; `None` when there was nothing to read.
    pub fn words(&self) -> Option<String> {
        let mut parts = Vec::new();
        for (noun, kind) in [("receipt", &self.receipts), ("statement", &self.statements)] {
            let Some(k) = kind else { continue };
            if k.chosen == 0 {
                continue;
            }
            let plural = if k.read == 1 { "" } else { "s" };
            let mut line = format!(
                "{} {noun}{plural} read: {} settled, {} to review, {} failed",
                k.read, k.settled, k.needs_review, k.failed
            );
            if k.left > 0 {
                line.push_str(&format!("; {} left", k.left));
            }
            parts.push(line);
        }
        if parts.is_empty() {
            return None;
        }
        parts.push(format!("{} cloud calls", self.cloud_calls));
        match self.stopped {
            Some(Stop::Budget) => parts.push("stopped: the day's cloud limits are reached".into()),
            Some(Stop::WindowClosed) => parts.push("stopped: the window closed".into()),
            Some(Stop::Resting) => {
                parts.push("stopped: every model is resting after failing".into())
            }
            None => {}
        }
        Some(parts.join(". "))
    }
}

/// The run going now, for the desktop to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub id: String,
    pub trigger: Trigger,
    pub started_at: i64,
    /// What it reads now; `None` before it chose or while matching.
    pub kind: Option<ReadKind>,
    pub done: u32,
    pub total: u32,
}

/// At most one run at a time.
#[derive(Clone, Default)]
pub struct Running(Arc<Mutex<Option<Progress>>>);

impl Running {
    pub fn now(&self) -> Option<Progress> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn begin(&self, progress: Progress) -> bool {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return false;
        }
        *slot = Some(progress);
        true
    }

    fn update(&self, f: impl FnOnce(&mut Progress)) {
        if let Some(p) = self.0.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            f(p);
        }
    }

    fn end(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// A document's scheduled reads with one strategy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    pub fingerprint: String,
    pub tries: u32,
}

/// Whether a document in [state] (`None`: never read) is read by the
/// scheduled strategy, given what it already tried with it ([attempt]) and
/// the strategy's [fingerprint] now. Failed, needing review and never read
/// are read; once read by the strategy as it is, only one whose last read
/// [failed] is read again, whatever reading it has from before, up to
/// [max_tries].
pub fn eligible(
    state: Option<State>,
    failed: bool,
    attempt: Option<&Attempt>,
    fingerprint: &str,
    max_tries: u32,
) -> bool {
    match state {
        None | Some(State::NeedsReview | State::Failed) => {}
        Some(State::Queued | State::Reading | State::Settled | State::Locked) => return false,
    }
    match attempt {
        Some(a) if a.fingerprint == fingerprint => failed && a.tries < max_tries,
        _ => true,
    }
}

fn attempt(
    conn: &Connection,
    kind: ReadKind,
    key: &str,
    strategy: &str,
) -> rusqlite::Result<Option<Attempt>> {
    conn.query_row(
        "SELECT fingerprint, tries FROM scheduled_attempts
          WHERE kind = ?1 AND key = ?2 AND strategy_id = ?3",
        params![kind.as_str(), key, strategy],
        |r| {
            Ok(Attempt {
                fingerprint: r.get(0)?,
                tries: r.get::<_, i64>(1)?.max(0) as u32,
            })
        },
    )
    .optional()
}

/// One more try with [strategy] as it is now; a changed strategy starts
/// counting again.
fn count_try(
    conn: &Connection,
    kind: ReadKind,
    key: &str,
    strategy: &Strategy,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO scheduled_attempts (kind, key, strategy_id, fingerprint, tries, last_at)
         VALUES (?1, ?2, ?3, ?4, 1, ?5)
         ON CONFLICT (kind, key, strategy_id) DO UPDATE SET
            tries = CASE WHEN fingerprint = excluded.fingerprint THEN tries + 1 ELSE 1 END,
            fingerprint = excluded.fingerprint, last_at = excluded.last_at",
        params![kind.as_str(), key, strategy.id, strategy.fingerprint(), now],
    )?;
    Ok(())
}

/// Takes back a try that says nothing about the document
/// ([ReadFailure::not_tried]).
fn uncount_try(
    conn: &Connection,
    kind: ReadKind,
    key: &str,
    strategy: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE scheduled_attempts SET tries = max(tries - 1, 0)
          WHERE kind = ?1 AND key = ?2 AND strategy_id = ?3",
        params![kind.as_str(), key, strategy],
    )?;
    Ok(())
}

/// A document to read: [key] is what its reading hangs on (a receipt's id, a
/// statement file's hash), [target] what reads it (the receipt's id, one of
/// the file's statement ids).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub key: String,
    pub target: String,
}

fn last_read_failed(record: Option<&crate::reads::Record>) -> bool {
    record.is_some_and(|r| r.state == State::Failed || r.last_failure.is_some())
}

/// The receipts to read with [strategy]: live, not confirmed, with a picture.
pub fn receipts(
    state: &AppState,
    conn: &Connection,
    strategy: &Strategy,
    max_tries: u32,
) -> anyhow::Result<Vec<Chosen>> {
    let fingerprint = strategy.fingerprint();
    let ids: Vec<String> = conn
        .prepare(
            "SELECT id FROM receipts WHERE deleted_at IS NULL AND confirmed_at IS NULL
              ORDER BY created_at, id",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for id in ids {
        let record = crate::handlers::receipt_ocr::record(state, conn, &id)?;
        let tried = attempt(conn, ReadKind::Receipt, &id, &strategy.id)?;
        if eligible(
            record.as_ref().map(|r| r.state),
            last_read_failed(record.as_ref()),
            tried.as_ref(),
            &fingerprint,
            max_tries,
        ) && crate::handlers::receipt_ocr::has_picture(state, &id)
        {
            out.push(Chosen {
                key: id.clone(),
                target: id,
            });
        }
    }
    Ok(out)
}

/// The Firstrade statement files to read with [strategy], one statement id
/// per file; one whose reading the user fixed is left alone.
pub fn statements(
    state: &AppState,
    conn: &Connection,
    strategy: &Strategy,
    max_tries: u32,
) -> anyhow::Result<Vec<Chosen>> {
    use crate::statements::firstrade_pdf;
    let fingerprint = strategy.fingerprint();
    let files: Vec<(String, String)> = conn
        .prepare(
            "SELECT source_hash, min(id) FROM bank_statements WHERE source = 'firstrade'
              GROUP BY source_hash ORDER BY min(created_at), source_hash",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (hash, id) in files {
        let record = firstrade_pdf::record(state, conn, &hash)?;
        let fixed = record
            .as_ref()
            .and_then(firstrade_pdf::current_of)
            .is_some_and(|r| r.reading_id.as_deref() == Some(crate::statement_readings::MERGED));
        if fixed {
            continue;
        }
        let tried = attempt(conn, ReadKind::Statement, &hash, &strategy.id)?;
        if eligible(
            record.as_ref().map(|r| r.state),
            last_read_failed(record.as_ref()),
            tried.as_ref(),
            &fingerprint,
            max_tries,
        ) {
            out.push(Chosen {
                key: hash,
                target: id,
            });
        }
    }
    Ok(out)
}

/// Whether the day's cloud limits leave no step of [strategy] that can run:
/// every step has a cloud model whose service or own limit is reached.
fn out_of_budget(ai: &crate::ai_setup::Ai, strategy: &Strategy) -> bool {
    ai.steps(strategy, &[]).iter().all(|(_, route)| {
        std::iter::once(&route.model_id)
            .chain(&route.ocr_model_id)
            .any(|id| ai.models.get(id).is_some_and(|m| !m.affordable()))
    })
}

/// How a document ended, and why its read failed, if it did.
fn ended(
    state: &AppState,
    conn: &Connection,
    kind: ReadKind,
    key: &str,
) -> (Option<State>, Option<ReadFailure>) {
    let record = match kind {
        ReadKind::Receipt => crate::handlers::receipt_ocr::record(state, conn, key),
        ReadKind::Statement => crate::statements::firstrade_pdf::record(state, conn, key),
    }
    .ok()
    .flatten();
    let state = record.as_ref().map(|r| r.state);
    (state, record.and_then(|r| r.last_failure))
}

/// Counts a document as the read went, not as it rests: one that keeps an
/// earlier reading after a failed read has failed.
fn tally(summary: &mut KindSummary, state: Option<State>, failure: Option<&ReadFailure>) {
    if failure.is_some_and(|f| f.reason == Reason::Resting) {
        summary.left += 1;
        return;
    }
    summary.read += 1;
    match state {
        _ if failure.is_some() => summary.failed += 1,
        Some(State::Settled | State::Locked) => summary.settled += 1,
        Some(State::NeedsReview) => summary.needs_review += 1,
        _ => summary.failed += 1,
    }
}

/// What a run is told.
pub struct Options {
    /// Asked before each batch: `false` starts no more (the window closed).
    pub keep_going: Box<dyn Fn() -> bool + Send + Sync>,
    /// Send the summary as a desktop notification.
    pub notify: bool,
}

/// Starts a run in the background, unless one is going: its id.
pub fn start(state: &AppState, trigger: Trigger, options: Options) -> Option<String> {
    let id = uuid::Uuid::now_v7().to_string();
    let started_at = db::server_time_ms();
    let progress = Progress {
        id: id.clone(),
        trigger,
        started_at,
        kind: None,
        done: 0,
        total: 0,
    };
    if !state.scheduled.begin(progress) {
        return None;
    }
    let saved = state
        .db
        .get()
        .map_err(anyhow::Error::from)
        .and_then(|conn| {
            conn.execute(
                "INSERT INTO scheduled_runs (id, started_at, trigger) VALUES (?1, ?2, ?3)",
                params![id, started_at, trigger.as_str()],
            )?;
            Ok(())
        });
    if let Err(e) = saved {
        tracing::warn!(error = %e, "could not record the scheduled reading's run");
    }
    let state = state.clone();
    let run_id = id.clone();
    tokio::spawn(async move {
        let summary = run(&state, &options).await;
        finish(&state, &run_id, &summary);
        if options.notify
            && let Some(words) = summary.words()
        {
            crate::notifier::notify("Scheduled reading", &words);
        }
        state.scheduled.end();
    });
    Some(id)
}

fn finish(state: &AppState, id: &str, summary: &Summary) {
    let saved = state
        .db
        .get()
        .map_err(anyhow::Error::from)
        .and_then(|conn| {
            conn.execute(
                "UPDATE scheduled_runs SET ended_at = ?2, summary = ?3 WHERE id = ?1",
                params![id, db::server_time_ms(), serde_json::to_string(summary)?],
            )?;
            Ok(())
        });
    if let Err(e) = saved {
        tracing::warn!(error = %e, "could not save the scheduled reading's summary");
    }
}

/// Reads what the schedule chooses, receipts first, then runs matching.
async fn run(state: &AppState, options: &Options) -> Summary {
    let ai = state.ai();
    let schedule = ai.setup.schedule.clone();
    let calls_before = ai.budget.counts();
    let mut summary = Summary::default();
    for kind in ReadKind::ALL {
        let Some(strategy) = schedule
            .strategy(kind)
            .and_then(|id| ai.setup.strategy(id))
            .cloned()
        else {
            continue;
        };
        let chosen = {
            let Ok(conn) = state.db.get() else { break };
            let found = match kind {
                ReadKind::Receipt => receipts(state, &conn, &strategy, schedule.max_tries),
                ReadKind::Statement => statements(state, &conn, &strategy, schedule.max_tries),
            };
            match found {
                Ok(found) => found,
                Err(e) => {
                    tracing::warn!(kind = kind.as_str(), error = %e, "scheduled reading: could not choose");
                    continue;
                }
            }
        };
        let mut done = KindSummary {
            strategy: strategy.name.clone(),
            chosen: chosen.len() as u32,
            ..Default::default()
        };
        state.scheduled.update(|p| {
            p.kind = Some(kind);
            p.done = 0;
            p.total = chosen.len() as u32;
        });
        let stopped = read_kind(state, &strategy, kind, &chosen, options, &mut done).await;
        summary.stopped = summary.stopped.or(stopped);
        match kind {
            ReadKind::Receipt => summary.receipts = Some(done),
            ReadKind::Statement => summary.statements = Some(done),
        }
    }
    state.scheduled.update(|p| p.kind = None);
    if summary.receipts.as_ref().is_some_and(|r| r.read > 0)
        || summary.statements.as_ref().is_some_and(|s| s.read > 0)
    {
        let matched = state
            .db
            .get()
            .map_err(anyhow::Error::from)
            .and_then(|conn| crate::matching::run_all(&conn, db::server_time_ms()));
        if let Err(e) = matched {
            tracing::warn!(error = %e, "scheduled reading: matching failed");
        }
    }
    let after = state.ai().budget.counts();
    summary.cloud_calls = if after.day == calls_before.day {
        after.total().saturating_sub(calls_before.total())
    } else {
        after.total()
    };
    summary
}

/// Reads [chosen] with [strategy]; why it stopped early, if it did.
async fn read_kind(
    state: &AppState,
    strategy: &Strategy,
    kind: ReadKind,
    chosen: &[Chosen],
    options: &Options,
    done: &mut KindSummary,
) -> Option<Stop> {
    let batch = match kind {
        ReadKind::Receipt => RECEIPT_BATCH,
        ReadKind::Statement => 1,
    };
    for (i, group) in chosen.chunks(batch).enumerate() {
        let stop = if !(options.keep_going)() {
            Some(Stop::WindowClosed)
        } else {
            let ai = state.ai();
            if out_of_budget(&ai, strategy) {
                Some(Stop::Budget)
            } else {
                ai.all_resting(strategy).then_some(Stop::Resting)
            }
        };
        if let Some(stop) = stop {
            done.left += (chosen.len() - i * batch) as u32;
            return Some(stop);
        }
        {
            let Ok(conn) = state.db.get() else {
                return None;
            };
            for c in group {
                if let Err(e) = count_try(&conn, kind, &c.key, strategy, db::server_time_ms()) {
                    tracing::warn!(error = %e, "scheduled reading: could not count a try");
                }
            }
        }
        let started: Vec<String> = match kind {
            ReadKind::Receipt => {
                let ids = group.iter().map(|c| c.target.clone()).collect();
                let (jobs, refused) =
                    crate::handlers::receipt_ocr::queue_receipts(state, ids, &strategy.id);
                for (id, why) in &refused {
                    tracing::info!(receipt = %id, %why, "scheduled reading: not read");
                }
                done.refused += refused.len() as u32;
                let started = jobs.iter().map(|j| j.id.clone()).collect();
                crate::handlers::receipt_ocr::run_strategy(
                    state.clone(),
                    jobs,
                    crate::receipt_readings::Cause::Scheduled,
                )
                .await;
                started
            }
            ReadKind::Statement => {
                let c = &group[0];
                match crate::handlers::statement_readings::read_scheduled(
                    state,
                    &c.target,
                    &strategy.id,
                )
                .await
                {
                    Ok(()) => vec![c.key.clone()],
                    Err(why) => {
                        tracing::info!(statement = %c.target, %why, "scheduled reading: not read");
                        done.refused += 1;
                        Vec::new()
                    }
                }
            }
        };
        if let Ok(conn) = state.db.get() {
            for key in &started {
                let (end, failure) = ended(state, &conn, kind, key);
                tally(done, end, failure.as_ref());
                if failure.is_some_and(|f| f.not_tried())
                    && let Err(e) = uncount_try(&conn, kind, key, &strategy.id)
                {
                    tracing::warn!(error = %e, "scheduled reading: could not take a try back");
                }
            }
        }
        state.scheduled.update(|p| p.done += group.len() as u32);
    }
    None
}

// ---- The window ----

/// When the window [schedule] is in at [now] last opened, as epoch ms.
pub fn opened_at(schedule: &Schedule, now: chrono::DateTime<Local>) -> Option<i64> {
    let start = maia_read::ai_setup::minutes(&schedule.start)?;
    let today = now.date_naive().and_hms_opt(start / 60, start % 60, 0)?;
    let today = Local.from_local_datetime(&today).earliest()?;
    let opened = if today > now {
        today - chrono::Duration::days(1)
    } else {
        today
    };
    Some(opened.timestamp_millis())
}

fn minute_of(now: chrono::DateTime<Local>) -> u32 {
    now.hour() * 60 + now.minute()
}

/// Whether a window run is due now: a strategy is chosen, the window is
/// open, and no window run started since it opened.
fn due(state: &AppState, now: chrono::DateTime<Local>) -> anyhow::Result<bool> {
    let schedule = state.ai().setup.schedule.clone();
    if schedule.receipt.is_none() && schedule.statement.is_none() {
        return Ok(false);
    }
    if !schedule.open_at(minute_of(now)) {
        return Ok(false);
    }
    let Some(opened) = opened_at(&schedule, now) else {
        return Ok(false);
    };
    let conn = state.db.get()?;
    let ran: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM scheduled_runs WHERE trigger = 'window' AND started_at >= ?1)",
        [opened],
        |r| r.get(0),
    )?;
    Ok(!ran)
}

/// Starts the window's clock. A run a restart cut short is marked ended.
pub fn spawn(state: AppState) {
    if let Ok(conn) = state.db.get()
        && let Err(e) = conn.execute(
            "UPDATE scheduled_runs SET ended_at = started_at, summary = '{\"interrupted\":true}'
              WHERE ended_at IS NULL",
            [],
        )
    {
        tracing::warn!(error = %e, "could not close the scheduled runs a restart cut short");
    }
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(TICK);
        loop {
            interval.tick().await;
            match due(&state, Local::now()) {
                Ok(true) => {
                    let watched = state.clone();
                    let keep_going = Box::new(move || {
                        watched.ai().setup.schedule.open_at(minute_of(Local::now()))
                    });
                    let options = Options {
                        keep_going,
                        notify: true,
                    };
                    if let Some(id) = start(&state, Trigger::Window, options) {
                        tracing::info!(run = %id, "scheduled reading: the window opened");
                    }
                }
                Ok(false) => {}
                Err(e) => {
                    tracing::warn!(error = %e, "scheduled reading: could not check the window")
                }
            }
        }
    });
}

// ---- What the desktop reads ----

/// One run as listed.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRow {
    pub id: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub trigger: String,
    pub summary: Option<serde_json::Value>,
}

/// The runs, newest first, [per_page] from page [page] (0-based), and how
/// many there are.
pub fn runs(conn: &Connection, page: u32, per_page: u32) -> rusqlite::Result<(Vec<RunRow>, u32)> {
    let total: i64 = conn.query_row("SELECT count(*) FROM scheduled_runs", [], |r| r.get(0))?;
    let rows = conn
        .prepare(
            "SELECT id, started_at, ended_at, trigger, summary FROM scheduled_runs
              ORDER BY started_at DESC, id DESC LIMIT ?1 OFFSET ?2",
        )?
        .query_map(
            params![i64::from(per_page), i64::from(page) * i64::from(per_page)],
            |r| {
                Ok(RunRow {
                    id: r.get(0)?,
                    started_at: r.get(1)?,
                    ended_at: r.get(2)?,
                    trigger: r.get(3)?,
                    summary: r
                        .get::<_, Option<String>>(4)?
                        .and_then(|s| serde_json::from_str(&s).ok()),
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok((rows, total.max(0) as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tried(fingerprint: &str, tries: u32) -> Attempt {
        Attempt {
            fingerprint: fingerprint.into(),
            tries,
        }
    }

    #[test]
    fn failed_needing_review_and_unread_are_read_busy_settled_and_locked_are_not() {
        for state in [None, Some(State::Failed), Some(State::NeedsReview)] {
            assert!(eligible(state, false, None, "f", 3), "{state:?}");
        }
        for state in [State::Queued, State::Reading, State::Settled, State::Locked] {
            assert!(!eligible(Some(state), false, None, "f", 3), "{state:?}");
        }
    }

    #[test]
    fn a_strategy_reads_a_document_once_until_its_steps_change() {
        let once = tried("f", 1);
        assert!(!eligible(
            Some(State::NeedsReview),
            false,
            Some(&once),
            "f",
            3
        ));
        assert!(!eligible(None, false, Some(&once), "f", 3));
        assert!(eligible(
            Some(State::NeedsReview),
            false,
            Some(&once),
            "g",
            3
        ));
    }

    #[test]
    fn a_failed_document_gets_its_tries() {
        assert!(eligible(
            Some(State::Failed),
            true,
            Some(&tried("f", 2)),
            "f",
            3
        ));
        assert!(!eligible(
            Some(State::Failed),
            true,
            Some(&tried("f", 3)),
            "f",
            3
        ));
        assert!(eligible(
            Some(State::Failed),
            true,
            Some(&tried("g", 3)),
            "f",
            3
        ));
        // One with a reading from before, whose last read failed, too.
        let review = Some(State::NeedsReview);
        assert!(eligible(review, true, Some(&tried("f", 2)), "f", 3));
        assert!(!eligible(review, true, Some(&tried("f", 3)), "f", 3));
    }

    #[test]
    fn the_window_opened_today_or_yesterday() {
        let schedule = Schedule {
            start: "23:00".into(),
            end: "02:00".into(),
            ..Schedule::default()
        };
        let at = |d: u32, h: u32, m: u32| Local.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap();
        assert_eq!(
            opened_at(&schedule, at(19, 1, 0)),
            Some(at(18, 23, 0).timestamp_millis())
        );
        assert_eq!(
            opened_at(&schedule, at(18, 23, 30)),
            Some(at(18, 23, 0).timestamp_millis())
        );
    }

    #[test]
    fn the_summary_says_what_was_read() {
        let summary = Summary {
            receipts: Some(KindSummary {
                strategy: "Night".into(),
                chosen: 4,
                read: 3,
                settled: 1,
                needs_review: 1,
                failed: 1,
                refused: 0,
                left: 1,
            }),
            statements: Some(KindSummary::default()),
            cloud_calls: 7,
            stopped: Some(Stop::Budget),
        };
        assert_eq!(
            summary.words().unwrap(),
            "3 receipts read: 1 settled, 1 to review, 1 failed; 1 left. 7 cloud calls. \
             stopped: the day's cloud limits are reached"
        );
        assert_eq!(Summary::default().words(), None);
    }
}
