//! The steps the server has (`Registry::builtin`).

use std::sync::Arc;

use chrono::Local;
use maia_read::ai_setup::ReadKind;
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Ctx, Outcome, Step, StepFuture, Trigger};

pub fn all() -> Vec<Arc<dyn Step>> {
    let mut steps: Vec<Arc<dyn Step>> = vec![
        Arc::new(ReadLeft(ReadKind::Receipt)),
        Arc::new(ReadLeft(ReadKind::Statement)),
        Arc::new(ReadNew),
    ];
    steps.extend(super::upkeep::steps());
    steps.extend(super::files::steps());
    steps.extend(super::matching::steps());
    steps
}

/// Tries per document when the settings say none.
pub const TRIES_PER_DOCUMENT: u32 = 3;

/// `read_receipts`, `read_statements`: what is left of a kind, read again
/// with a strategy (`scheduled_reading::read`).
struct ReadLeft(ReadKind);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReadSettings {
    strategy: Option<String>,
    tries_per_document: Option<u32>,
}

impl ReadLeft {
    fn noun(&self) -> &'static str {
        match self.0 {
            ReadKind::Receipt => "receipt",
            ReadKind::Statement => "statement",
        }
    }
}

/// Whether a daily trigger of the run's workflow is open now: a run the
/// window started stops reading when it closes; one started otherwise does
/// not.
fn window_open(ctx: &Ctx) -> bool {
    if ctx.trigger != "daily" {
        return true;
    }
    let now = Local::now();
    let windows: Vec<_> = ctx
        .workflow
        .triggers
        .iter()
        .filter_map(|t| match t {
            Trigger::Daily { window } => Some(window),
            _ => None,
        })
        .collect();
    windows.is_empty() || windows.iter().any(|w| w.open_at(now))
}

impl Step for ReadLeft {
    fn name(&self) -> &'static str {
        match self.0 {
            ReadKind::Receipt => "read_receipts",
            ReadKind::Statement => "read_statements",
        }
    }

    fn title(&self) -> &'static str {
        match self.0 {
            ReadKind::Receipt => "Read the receipts left",
            ReadKind::Statement => "Read the statement PDFs left",
        }
    }

    fn description(&self) -> &'static str {
        match self.0 {
            ReadKind::Receipt => {
                "Receipts that failed, need review or were never read, read again with a strategy; then matching"
            }
            ReadKind::Statement => {
                "Statement PDFs that failed, need review or were never read, read again with a strategy; then matching"
            }
        }
    }

    fn settings_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "strategy": {
                    "type": "string",
                    "title": "Strategy",
                    "description": "Without one, nothing is read",
                },
                "triesPerDocument": {
                    "type": "integer",
                    "title": "Tries per document",
                    "description": "While it keeps failing; a changed strategy starts again",
                    "minimum": 1,
                    "maximum": maia_read::ai_setup::MAX_TRIES,
                    "default": TRIES_PER_DOCUMENT,
                },
            },
            "additionalProperties": false,
        })
    }

    fn settings_schema_for(&self, conn: &Connection) -> Value {
        let mut schema = self.settings_schema();
        let strategies = maia_read::ai_setup::strategies(conn).unwrap_or_default();
        let (ids, names): (Vec<_>, Vec<_>) = strategies
            .into_iter()
            .filter(|s| s.kind == self.0)
            .map(|s| (s.id, s.name))
            .unzip();
        let strategy = &mut schema["properties"]["strategy"];
        strategy["enum"] = json!(ids);
        strategy["enumTitles"] = json!(names);
        schema
    }

    fn check(&self, conn: &Connection, settings: &Value) -> Result<(), String> {
        let Some(id) = settings.get("strategy").and_then(Value::as_str) else {
            return Ok(());
        };
        let kind: Option<String> = conn
            .query_row("SELECT kind FROM ai_strategies WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .ok();
        match kind {
            Some(k) if k == self.0.as_str() => Ok(()),
            Some(_) => Err(format!("strategy must read {}s", self.noun())),
            None => Err(format!("strategy {id} does not exist")),
        }
    }

    fn run(&self, ctx: Ctx, settings: Value) -> StepFuture {
        let kind = self.0;
        let noun = self.noun();
        Box::pin(async move {
            let settings: ReadSettings = serde_json::from_value(settings)?;
            let Some(strategy) = settings.strategy else {
                return Ok(Outcome {
                    changed: false,
                    summary: json!({ "words": "No strategy chosen: nothing read" }),
                });
            };
            let tries = settings.tries_per_document.unwrap_or(TRIES_PER_DOCUMENT);
            let open = {
                let ctx = ctx.clone();
                move || window_open(&ctx)
            };
            let done =
                crate::scheduled_reading::read(&ctx.state, kind, &strategy, tries, &open).await?;
            let words = done.words(noun);
            if let Some(words) = &words
                && !cfg!(test)
            {
                crate::notifier::notify(&ctx.workflow.name, words);
            }
            let mut summary = serde_json::to_value(&done)?;
            summary["words"] = json!(words.unwrap_or_else(|| format!("No {noun}s left to read")));
            Ok(Outcome {
                changed: done.kind.read > 0,
                summary,
            })
        })
    }
}

/// `read_receipt`: the receipts its `receipt.uploaded` events name, read
/// with the strategy each was queued with (the one that reads new receipts
/// when it arrived); with no events (Run now), every receipt waiting to be
/// read. `handlers::receipt_ocr::read_new`.
struct ReadNew;

impl Step for ReadNew {
    fn name(&self) -> &'static str {
        "read_receipt"
    }

    fn title(&self) -> &'static str {
        "Read the new receipts"
    }

    fn description(&self) -> &'static str {
        "Receipts just uploaded, read with the strategy that reads new receipts (AI › Strategies); then matching"
    }

    fn settings_schema(&self) -> Value {
        json!({ "type": "object", "properties": {}, "additionalProperties": false })
    }

    fn run(&self, ctx: Ctx, _settings: Value) -> StepFuture {
        Box::pin(async move {
            use crate::handlers::receipt_ocr;
            let ids: Vec<String> = ctx
                .events
                .iter()
                .filter(|e| e.kind == receipt_ocr::UPLOADED)
                .filter_map(|e| e.subject_id.clone())
                .collect();
            if ids.is_empty() && !ctx.events.is_empty() {
                return Ok(Outcome {
                    changed: false,
                    summary: json!({ "words": "No new receipts to read" }),
                });
            }
            let done = receipt_ocr::read_new(&ctx.state, ids).await;
            let (changed, summary) = receipt_ocr::outcome(&done);
            Ok(Outcome { changed, summary })
        })
    }
}
