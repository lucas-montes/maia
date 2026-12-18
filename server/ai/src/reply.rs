//! What a model said, before and after it is read as JSON.
//!
//! The backends only fetch a [`Reply`]; [`Reply::decode`] is the one place
//! that decides whether it is usable, so every provider is judged the same way
//! and a refused answer keeps its text and the reason it was refused.

use serde::de::DeserializeOwned;
use serde_json::Value;

/// Tokens a call used, as far as the provider says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub input_tokens: Option<u64>,
    /// Everything generated, thinking included.
    pub output_tokens: Option<u64>,
    /// The part of `output_tokens` spent on thinking.
    pub thought_tokens: Option<u64>,
}

/// Why a model did not produce a usable answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The provider refused the request (key, quota, 5xx).
    Api,
    /// Too many requests for now.
    RateLimited,
    /// The day's quota or the credit is used up.
    QuotaExhausted,
    Timeout,
    /// No usable response: connection refused, broken transfer.
    Network,
    /// It answered with no text.
    Empty,
    /// The provider says the answer was cut short or not finished.
    Incomplete,
    /// The text is not a JSON object.
    BadJson,
    /// JSON, but not the shape that was asked for.
    SchemaMismatch,
    /// Not asked: the day's calls to cloud models are used up.
    BudgetUsed,
}

impl Failure {
    pub fn as_str(self) -> &'static str {
        match self {
            Failure::Api => "api_error",
            Failure::RateLimited => "rate_limited",
            Failure::QuotaExhausted => "quota_exhausted",
            Failure::Timeout => "timeout",
            Failure::Network => "network_error",
            Failure::Empty => "empty",
            Failure::Incomplete => "incomplete",
            Failure::BadJson => "bad_json",
            Failure::SchemaMismatch => "schema_mismatch",
            Failure::BudgetUsed => "budget_used",
        }
    }
}

/// A provider's answer as it came.
#[derive(Debug, Clone, Default)]
pub(crate) struct Reply {
    pub text: Option<String>,
    /// The provider's own word for an unfinished answer (`incomplete`, `length`).
    pub unfinished: Option<String>,
    pub usage: Usage,
}

impl Reply {
    /// The text itself, for an answer that is not JSON (a transcript), or why
    /// there is none.
    pub fn plain(&self) -> Result<String, (Failure, String)> {
        if let Some(status) = &self.unfinished {
            return Err((
                Failure::Incomplete,
                format!("the answer was not finished ({status})"),
            ));
        }
        match self.text.as_deref().map(str::trim) {
            Some(text) if !text.is_empty() => Ok(text.to_string()),
            _ => Err((Failure::Empty, "it said nothing".into())),
        }
    }

    /// Reads the text as a `T`, or says why it cannot be.
    pub fn decode<T: DeserializeOwned>(&self) -> Result<T, (Failure, String)> {
        if let Some(status) = &self.unfinished {
            return Err((
                Failure::Incomplete,
                format!("the answer was not finished ({status})"),
            ));
        }
        let text = self.text.as_deref().map(str::trim).unwrap_or_default();
        if text.is_empty() {
            return Err((Failure::Empty, "it said nothing".into()));
        }
        let value: Value = serde_json::from_str(unfence(text))
            .map_err(|e| (Failure::BadJson, format!("not JSON: {e}")))?;
        if !value.is_object() {
            return Err((Failure::BadJson, "not a JSON object".into()));
        }
        serde_json::from_value(value).map_err(|e| {
            (
                Failure::SchemaMismatch,
                format!("does not fit the schema: {e}"),
            )
        })
    }
}

/// Local models in `json_object` mode sometimes wrap the JSON in a Markdown
/// fence despite being told not to, so a fence is tolerated.
fn unfence(text: &str) -> &str {
    text.strip_prefix("```json")
        .or_else(|| text.strip_prefix("```"))
        .and_then(|rest| rest.strip_suffix("```"))
        .unwrap_or(text)
        .trim()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn decode(text: &str) -> Result<Value, Failure> {
        Reply {
            text: Some(text.into()),
            ..Default::default()
        }
        .decode()
        .map_err(|(f, _)| f)
    }

    #[test]
    fn answers_are_read_with_or_without_a_fence() {
        assert_eq!(decode(r#"{"a":1}"#), Ok(json!({"a":1})));
        assert_eq!(decode("```json\n{\"a\":1}\n```"), Ok(json!({"a":1})));
        assert_eq!(decode("```\n{\"a\":1}\n```"), Ok(json!({"a":1})));
        assert_eq!(decode("sure! here it is"), Err(Failure::BadJson));
        assert_eq!(
            decode("[1,2]"),
            Err(Failure::BadJson),
            "the answer must be an object"
        );
        assert_eq!(decode("  "), Err(Failure::Empty));
    }

    #[test]
    fn a_wrong_shape_names_the_field() {
        #[derive(Debug, serde::Deserialize)]
        struct Wanted {
            #[allow(dead_code)]
            total: f64,
        }
        let reply = Reply {
            text: Some(r#"{"sum":1}"#.into()),
            ..Default::default()
        };
        let (failure, why) = reply.decode::<Wanted>().unwrap_err();
        assert_eq!(failure, Failure::SchemaMismatch);
        assert!(why.contains("total"), "{why}");
    }
}
