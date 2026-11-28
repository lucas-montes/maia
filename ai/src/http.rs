//! Helpers shared by the provider backends.

/// What to report for a rejected request whose body carried no JSON error.
///
/// A wrong base URL usually lands on a web page rather than the API, and the
/// page comes back as several KB of HTML (Google's 405 robot page, a docs
/// site's 404). Repeating that verbatim buries the one useful fact, so an HTML
/// body is replaced by a hint naming the URL that was called.
pub(crate) fn error_text(status: reqwest::StatusCode, body: &str, url: &str) -> String {
    let body = body.trim();
    if body.is_empty() {
        return status.canonical_reason().unwrap_or("request failed").to_string();
    }
    let head = body.get(..body.len().min(64)).unwrap_or(body).to_ascii_lowercase();
    if head.starts_with("<!doctype html") || head.starts_with("<html") {
        return format!("{url} answered with a web page, not the API; check the model's base URL");
    }
    body.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::StatusCode;

    #[test]
    fn an_html_page_becomes_a_base_url_hint() {
        let page = r#"<html lang="en" dir=ltr><meta charset=utf-8><title>Error 405 (Bad Request)!!1</title>"#;
        let text = error_text(StatusCode::METHOD_NOT_ALLOWED, page, "https://example.com/x/interactions");
        assert!(text.contains("https://example.com/x/interactions"), "{text}");
        assert!(text.contains("base URL"), "{text}");
        assert!(!text.contains("<html"), "{text}");
    }

    #[test]
    fn plain_bodies_and_empty_ones_are_kept_readable() {
        assert_eq!(error_text(StatusCode::BAD_GATEWAY, "upstream down", "u"), "upstream down");
        assert_eq!(error_text(StatusCode::NOT_FOUND, "  ", "u"), "Not Found");
    }
}
