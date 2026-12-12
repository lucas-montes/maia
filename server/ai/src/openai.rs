//! OpenAI-compatible chat completions: OpenAI itself, OpenRouter, Ollama,
//! llama.cpp, vLLM — anything that answers `POST {base}/chat/completions`.
//!
//! Structured output is asked for with `response_format: json_schema`. Not
//! every compatible server honours it (older Ollama builds, some OpenRouter
//! routes), so a 400 on that request is retried once with plain
//! `json_object` and the schema spelled out in the system prompt instead.

use serde_json::{Value, json};

use crate::http::{Limit, Rejection, rejection};
use crate::reply::{Reply, Usage};

pub const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
pub const OPENROUTER_BASE_URL: &str = "https://openrouter.ai/api/v1";

/// Same ceiling as the Gemini backend: a local vision model on a CPU can be
/// slow, but a hung upstream must not pin a request forever.
const REQUEST_TIMEOUT_SECS: u64 = 120;

#[derive(Debug, Clone)]
pub struct Model {
    name: String,
    api_key: String,
    base_url: String,
    client: reqwest::Client,
}

/// Failure from an OpenAI-compatible request.
#[derive(Debug)]
pub enum OpenAiError {
    Http(reqwest::Error),
    Api {
        status: u16,
        message: String,
        limit: Option<Limit>,
    },
}

impl std::fmt::Display for OpenAiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenAiError::Http(e) => write!(f, "{e}"),
            OpenAiError::Api {
                status, message, ..
            } => write!(f, "openai-compatible {status}: {message}"),
        }
    }
}

impl std::error::Error for OpenAiError {}

impl From<reqwest::Error> for OpenAiError {
    fn from(err: reqwest::Error) -> Self {
        OpenAiError::Http(err)
    }
}

/// What a request carries besides the prompt text.
pub enum UserPart {
    Text(String),
    /// Raw base64, labelled with its MIME type; sent as a data URI.
    Image {
        mime: String,
        base64: String,
    },
}

impl Model {
    /// An empty [api_key] sends no `Authorization` header at all, which is what
    /// a local Ollama expects.
    pub fn new(api_key: String, name: String, base_url: String) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .build()
            .unwrap_or_default();
        Self {
            name,
            api_key: api_key.trim().to_string(),
            base_url: normalize_base_url(&base_url),
            client,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Asks for JSON matching [schema] (JSON Schema, not Gemini's dialect —
    /// see [`crate::schema::to_json_schema`]) and returns the answer as it came.
    pub async fn ask(
        &self,
        system: Option<String>,
        parts: Vec<UserPart>,
        schema: Value,
    ) -> Result<Reply, OpenAiError> {
        let content = Self::content(parts);

        let strict = self
            .send(&self.body(
                system.clone(),
                &content,
                json!({
                    "type": "json_schema",
                    "json_schema": { "name": "output", "schema": schema, "strict": false }
                }),
            ))
            .await;
        match strict {
            Err(OpenAiError::Api {
                status: 400,
                ref message,
                ..
            }) => {
                tracing::warn!(model = %self.name, %message, "json_schema rejected; retrying with json_object");
                let system = format!(
                    "{}Answer with a single JSON object matching this JSON Schema, and nothing else:\n{}",
                    system.map(|s| format!("{s}\n\n")).unwrap_or_default(),
                    schema_text(&schema),
                );
                self.send(&self.body(Some(system), &content, json!({ "type": "json_object" })))
                    .await
            }
            other => other,
        }
    }

    /// Asks without a response format: the answer is plain text, as an OCR
    /// model gives a transcript.
    pub async fn ask_plain(
        &self,
        system: Option<String>,
        parts: Vec<UserPart>,
    ) -> Result<Reply, OpenAiError> {
        let content = Self::content(parts);
        let mut body = self.body(system, &content, Value::Null);
        if let Some(o) = body.as_object_mut() {
            o.remove("response_format");
        }
        self.send(&body).await
    }

    fn content(parts: Vec<UserPart>) -> Vec<Value> {
        parts
            .into_iter()
            .map(|part| match part {
                UserPart::Text(text) => json!({ "type": "text", "text": text }),
                UserPart::Image { mime, base64 } => json!({
                    "type": "image_url",
                    "image_url": { "url": format!("data:{mime};base64,{base64}") }
                }),
            })
            .collect()
    }

    fn body(&self, system: Option<String>, content: &[Value], response_format: Value) -> Value {
        let mut messages = Vec::new();
        if let Some(system) = system {
            messages.push(json!({ "role": "system", "content": system }));
        }
        messages.push(json!({ "role": "user", "content": content }));
        json!({
            "model": self.name,
            "messages": messages,
            "response_format": response_format,
        })
    }

    async fn send(&self, body: &Value) -> Result<Reply, OpenAiError> {
        let url = format!("{}/chat/completions", self.base_url);
        let mut request = self.client.post(&url).json(body);
        if !self.api_key.is_empty() {
            request = request.bearer_auth(&self.api_key);
        }
        let response = request.send().await?;

        if !response.status().is_success() {
            let Rejection {
                status,
                message,
                limit,
            } = rejection(response, &url).await;
            tracing::error!(status, %message, model = %self.name, "openai-compatible request rejected");
            return Err(OpenAiError::Api {
                status,
                message,
                limit,
            });
        }

        let reply: Value = response.json().await?;
        let count = |path: &str| reply.pointer(path).and_then(Value::as_u64);
        Ok(Reply {
            text: reply
                .pointer("/choices/0/message/content")
                .and_then(Value::as_str)
                .map(str::to_owned),
            unfinished: reply
                .pointer("/choices/0/finish_reason")
                .and_then(Value::as_str)
                .filter(|r| matches!(*r, "length" | "content_filter"))
                .map(str::to_owned),
            usage: Usage {
                input_tokens: count("/usage/prompt_tokens"),
                output_tokens: count("/usage/completion_tokens"),
                thought_tokens: count("/usage/completion_tokens_details/reasoning_tokens"),
            },
        })
    }
}

/// The API root, which `/chat/completions` is appended to. A URL copied with
/// the endpoint already on it (`…/v1/chat/completions`, as Ollama's docs show
/// it) is cut back to the root instead of calling the endpoint twice.
fn normalize_base_url(base_url: &str) -> String {
    let url = base_url.trim().trim_end_matches('/');
    url.strip_suffix("/chat/completions")
        .unwrap_or(url)
        .to_string()
}

fn schema_text(schema: &Value) -> String {
    serde_json::to_string(schema).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_base_url_with_the_endpoint_on_it_points_at_the_api_root() {
        for url in [
            "http://127.0.0.1:11434/v1",
            "http://127.0.0.1:11434/v1/",
            "http://127.0.0.1:11434/v1/chat/completions",
            " http://127.0.0.1:11434/v1/chat/completions/ ",
        ] {
            assert_eq!(normalize_base_url(url), "http://127.0.0.1:11434/v1");
        }
    }
}
