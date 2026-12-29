//! Reading what is left: receipts and statement PDFs that failed, need
//! review or were never read are read again with a strategy. The steps
//! `read_receipts` and `read_statements` (`workflows::steps`) call [read];
//! the seeded workflow "Read what is left" runs them in a daily window.
//! Reading on arrival is untouched; this is a sweep on top.
//!
//! A document is not read again by a strategy that already read it here,
//! until the strategy's steps change (its fingerprint); one that keeps
//! failing gets its tries per document. A try that failed only because a
//! daily cloud limit was reached is not counted. Receipts are read in small
//! batches (step by step, as Read ▾ does) and statements one at a time; no
//! more start once the window closes or once the daily cloud limits leave no
//! step of the strategy that can run.
//! context/receipts/reading.md#scheduled-reading.

use maia_read::ai_setup::{ReadKind, Strategy};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::reads::failure::Reason;
use crate::reads::{ReadFailure, State};
use crate::{db, server::AppState};

/// Receipts read together, step by step: big enough that a local model is
/// loaded once for several, small enough that a closing window stops soon.
const RECEIPT_BATCH: usize = 8;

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
pub(crate) fn ended(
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
pub(crate) fn tally(summary: &mut KindSummary, state: Option<State>, failure: Option<&ReadFailure>) {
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

/// What [read] did with one kind.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Done {
    #[serde(flatten)]
    pub kind: KindSummary,
    /// Calls to cloud models while it read, by anyone.
    pub cloud_calls: u32,
    pub stopped: Option<Stop>,
}

impl KindSummary {
    /// "3 receipts read: 1 settled, 1 to review, 1 failed; 1 left"; `None`
    /// when there was nothing to read.
    pub fn words(&self, noun: &str) -> Option<String> {
        if self.chosen == 0 {
            return None;
        }
        let plural = if self.read == 1 { "" } else { "s" };
        let mut line = format!(
            "{} {noun}{plural} read: {} settled, {} to review, {} failed",
            self.read, self.settled, self.needs_review, self.failed
        );
        if self.refused > 0 {
            line.push_str(&format!(", {} could not start", self.refused));
        }
        if self.left > 0 {
            line.push_str(&format!("; {} left", self.left));
        }
        Some(line)
    }
}

impl Done {
    /// In words, for the run's page and the notification; `None` when there
    /// was nothing to read.
    pub fn words(&self, noun: &str) -> Option<String> {
        let mut line = self.kind.words(noun)?;
        let calls = self.cloud_calls;
        line.push_str(&format!(". {calls} cloud call{}", if calls == 1 { "" } else { "s" }));
        match self.stopped {
            Some(Stop::Budget) => line.push_str(". Stopped: the day's cloud limits are reached"),
            Some(Stop::WindowClosed) => line.push_str(". Stopped: the window closed"),
            Some(Stop::Resting) => line.push_str(". Stopped: every model is resting after failing"),
            None => {}
        }
        Some(line)
    }
}

/// Reads what is left of [kind] with strategy [strategy_id], each document
/// at most [max_tries] times while it keeps failing. [keep_going] is asked
/// before each batch: `false` starts no more (the window closed). Matching
/// runs after, when something was read.
pub async fn read(
    state: &AppState,
    kind: ReadKind,
    strategy_id: &str,
    max_tries: u32,
    keep_going: &(dyn Fn() -> bool + Send + Sync),
) -> anyhow::Result<Done> {
    let ai = state.ai();
    let Some(strategy) = ai.setup.strategy(strategy_id).filter(|s| s.kind == kind).cloned() else {
        anyhow::bail!("there is no {} strategy {strategy_id}", kind.as_str());
    };
    let calls_before = ai.budget.counts();
    drop(ai);
    let chosen = {
        let conn = state.db.get()?;
        match kind {
            ReadKind::Receipt => receipts(state, &conn, &strategy, max_tries)?,
            ReadKind::Statement => statements(state, &conn, &strategy, max_tries)?,
        }
    };
    let mut done = Done {
        kind: KindSummary {
            strategy: strategy.name.clone(),
            chosen: chosen.len() as u32,
            ..Default::default()
        },
        ..Default::default()
    };
    done.stopped = read_kind(state, &strategy, kind, &chosen, keep_going, &mut done.kind).await;
    if done.kind.read > 0 {
        let conn = state.db.get()?;
        if let Err(e) = crate::matching::run_all(&conn, db::server_time_ms()) {
            tracing::warn!(error = %e, "reading what is left: matching failed");
        }
    }
    let after = state.ai().budget.counts();
    done.cloud_calls = if after.day == calls_before.day {
        after.total().saturating_sub(calls_before.total())
    } else {
        after.total()
    };
    Ok(done)
}

/// Reads [chosen] with [strategy]; why it stopped early, if it did.
async fn read_kind(
    state: &AppState,
    strategy: &Strategy,
    kind: ReadKind,
    chosen: &[Chosen],
    keep_going: &(dyn Fn() -> bool + Send + Sync),
    done: &mut KindSummary,
) -> Option<Stop> {
    let batch = match kind {
        ReadKind::Receipt => RECEIPT_BATCH,
        ReadKind::Statement => 1,
    };
    for (i, group) in chosen.chunks(batch).enumerate() {
        let stop = if !keep_going() {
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
    }
    None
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
    fn what_was_read_is_said_in_words() {
        let done = Done {
            kind: KindSummary {
                strategy: "Night".into(),
                chosen: 4,
                read: 3,
                settled: 1,
                needs_review: 1,
                failed: 1,
                refused: 0,
                left: 1,
            },
            cloud_calls: 7,
            stopped: Some(Stop::Budget),
        };
        assert_eq!(
            done.words("receipt").unwrap(),
            "3 receipts read: 1 settled, 1 to review, 1 failed; 1 left. 7 cloud calls. \
             Stopped: the day's cloud limits are reached"
        );
        assert_eq!(Done::default().words("receipt"), None);
        let json = serde_json::to_value(&done).unwrap();
        assert_eq!((json["read"].as_u64(), json["stopped"].as_str()), (Some(3), Some("budget")));
    }
}
