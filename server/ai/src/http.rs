//! Helpers shared by the provider backends.

use std::time::Duration;

use serde_json::Value;

/// A limit the provider says was reached.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Limit {
    /// Too many requests for now; how long to wait, when it says.
    Busy(Option<Duration>),
    /// The day's quota or the credit is used up; waiting a little won't help.
    Exhausted,
}

/// A non-2xx answer: the provider's own message, and the limit behind it.
pub(crate) struct Rejection {
    pub status: u16,
    pub message: String,
    pub limit: Option<Limit>,
}

pub(crate) async fn rejection(response: reqwest::Response, url: &str) -> Rejection {
    let status = response.status();
    let retry_after = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse().ok())
        .and_then(|s| Duration::try_from_secs_f64(s).ok());
    let text = response.text().await.unwrap_or_default();
    // Gemini sometimes wraps its error object in a one-element array.
    let body = match serde_json::from_str(&text) {
        Ok(Value::Array(mut items)) if !items.is_empty() => items.swap_remove(0),
        Ok(value) => value,
        Err(_) => Value::Null,
    };
    let message = body
        .pointer("/error/message")
        .or_else(|| body.get("error"))
        .and_then(Value::as_str)
        .map_or_else(|| error_text(status, &text, url), str::to_owned);
    let limit = limit(status.as_u16(), retry_after, &text, &body, &message);
    Rejection {
        status: status.as_u16(),
        message,
        limit,
    }
}

fn limit(
    status: u16,
    retry_after: Option<Duration>,
    text: &str,
    body: &Value,
    message: &str,
) -> Option<Limit> {
    match status {
        402 => Some(Limit::Exhausted),
        // Overloaded is only a limit when it comes with a time to come back.
        503 => retry_after.map(|wait| Limit::Busy(Some(wait))),
        429 => {
            // `GenerateRequestsPerDayPerProject…`, `free-models-per-day`,
            // `requests per day`, `insufficient_quota`. Checked before the
            // wait: Gemini names a few seconds even when the day is used up.
            let squeezed: String = text
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .collect::<String>()
                .to_ascii_lowercase();
            if ["perday", "dailylimit", "insufficientquota"]
                .iter()
                .any(|w| squeezed.contains(w))
            {
                return Some(Limit::Exhausted);
            }
            let retry_info = || {
                let details = body.pointer("/error/details")?.as_array()?;
                details
                    .iter()
                    .find_map(|d| d.get("retryDelay")?.as_str())
                    .and_then(duration)
            };
            let in_message = || {
                let lower = message.to_ascii_lowercase();
                ["retry in ", "try again in "]
                    .iter()
                    .find_map(|lead| lower.split_once(lead).and_then(|(_, rest)| duration(rest)))
            };
            Some(Limit::Busy(
                retry_after.or_else(retry_info).or_else(in_message),
            ))
        }
        _ => None,
    }
}

/// The duration a text starts with: `20s`, `1.5s`, `850ms`, `1m20s`.
fn duration(text: &str) -> Option<Duration> {
    let mut rest = text;
    let mut seconds = None;
    loop {
        let digits = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(rest.len());
        let Ok(number) = rest[..digits].parse::<f64>() else {
            break;
        };
        rest = &rest[digits..];
        let units = [("ms", 0.001), ("s", 1.0), ("m", 60.0), ("h", 3600.0)];
        let Some((unit, scale)) = units.iter().find(|(unit, _)| rest.starts_with(unit)) else {
            break;
        };
        rest = &rest[unit.len()..];
        seconds = Some(seconds.unwrap_or(0.0) + number * scale);
    }
    Duration::try_from_secs_f64(seconds?).ok()
}

/// What to report for a rejected request whose body carried no JSON error.
///
/// A wrong base URL usually lands on a web page rather than the API, and the
/// page comes back as several KB of HTML (Google's 405 robot page, a docs
/// site's 404). Repeating that verbatim buries the one useful fact, so an HTML
/// body is replaced by a hint naming the URL that was called.
pub(crate) fn error_text(status: reqwest::StatusCode, body: &str, url: &str) -> String {
    let body = body.trim();
    if body.is_empty() {
        return status
            .canonical_reason()
            .unwrap_or("request failed")
            .to_string();
    }
    let head = body
        .get(..body.len().min(64))
        .unwrap_or(body)
        .to_ascii_lowercase();
    if head.starts_with("<!doctype html") || head.starts_with("<html") {
        return format!("{url} answered with a web page, not the API; check the model's base URL");
    }
    body.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::StatusCode;

    fn limit_of(status: u16, text: &str) -> Option<Limit> {
        let body: Value = serde_json::from_str(text).unwrap();
        let message = body
            .pointer("/error/message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        limit(status, None, text, &body, message)
    }

    #[test]
    fn a_short_limit_says_how_long_to_wait() {
        let secs = |s| Some(Limit::Busy(Some(Duration::from_secs_f64(s))));
        assert_eq!(
            limit_of(
                429,
                r#"{"error":{"message":"slow down","details":[{"@type":"x"},{"retryDelay":"20s"}]}}"#
            ),
            secs(20.0)
        );
        assert_eq!(
            limit_of(429, r#"{"error":{"message":"Please retry in 12.5s."}}"#),
            secs(12.5)
        );
        assert_eq!(
            limit_of(429, r#"{"error":{"message":"Please try again in 1m20s."}}"#),
            secs(80.0)
        );
        assert_eq!(
            limit_of(429, r#"{"error":{"message":"Too many requests"}}"#),
            Some(Limit::Busy(None))
        );
        assert_eq!(
            limit(503, Some(Duration::from_secs(5)), "", &Value::Null, ""),
            secs(5.0)
        );
    }

    #[test]
    fn a_used_up_quota_is_not_waited_for() {
        for text in [
            r#"{"error":{"message":"quota","details":[{"violations":[{"quotaId":"GenerateRequestsPerDayPerProjectPerModel-FreeTier"}]},{"retryDelay":"7s"}]}}"#,
            r#"{"error":{"message":"Rate limit exceeded: free-models-per-day"}}"#,
            r#"{"error":{"message":"You exceeded your current quota","code":"insufficient_quota"}}"#,
        ] {
            assert_eq!(limit_of(429, text), Some(Limit::Exhausted), "{text}");
        }
        assert_eq!(
            limit_of(402, r#"{"error":{"message":"no credits"}}"#),
            Some(Limit::Exhausted)
        );
        assert_eq!(
            limit_of(400, r#"{"error":{"message":"API key not valid"}}"#),
            None
        );
        assert_eq!(limit_of(503, r#"{"error":{"message":"overloaded"}}"#), None);
    }

    #[test]
    fn an_html_page_becomes_a_base_url_hint() {
        let page = r#"<html lang="en" dir=ltr><meta charset=utf-8><title>Error 405 (Bad Request)!!1</title>"#;
        let text = error_text(
            StatusCode::METHOD_NOT_ALLOWED,
            page,
            "https://example.com/x/interactions",
        );
        assert!(
            text.contains("https://example.com/x/interactions"),
            "{text}"
        );
        assert!(text.contains("base URL"), "{text}");
        assert!(!text.contains("<html"), "{text}");
    }

    #[test]
    fn plain_bodies_and_empty_ones_are_kept_readable() {
        assert_eq!(
            error_text(StatusCode::BAD_GATEWAY, "upstream down", "u"),
            "upstream down"
        );
        assert_eq!(error_text(StatusCode::NOT_FOUND, "  ", "u"), "Not Found");
    }
}
