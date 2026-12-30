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
