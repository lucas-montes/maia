//! The matching that costs nothing, as steps: the rules over every read
//! receipt (`matching::run_all`), and the sweeps over what is still open
//! (`matching::sweep`). A sure rule applies; the rest are suggestions.

use std::sync::Arc;

use serde_json::{Value, json};

use rusqlite::Connection;

use super::upkeep::{no_settings, plural, with_conn};
use super::{Ctx, Outcome, Step, StepCall, StepFuture, Trigger, Workflow};
use crate::matching::sweep;

/// The seeded workflow that matches what a reading found.
pub const MATCH_READ_RECEIPT: &str = "match-read-receipt";
/// The seeded workflow that looks for receipts' payments after an import.
pub const MATCH_AFTER_IMPORT: &str = "match-after-import";
/// The seeded workflow that runs every matching step after the night's reading.
pub const NIGHTLY_MATCHING: &str = "nightly-matching";

/// The three matching workflows, made when missing; one already there is
/// left as it is. Each ends with `matching_coverage`.
pub fn seed(conn: &Connection, now: i64) -> anyhow::Result<()> {
    let calls = |steps: &[&str]| {
        steps
            .iter()
            .chain(std::iter::once(&"matching_coverage"))
            .map(|s| StepCall {
                step: (*s).into(),
                settings: json!({}),
            })
            .collect()
    };
    let event = |kind: &str| {
        vec![Trigger::Event {
            kinds: vec![kind.into()],
        }]
    };
    let seeded = [
        Workflow {
            id: MATCH_READ_RECEIPT.into(),
            name: "Match a read receipt".into(),
            enabled: true,
            triggers: event("receipt.read"),
            conditions: Vec::new(),
            steps: calls(&["match_rules", "match_other_stores", "match_likeness"]),
            settings: json!({}),
            seeded: true,
        },
        Workflow {
            id: MATCH_AFTER_IMPORT.into(),
            name: "Match after an import".into(),
            enabled: true,
            triggers: event("statement.imported"),
            conditions: Vec::new(),
            steps: calls(&["match_rules", "payments_missed"]),
            settings: json!({}),
            seeded: true,
        },
        Workflow {
            id: NIGHTLY_MATCHING.into(),
            name: "Nightly matching".into(),
            enabled: true,
            triggers: vec![Trigger::Workflow {
                workflow: crate::db::READ_WHAT_IS_LEFT.into(),
                changed_only: false,
            }],
            conditions: Vec::new(),
            steps: calls(&[
                "match_rules",
                "match_other_stores",
                "match_likeness",
                "payments_missed",
                "match_model",
                "lookup_openfoodfacts",
            ]),
            settings: json!({}),
            seeded: true,
        },
    ];
    for w in seeded {
        if super::get(conn, &w.id)?.is_none() {
            super::save(conn, &w, now)?;
        }
    }
    Ok(())
}

pub fn steps() -> Vec<Arc<dyn Step>> {
    vec![
        Arc::new(MatchRules),
        Arc::new(MatchOtherStores),
        Arc::new(MatchLikeness),
        Arc::new(PaymentsMissed),
        Arc::new(MatchModel),
        Arc::new(LookupOpenFoodFacts),
        Arc::new(MatchingCoverage),
    ]
}

/// `match_rules`: every read receipt matched again by the rules (store,
/// transaction, lines), as after a reading.
struct MatchRules;

impl Step for MatchRules {
    fn name(&self) -> &'static str {
        "match_rules"
    }

    fn title(&self) -> &'static str {
        "Match by the rules"
    }

    fn description(&self) -> &'static str {
        "Every read receipt's store, transaction and lines, by the rules that apply on their own"
    }

    fn settings_schema(&self) -> Value {
        no_settings()
    }

    fn run(&self, ctx: Ctx, _settings: Value) -> StepFuture {
        Box::pin(async move {
            let (passes, made) = with_conn(&ctx, |conn| {
                let before = crate::events::last_seq(conn)?;
                let passes = crate::matching::run_all(conn, crate::db::server_time_ms())?;
                Ok((passes, crate::events::last_seq(conn)? - before))
            })
            .await?;
            let priced: usize = passes.iter().map(|p| p.priced_lines).sum();
            let linked = passes.iter().filter(|p| p.transaction_id.is_some()).count();
            Ok(Outcome {
                changed: made > 0,
                summary: json!({
                    "receipts": passes.len(),
                    "withTransaction": linked,
                    "priced": priced,
                    "changes": made,
                    "words": format!(
                        "{} matched; {} changed",
                        plural(passes.len(), "receipt", "receipts"),
                        plural(made as usize, "thing", "things")
                    ),
                }),
            })
        })
    }
}

/// `match_other_stores` ([`sweep::other_stores`]).
struct MatchOtherStores;

impl Step for MatchOtherStores {
    fn name(&self) -> &'static str {
        "match_other_stores"
    }

    fn title(&self) -> &'static str {
        "Match from other stores"
    }

    fn description(&self) -> &'static str {
        "The same barcode linked at another store links the product; the same brand and name is suggested"
    }

    fn settings_schema(&self) -> Value {
        no_settings()
    }

    fn run(&self, ctx: Ctx, _settings: Value) -> StepFuture {
        Box::pin(async move {
            let run = ctx.run_id.clone();
            let out = with_conn(&ctx, move |conn| {
                let tx = conn.unchecked_transaction()?;
                let out = sweep::other_stores(&tx, Some(&run), crate::db::server_time_ms())?;
                tx.commit()?;
                Ok(out)
            })
            .await?;
            Ok(Outcome {
                changed: out.linked + out.suggested > 0,
                summary: json!({
                    "linked": out.linked,
                    "suggested": out.suggested,
                    "conflicting": out.conflicting,
                    "priced": out.priced,
                    "words": format!(
                        "{} linked, {} suggested",
                        plural(out.linked, "product", "products"),
                        out.suggested
                    ),
                }),
            })
        })
    }
}

/// `match_likeness` ([`sweep::likeness`]).
struct MatchLikeness;

impl Step for MatchLikeness {
    fn name(&self) -> &'static str {
        "match_likeness"
    }

    fn title(&self) -> &'static str {
        "Match by likeness"
    }

    fn description(&self) -> &'static str {
        "An ingredient whose name holds at least half a product's printed words is suggested"
    }

    fn settings_schema(&self) -> Value {
        no_settings()
    }

    fn run(&self, ctx: Ctx, _settings: Value) -> StepFuture {
        Box::pin(async move {
            let run = ctx.run_id.clone();
            let out = with_conn(&ctx, move |conn| {
                let tx = conn.unchecked_transaction()?;
                let out = sweep::likeness(&tx, Some(&run), crate::db::server_time_ms())?;
                tx.commit()?;
                Ok(out)
            })
            .await?;
            Ok(Outcome {
                changed: out.suggested > 0,
                summary: json!({
                    "suggested": out.suggested,
                    "tied": out.tied,
                    "oneWord": out.one_word,
                    "words": format!("{} suggested", plural(out.suggested, "ingredient", "ingredients")),
                }),
            })
        })
    }
}

/// `payments_missed` ([`sweep::payments`]).
struct PaymentsMissed;

impl Step for PaymentsMissed {
    fn name(&self) -> &'static str {
        "payments_missed"
    }

    fn title(&self) -> &'static str {
        "Find missed payments"
    }

    fn description(&self) -> &'static str {
        "For a receipt without a transaction, the nearest expense and the test it failed, or why there is none"
    }

    fn settings_schema(&self) -> Value {
        no_settings()
    }

    fn run(&self, ctx: Ctx, _settings: Value) -> StepFuture {
        Box::pin(async move {
            let run = ctx.run_id.clone();
            let out = with_conn(&ctx, move |conn| {
                let tx = conn.unchecked_transaction()?;
                let out = sweep::payments(&tx, Some(&run), crate::db::server_time_ms())?;
                tx.commit()?;
                Ok(out)
            })
            .await?;
            Ok(Outcome {
                changed: out.suggested > 0,
                summary: json!({
                    "receipts": out.receipts,
                    "suggested": out.suggested,
                    "unpaid": out.unpaid,
                    "words": format!(
                        "{} without a transaction; {} suggested",
                        plural(out.receipts, "receipt", "receipts"),
                        out.suggested
                    ),
                }),
            })
        })
    }
}

/// `match_model`'s settings.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ModelSettings {
    #[serde(default = "batch_size")]
    batch_size: usize,
    #[serde(default = "max_batches")]
    max_batches: usize,
}

fn batch_size() -> usize {
    20
}

fn max_batches() -> usize {
    10
}

/// `match_model` ([`crate::matching::model_match`]): the products the rules
/// left open, a store at a time, through the `receipt_matching` route,
/// while the day's cloud limits allow; suggestions only.
struct MatchModel;

impl Step for MatchModel {
    fn name(&self) -> &'static str {
        "match_model"
    }

    fn title(&self) -> &'static str {
        "Match with a model"
    }

    fn description(&self) -> &'static str {
        "Asks the receipt-matching model about products still missing a category, brand, package or ingredient; suggests what it says"
    }

    fn settings_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "batchSize": {
                    "type": "integer", "minimum": 1, "maximum": 50, "default": batch_size(),
                    "title": "Products per call",
                    "description": "How many of one shop's products one call asks about",
                },
                "maxBatches": {
                    "type": "integer", "minimum": 1, "maximum": 100, "default": max_batches(),
                    "title": "Calls per run",
                    "description": "At most this many calls in one run; the rest wait for the next",
                },
            },
            "additionalProperties": false,
        })
    }

    fn run(&self, ctx: Ctx, settings: Value) -> StepFuture {
        Box::pin(async move {
            use crate::matching::model_match;
            let s: ModelSettings = serde_json::from_value(settings)?;
            let Some(chain) = ctx.state.chain(maia_read::config::Task::ReceiptMatching) else {
                return Ok(Outcome {
                    changed: false,
                    summary: json!({
                        "stopped": "noModel",
                        "words": "No model is assigned to receipt matching",
                    }),
                });
            };
            let (mut asked, mut batches, mut suggested, mut dropped) = (0, 0, 0, 0);
            let mut stopped: Option<&str> = None;
            let mut model: Option<String> = None;
            loop {
                if batches >= s.max_batches {
                    stopped = Some("maxBatches");
                    break;
                }
                let size = s.batch_size.clamp(1, 50);
                let next = with_conn(&ctx, move |conn| {
                    let batch = model_match::next_batch(&model_match::waiting(conn)?, size);
                    if batch.is_empty() {
                        return Ok(None);
                    }
                    let (prompt, known) = model_match::prompt(conn, &batch)?;
                    Ok(Some((batch, prompt, known)))
                })
                .await?;
                let Some((batch, prompt, known)) = next else {
                    break;
                };
                if !chain.models().iter().any(|m| m.affordable()) {
                    stopped = Some("outOfBudget");
                    break;
                }
                let result = chain
                    .generate_json(model_match::SYSTEM, &prompt, &model_match::schema())
                    .await;
                let failed = match &result {
                    Ok(generated) => generated.attempts.clone(),
                    Err(ai::ChainError::AllFailed(attempts)) => attempts.clone(),
                    Err(ai::ChainError::Empty) => Vec::new(),
                };
                if !failed.is_empty() {
                    let source = format!("products:{}", batch[0].store_id);
                    with_conn(&ctx, move |conn| {
                        let origin = crate::model_errors::Origin {
                            task: maia_read::config::Task::ReceiptMatching.key(),
                            source: &source,
                        };
                        crate::model_errors::log_attempts(
                            conn,
                            &origin,
                            &failed,
                            crate::db::server_time_ms(),
                        )?;
                        Ok(())
                    })
                    .await?;
                }
                let generated = match result {
                    Ok(g) => g,
                    // Every model refused or failed: the rest wait for the next run.
                    Err(e) => {
                        if failed_on_budget(&e) {
                            stopped = Some("outOfBudget");
                            break;
                        }
                        return Err(anyhow::anyhow!("receipt matching: {e}"));
                    }
                };
                let name = generated.model.to_string();
                let run = ctx.run_id.clone();
                let answer = generated.value;
                let n = batch.len();
                let label = name.clone();
                let written = with_conn(&ctx, move |conn| {
                    let tx = conn.unchecked_transaction()?;
                    let out = model_match::record(
                        &tx,
                        &batch,
                        &known,
                        &answer,
                        &label,
                        Some(&run),
                        crate::db::server_time_ms(),
                    )?;
                    tx.commit()?;
                    Ok(out)
                })
                .await?;
                model = Some(name);
                batches += 1;
                asked += n;
                suggested += written.suggested;
                dropped += written.dropped;
            }
            let left = with_conn(&ctx, |conn| Ok(model_match::waiting(conn)?.len())).await?;
            Ok(Outcome {
                changed: suggested > 0,
                summary: json!({
                    "asked": asked,
                    "calls": batches,
                    "suggested": suggested,
                    "dropped": dropped,
                    "left": left,
                    "stopped": stopped,
                    "model": model,
                    "words": format!(
                        "{} asked about, {} suggested{}",
                        plural(asked, "product", "products"),
                        suggested,
                        match stopped {
                            Some("outOfBudget") => format!("; {left} left: the day's cloud calls are used up"),
                            Some("maxBatches") => format!("; {left} left for the next run"),
                            _ => String::new(),
                        }
                    ),
                }),
            })
        })
    }
}

/// Whether every model of the chain refused for the day's limits.
fn failed_on_budget(e: &ai::ChainError) -> bool {
    match e {
        ai::ChainError::AllFailed(attempts) => {
            !attempts.is_empty()
                && attempts
                    .iter()
                    .all(|a| a.failure == ai::Failure::BudgetUsed)
        }
        ai::ChainError::Empty => false,
    }
}

/// `lookup_openfoodfacts`'s settings.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LookupSettings {
    #[serde(default = "max_searches")]
    max_searches: usize,
}

fn max_searches() -> usize {
    20
}

/// `lookup_openfoodfacts` ([`crate::matching::off_lookup`]): Open Food
/// Facts searched by brand and name, a search at most every
/// `openfoodfacts_spacing`, each answer kept `CACHE_DAYS`; suggestions only.
struct LookupOpenFoodFacts;

impl Step for LookupOpenFoodFacts {
    fn name(&self) -> &'static str {
        "lookup_openfoodfacts"
    }

    fn title(&self) -> &'static str {
        "Look up on Open Food Facts"
    }

    fn description(&self) -> &'static str {
        "Searches Open Food Facts for products with a brand or a cleaned name; one close hit suggests a barcode, brand and package, and the nutrition for a new ingredient"
    }

    fn settings_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "maxSearches": {
                    "type": "integer", "minimum": 1, "maximum": 200, "default": max_searches(),
                    "title": "Searches per run",
                    "description": "At most this many searches in one run (Open Food Facts allows 10 a minute); the rest wait for the next",
                },
            },
            "additionalProperties": false,
        })
    }

    fn run(&self, ctx: Ctx, settings: Value) -> StepFuture {
        Box::pin(async move {
            use crate::matching::off_lookup;
            use crate::openfoodfacts as off;
            let s: LookupSettings = serde_json::from_value(settings)?;
            let (on, wanted) = with_conn(&ctx, |conn| {
                Ok((off::lookup_enabled(conn)?, off_lookup::wanted(conn)?))
            })
            .await?;
            if !on {
                return Ok(Outcome {
                    changed: false,
                    summary: json!({ "stopped": "off", "words": "Open Food Facts lookups are off" }),
                });
            }
            let base = ctx.state.config.openfoodfacts_url.clone();
            let spacing = ctx.state.config.openfoodfacts_spacing;
            let (mut searched, mut cached, mut suggested, mut drafts, mut none, mut ambiguous) =
                (0, 0, 0, 0, 0, 0);
            let mut left = 0;
            let mut last: Option<tokio::time::Instant> = None;
            for w in wanted {
                let query = w.query.clone();
                let kept = with_conn(&ctx, move |conn| {
                    Ok(off::cached(conn, &query, crate::db::server_time_ms())?)
                })
                .await?;
                let body = match kept {
                    Some(body) => {
                        cached += 1;
                        body
                    }
                    None if searched >= s.max_searches => {
                        left += 1;
                        continue;
                    }
                    None => {
                        if let Some(at) = last {
                            tokio::time::sleep_until(at + spacing).await;
                        }
                        last = Some(tokio::time::Instant::now());
                        searched += 1;
                        let body = off::search(&base, &w.query)
                            .await
                            .map_err(|e| anyhow::anyhow!("Open Food Facts: {e}"))?;
                        let (query, kept) = (w.query.clone(), body.clone());
                        with_conn(&ctx, move |conn| {
                            Ok(off::keep(conn, &query, &kept, crate::db::server_time_ms())?)
                        })
                        .await?;
                        body
                    }
                };
                let run = ctx.run_id.clone();
                let found = with_conn(&ctx, move |conn| {
                    let tx = conn.unchecked_transaction()?;
                    let out = off_lookup::record(
                        &tx,
                        &w,
                        &body,
                        Some(&run),
                        crate::db::server_time_ms(),
                    )?;
                    tx.commit()?;
                    Ok(out)
                })
                .await?;
                suggested += found.suggested;
                drafts += found.drafts;
                none += usize::from(found.none);
                ambiguous += usize::from(found.ambiguous);
            }
            Ok(Outcome {
                changed: suggested + drafts > 0,
                summary: json!({
                    "searched": searched,
                    "cached": cached,
                    "suggested": suggested,
                    "drafts": drafts,
                    "notFound": none,
                    "ambiguous": ambiguous,
                    "left": left,
                    "words": format!(
                        "{}, {} suggested{}{}",
                        plural(searched, "search", "searches"),
                        suggested,
                        if ambiguous > 0 { format!(", {ambiguous} with more than one close hit") } else { String::new() },
                        if left > 0 { format!("; {left} left for the next run") } else { String::new() },
                    ),
                }),
            })
        })
    }
}

/// `matching_coverage` ([`maia_read::suggestions::coverage`]): how far
/// matching has got, for the run's summary; changes nothing.
struct MatchingCoverage;

impl Step for MatchingCoverage {
    fn name(&self) -> &'static str {
        "matching_coverage"
    }

    fn title(&self) -> &'static str {
        "Count what is matched"
    }

    fn description(&self) -> &'static str {
        "The share of products linked, with a category and with a package, of food and drink lines priced, and the receipts without a transaction"
    }

    fn settings_schema(&self) -> Value {
        no_settings()
    }

    fn run(&self, ctx: Ctx, _settings: Value) -> StepFuture {
        Box::pin(async move {
            use maia_read::suggestions::{coverage, open, percent};
            let (c, waiting) =
                with_conn(&ctx, |conn| Ok((coverage(conn)?, open(conn)?.total))).await?;
            let linked = percent(c.linked, c.food_products);
            let priced = percent(c.food_lines_priced, c.food_lines);
            Ok(Outcome {
                changed: false,
                summary: json!({
                    "linkedPercent": linked,
                    "categoryPercent": percent(c.with_category, c.products),
                    "packagePercent": percent(c.with_package, c.products),
                    "pricedPercent": priced,
                    "receiptsWithoutTransaction": c.receipts_without_transaction,
                    "openSuggestions": waiting,
                    "coverage": c,
                    "words": format!(
                        "{linked}% of food products linked, {priced}% of food lines priced, {} without a transaction, {waiting} suggestions open",
                        plural(c.receipts_without_transaction as usize, "receipt", "receipts"),
                    ),
                }),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db, server::AppState};

    /// The three are valid and react to what they should; a run of "Match a
    /// read receipt" after a reading ends with the coverage in its summary.
    #[tokio::test]
    async fn the_matching_workflows_are_seeded_valid_and_run_on_a_reading() {
        let state = AppState::new(crate::config::Config::default(), db::init_memory().unwrap());
        let conn = state.db.get().unwrap();
        conn.execute(
            "DELETE FROM workflows WHERE id <> ?1",
            [crate::db::READ_WHAT_IS_LEFT],
        )
        .unwrap();
        seed(&conn, 1).unwrap();
        let registry = super::super::Registry::builtin();
        for (id, trigger, last) in [
            (
                MATCH_READ_RECEIPT,
                json!([{ "kind": "event", "kinds": ["receipt.read"] }]),
                "match_likeness",
            ),
            (
                MATCH_AFTER_IMPORT,
                json!([{ "kind": "event", "kinds": ["statement.imported"] }]),
                "payments_missed",
            ),
            (
                NIGHTLY_MATCHING,
                json!([{ "kind": "workflow", "workflow": crate::db::READ_WHAT_IS_LEFT, "changedOnly": false }]),
                "lookup_openfoodfacts",
            ),
        ] {
            let w = super::super::get(&conn, id).unwrap().unwrap();
            assert!(w.seeded && w.enabled, "{id}");
            assert_eq!(serde_json::to_value(&w.triggers).unwrap(), trigger, "{id}");
            let steps: Vec<&str> = w.steps.iter().map(|s| s.step.as_str()).collect();
            assert_eq!(
                steps[steps.len() - 2..],
                [last, "matching_coverage"],
                "{id}"
            );
            super::super::check::workflow(&registry, &conn, &w).unwrap();
        }

        // Only "Match a read receipt" listens for readings.
        conn.execute(
            "UPDATE workflows SET enabled = 0 WHERE id <> ?1",
            [MATCH_READ_RECEIPT],
        )
        .unwrap();
        crate::events::publish(
            &conn,
            &crate::events::Event::signal("receipt.read").about("receipts", "r1"),
            2,
        )
        .unwrap();
        drop(conn);
        for run in super::super::engine::tick(&state, chrono::Local::now()).unwrap() {
            run.await.unwrap();
        }
        let summary: String = state
            .db
            .get()
            .unwrap()
            .query_row(
                "SELECT summary_json FROM workflow_runs WHERE workflow_id = ?1",
                [MATCH_READ_RECEIPT],
                |r| r.get(0),
            )
            .unwrap();
        let summary: Value = serde_json::from_str(&summary).unwrap();
        let coverage = &summary["steps"][3]["summary"];
        assert_eq!(coverage["linkedPercent"], 100, "{summary}");
        assert_eq!(coverage["openSuggestions"], 0);
    }
}
