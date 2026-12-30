//! The matching that costs nothing, as steps: the rules over every read
//! receipt (`matching::run_all`), and the sweeps over what is still open
//! (`matching::sweep`). A sure rule applies; the rest are suggestions.

use std::sync::Arc;

use serde_json::{Value, json};

use super::upkeep::{no_settings, plural, with_conn};
use super::{Ctx, Outcome, Step, StepFuture};
use crate::matching::sweep;

pub fn steps() -> Vec<Arc<dyn Step>> {
    vec![
        Arc::new(MatchRules),
        Arc::new(MatchOtherStores),
        Arc::new(MatchLikeness),
        Arc::new(PaymentsMissed),
        Arc::new(MatchModel),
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
