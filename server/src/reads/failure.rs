//! Why the last read of a document gave nothing: a reason, and how each model
//! asked failed. Stored as JSON in `document_reads.last_failure`; its
//! `summary` is what people are shown, everywhere the same.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// Every model asked failed; `attempts` says how.
    Models,
    /// No strategy reads this kind of document.
    NoStrategy,
    /// The picture is not stored or cannot be opened.
    NoPicture,
    /// No step of the strategy could run.
    NoStep,
    /// No model was asked: each is resting after failing, or its key was
    /// refused. `until` says when the first is asked again.
    Resting,
    /// A model answered, but the answer could not be saved.
    NotSaved,
    /// From before failures were structured, and not understood.
    Other,
}

/// One model that was asked and gave no usable answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    pub model_id: String,
    pub model: String,
    /// `ai::Failure::as_str`, or [RESTING] / [KEY_REFUSED] when not asked.
    pub failure: String,
    /// The provider's own words.
    pub error: String,
}

impl From<&ai::Attempt> for Attempt {
    fn from(a: &ai::Attempt) -> Self {
        Attempt {
            model_id: a.model.id.clone(),
            model: a.model.name.clone(),
            failure: a.failure.as_str().into(),
            error: a.error.clone(),
        }
    }
}

/// Not asked: it is cooling down after failing.
pub const RESTING: &str = "resting";
/// Not asked: its key was refused.
pub const KEY_REFUSED: &str = "key_refused";

impl From<crate::ai_setup::Resting> for Attempt {
    fn from(r: crate::ai_setup::Resting) -> Self {
        let (failure, error) = match r.until {
            Some(until) => (
                RESTING,
                format!("not asked: resting until {}", clock(until)),
            ),
            None => (KEY_REFUSED, "not asked: its key was refused".into()),
        };
        Attempt {
            model_id: r.model_id,
            model: r.model,
            failure: failure.into(),
            error,
        }
    }
}

/// A time as people read it, on the server's clock.
fn clock(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%-d %b %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

/// The failed calls of a chain; none when it had no model to ask.
pub fn attempts(error: &ai::ChainError) -> Vec<Attempt> {
    match error {
        ai::ChainError::Empty => Vec::new(),
        ai::ChainError::AllFailed(all) => all.iter().map(Attempt::from).collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadFailure {
    pub reason: Reason,
    /// One short line: each model once, with why.
    pub summary: String,
    pub attempts: Vec<Attempt>,
    /// With `resting`: when the first of the models is asked again (epoch ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
}

fn words(failure: &str) -> &str {
    match failure {
        "budget_used" => "daily limit reached",
        "quota_exhausted" => "quota used up",
        "rate_limited" => "rate limited",
        "api_error" => "provider failing",
        "network_error" => "unreachable",
        "timeout" => "timed out",
        RESTING => "resting",
        KEY_REFUSED => "key refused",
        "empty" => "gave no answer",
        "incomplete" => "answer cut short",
        "bad_json" | "schema_mismatch" => "unusable answer",
        other => other,
    }
}

impl ReadFailure {
    fn because(reason: Reason, summary: impl Into<String>) -> Self {
        ReadFailure {
            reason,
            summary: summary.into(),
            attempts: Vec::new(),
            until: None,
        }
    }

    pub fn no_strategy(summary: &str) -> Self {
        Self::because(Reason::NoStrategy, summary)
    }

    pub fn no_picture(summary: impl Into<String>) -> Self {
        Self::because(Reason::NoPicture, summary)
    }

    pub fn not_saved(why: impl std::fmt::Display) -> Self {
        Self::because(
            Reason::NotSaved,
            format!("the answer could not be saved: {why}"),
        )
    }

    /// Nothing was asked; [until]: when the first model is back, if any is.
    pub fn resting(attempts: Vec<Attempt>, until: Option<i64>) -> Self {
        let mut failure = Self::models(attempts);
        failure.reason = Reason::Resting;
        failure.until = until;
        if let Some(until) = until {
            let (waiting, refused): (Vec<_>, Vec<_>) =
                failure.attempts.iter().partition(|a| a.failure == RESTING);
            let ids = |all: Vec<&Attempt>| {
                let mut ids: Vec<&str> = Vec::new();
                for a in all {
                    if !ids.contains(&a.model_id.as_str()) {
                        ids.push(&a.model_id);
                    }
                }
                ids.join(", ")
            };
            failure.summary = format!("models resting until {}: {}", clock(until), ids(waiting));
            if !refused.is_empty() {
                failure
                    .summary
                    .push_str(&format!("; key refused: {}", ids(refused)));
            }
        }
        failure
    }

    /// How a read that got no answer failed: [resting] are the steps not
    /// asked, [failed] the calls made.
    pub fn unread(failed: Vec<Attempt>, resting: Vec<crate::ai_setup::Resting>) -> Self {
        let until = resting.iter().filter_map(|r| r.until).min();
        let waiting: Vec<Attempt> = resting.into_iter().map(Attempt::from).collect();
        if failed.is_empty() && !waiting.is_empty() {
            return Self::resting(waiting, until);
        }
        Self::models(failed.into_iter().chain(waiting).collect())
    }

    /// Every step failed with [attempts]; without any, no step could run.
    pub fn models(attempts: Vec<Attempt>) -> Self {
        if attempts.is_empty() {
            return Self::because(Reason::NoStep, "no step of the strategy could read it");
        }
        // A model asked twice is said once, as it failed last.
        let mut last: Vec<&Attempt> = Vec::new();
        for a in &attempts {
            match last.iter_mut().find(|l| l.model_id == a.model_id) {
                Some(seen) => *seen = a,
                None => last.push(a),
            }
        }
        let summary = last
            .iter()
            .map(|a| format!("{}: {}", a.model_id, words(&a.failure)))
            .collect::<Vec<_>>()
            .join("; ");
        ReadFailure {
            reason: Reason::Models,
            summary,
            attempts,
            until: None,
        }
    }

    /// Whether a model was not asked because the day's calls were used up: the
    /// read may work tomorrow.
    pub fn lost_to_budget(&self) -> bool {
        self.attempts
            .iter()
            .any(|a| a.failure == ai::Failure::BudgetUsed.as_str())
    }

    /// Whether the read says nothing about the document, so the try is not
    /// counted: lost to the day's limits, or no model was asked.
    pub fn not_tried(&self) -> bool {
        self.reason == Reason::Resting || self.lost_to_budget()
    }

    /// The text errors were kept as before v39: `every model failed: <id>
    /// (<model>): <error>; ...`. [outcome] is how a model's last failed call
    /// was recorded.
    pub fn from_text(text: &str, mut outcome: impl FnMut(&str) -> Option<String>) -> Self {
        let mut attempts: Vec<Attempt> = Vec::new();
        for part in text.split("; ") {
            let part = part.strip_prefix("every model failed: ").unwrap_or(part);
            let named = part.split_once(" (").and_then(|(id, rest)| {
                let (model, error) = rest.split_once("): ")?;
                (!id.contains(' ')).then_some((id, model, error))
            });
            match (named, attempts.last_mut()) {
                (Some((id, model, error)), _) => attempts.push(Attempt {
                    model_id: id.into(),
                    model: model.into(),
                    failure: if error.contains(ai::BUDGET_USED) {
                        ai::Failure::BudgetUsed.as_str().into()
                    } else {
                        outcome(id).unwrap_or_else(|| ai::Failure::Api.as_str().into())
                    },
                    error: error.into(),
                }),
                // A provider's message may hold the separator itself.
                (None, Some(last)) => {
                    last.error.push_str("; ");
                    last.error.push_str(part);
                }
                (None, None) => {}
            }
        }
        if attempts.is_empty() {
            Self::because(Reason::Other, text)
        } else {
            Self::models(attempts)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attempt(id: &str, failure: &str) -> Attempt {
        Attempt {
            model_id: id.into(),
            model: "m".into(),
            failure: failure.into(),
            error: "x".into(),
        }
    }

    #[test]
    fn a_summary_says_each_model_once_as_it_failed_last() {
        let f = ReadFailure::models(vec![
            attempt("gemma", "timeout"),
            attempt("flash", "budget_used"),
            attempt("gemma", "rate_limited"),
        ]);
        assert_eq!(f.summary, "gemma: rate limited; flash: daily limit reached");
        assert!(f.lost_to_budget());
        assert_eq!(ReadFailure::models(vec![]).reason, Reason::NoStep);
    }

    #[test]
    fn a_read_that_asked_nobody_says_until_when() {
        let resting = |id: &str, until| crate::ai_setup::Resting {
            model_id: id.into(),
            model: "m".into(),
            until,
        };
        let f = ReadFailure::unread(
            vec![],
            vec![
                resting("a", Some(90_000)),
                resting("b", Some(60_000)),
                resting("c", None),
            ],
        );
        assert_eq!((f.reason, f.until), (Reason::Resting, Some(60_000)));
        assert!(
            f.summary.starts_with("models resting until "),
            "{}",
            f.summary
        );
        assert!(
            f.summary.ends_with(": a, b; key refused: c"),
            "{}",
            f.summary
        );
        assert!(f.not_tried());

        let mixed = ReadFailure::unread(vec![attempt("d", "timeout")], vec![resting("a", Some(1))]);
        assert_eq!(mixed.reason, Reason::Models);
        assert_eq!(mixed.summary, "d: timed out; a: resting");
        assert!(!mixed.not_tried());
    }

    #[test]
    fn the_old_text_is_understood() {
        let text = "every model failed: gemma (google/gemma:free): 429: slow; down; every model failed: flash (gemini-3.6-flash): daily cloud budget used up (x: 20 calls a day): asked again tomorrow";
        let f = ReadFailure::from_text(text, |id| (id == "gemma").then(|| "rate_limited".into()));
        assert_eq!(f.summary, "gemma: rate limited; flash: daily limit reached");
        assert_eq!(f.attempts[0].model, "google/gemma:free");
        assert_eq!(f.attempts[0].error, "429: slow; down");
        let odd = ReadFailure::from_text("the receipt has no stored image", |_| None);
        assert_eq!(
            (odd.reason, odd.summary.as_str()),
            (Reason::Other, "the receipt has no stored image")
        );
    }
}
