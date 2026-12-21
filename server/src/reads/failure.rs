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
    /// From before failures were structured, and not understood.
    Other,
}

/// One model that was asked and gave no usable answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    pub model_id: String,
    pub model: String,
    /// `ai::Failure::as_str`.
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
}

fn words(failure: &str) -> &str {
    match failure {
        "budget_used" => "daily limit reached",
        "quota_exhausted" => "quota used up",
        "rate_limited" => "rate limited",
        "api_error" => "provider failing",
        "network_error" => "unreachable",
        "timeout" => "timed out",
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
        }
    }

    pub fn no_strategy(summary: &str) -> Self {
        Self::because(Reason::NoStrategy, summary)
    }

    pub fn no_picture(summary: impl Into<String>) -> Self {
        Self::because(Reason::NoPicture, summary)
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
        }
    }

    /// Whether a model was not asked because the day's calls were used up: the
    /// read may work tomorrow.
    pub fn lost_to_budget(&self) -> bool {
        self.attempts
            .iter()
            .any(|a| a.failure == ai::Failure::BudgetUsed.as_str())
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
