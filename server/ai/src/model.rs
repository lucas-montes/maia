use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose};
use serde::de::DeserializeOwned;

use crate::http::Limit;
use crate::reply::{Failure, Reply, Usage};
use crate::{google, openai, schema};

pub trait StructuredOutput {
    fn to_schema() -> serde_json::Value;
}

#[derive(Debug)]
pub enum ModelError {
    ReqwestError(reqwest::Error),
    SerdeError(serde_json::Error),
    Io(std::io::Error),
    /// The model API rejected the request (bad key, quota, malformed request).
    /// Carries the provider's own error message so the cause is legible.
    Api { status: u16, message: String, limit: Option<Limit> },
}

impl std::fmt::Display for ModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ModelError::ReqwestError(e) => write!(f, "{e}"),
            ModelError::SerdeError(e) => write!(f, "{e}"),
            ModelError::Io(e) => write!(f, "{e}"),
            ModelError::Api { status, message, .. } => write!(f, "{status}: {message}"),
        }
    }
}

impl std::error::Error for ModelError {}

impl ModelError {
    fn failure(&self) -> Failure {
        match self {
            ModelError::Api { limit: Some(Limit::Busy(_)), .. } => Failure::RateLimited,
            ModelError::Api { limit: Some(Limit::Exhausted), .. } => Failure::QuotaExhausted,
            ModelError::Api { .. } => Failure::Api,
            ModelError::ReqwestError(e) if e.is_timeout() => Failure::Timeout,
            _ => Failure::Network,
        }
    }

    fn limit(&self) -> Option<Limit> {
        match self {
            ModelError::Api { limit, .. } => *limit,
            _ => None,
        }
    }
}

impl From<reqwest::Error> for ModelError {
    fn from(err: reqwest::Error) -> Self {
        ModelError::ReqwestError(err)
    }
}

impl From<google::GeminiError> for ModelError {
    fn from(err: google::GeminiError) -> Self {
        match err {
            google::GeminiError::Http(e) => ModelError::ReqwestError(e),
            google::GeminiError::Api { status, message, limit } => ModelError::Api { status, message, limit },
        }
    }
}

impl From<openai::OpenAiError> for ModelError {
    fn from(err: openai::OpenAiError) -> Self {
        match err {
            openai::OpenAiError::Http(e) => ModelError::ReqwestError(e),
            openai::OpenAiError::Api { status, message, limit } => ModelError::Api { status, message, limit },
        }
    }
}

impl From<serde_json::Error> for ModelError {
    fn from(err: serde_json::Error) -> Self {
        ModelError::SerdeError(err)
    }
}

impl From<std::io::Error> for ModelError {
    fn from(err: std::io::Error) -> Self {
        ModelError::Io(err)
    }
}

pub trait Llm {}

/// Vision-language model able to read structured data out of an image.
pub trait Vllm {
    /// Extracts structured JSON from the image at [image_path].
    ///
    /// Thin wrapper over [`Vllm::extract_image_bytes`] for callers that only
    /// have a path. Prefer the bytes variant when the image is already in
    /// memory — it avoids a redundant read.
    fn extract_image<T: DeserializeOwned + StructuredOutput>(
        &self,
        image_path: &Path,
    ) -> impl std::future::Future<Output = Result<Option<T>, ModelError>> + Send;

    /// Extracts structured JSON from raw [bytes], labelled with [mime].
    fn extract_image_bytes<T: DeserializeOwned + StructuredOutput>(
        &self,
        bytes: Vec<u8>,
        mime: &str,
    ) -> impl std::future::Future<Output = Result<Option<T>, ModelError>> + Send;
}

pub trait Mllm: Llm + Vllm {}

/// Who serves a model, which decides the wire protocol and the default URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    /// Google's Interactions API (`POST /v1beta/interactions`).
    Gemini,
    /// `POST /chat/completions`: OpenAI, Ollama, llama.cpp, vLLM.
    OpenAi,
    /// OpenRouter: the same protocol as [`Provider::OpenAi`] at its own URL.
    OpenRouter,
}

impl Provider {
    /// Parses the config spelling. Unknown values are `None` rather than a
    /// guess, so a typo surfaces instead of silently talking the wrong protocol.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "gemini" | "google" => Some(Provider::Gemini),
            "openai" | "openai-compatible" => Some(Provider::OpenAi),
            "openrouter" => Some(Provider::OpenRouter),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Provider::Gemini => "gemini",
            Provider::OpenAi => "openai",
            Provider::OpenRouter => "openrouter",
        }
    }

    pub fn default_base_url(self) -> &'static str {
        match self {
            Provider::Gemini => google::DEFAULT_BASE_URL,
            Provider::OpenAi => openai::DEFAULT_BASE_URL,
            Provider::OpenRouter => openai::OPENROUTER_BASE_URL,
        }
    }
}

/// Everything needed to build a [`Model`]: one saved entry from the config.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelSpec {
    /// The name the config and the task lists refer to it by, e.g. `gemini-flash`.
    pub id: String,
    pub provider: Provider,
    /// `None` uses the provider's public endpoint.
    pub base_url: Option<String>,
    /// The provider's model id, e.g. `gemini-2.5-flash` or `qwen2.5vl:7b`.
    pub model: String,
    /// Empty for endpoints that need none (a local Ollama).
    pub api_key: String,
    /// Whether it can read images; only these may serve OCR.
    pub vision: bool,
}

/// Which saved model produced a result, as recorded beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelRef {
    pub id: String,
    pub name: String,
}

impl std::fmt::Display for ModelRef {
    /// `gemini-flash (gemini-2.5-flash)`: the config id, which is what a
    /// person picks in Settings, then the provider's id, which is what
    /// actually answered.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.id, self.name)
    }
}

#[derive(Debug, Clone)]
enum Backend {
    Gemini(google::Model),
    OpenAi(openai::Model),
}

#[derive(Debug, Clone)]
pub struct Model {
    id: String,
    provider: Provider,
    backend: Backend,
    /// Until when a chain leaves it for last, after it reported a limit that
    /// a short wait does not lift. Shared by clones.
    resting_until: Arc<Mutex<Option<Instant>>>,
}

/// Default MIME for [`Vllm::extract_image`], which takes only a path.
const DEFAULT_IMAGE_MIME: &str = "image/jpeg";

/// What a vision model is told beside the image.
pub const RECEIPT_INSTRUCTION: &str =
    "Extract all receipt information from this image. Return as structured JSON matching the schema.";

impl Vllm for Model {
    async fn extract_image<T: DeserializeOwned + StructuredOutput>(
        &self,
        image_path: &Path,
    ) -> Result<Option<T>, ModelError> {
        tracing::info!(?image_path, "Handling receipt file");
        let bytes = tokio::fs::read(image_path).await.map_err(ModelError::Io)?;
        self.extract_image_bytes(bytes, DEFAULT_IMAGE_MIME).await
    }

    async fn extract_image_bytes<T: DeserializeOwned + StructuredOutput>(
        &self,
        bytes: Vec<u8>,
        mime: &str,
    ) -> Result<Option<T>, ModelError> {
        Ok(self.ask_image(&bytes, mime, T::to_schema()).await?.decode().ok())
    }
}

impl Model {
    /// A Gemini model on the public endpoint with the default model id.
    pub fn new(api_key: String) -> Self {
        Self::with_model(api_key, google::DEFAULT_MODEL.to_string())
    }

    /// A Gemini model bound to a specific model id, e.g. `gemini-2.5-flash`.
    pub fn with_model(api_key: String, name: String) -> Self {
        Self::with_base_url(api_key, name, google::DEFAULT_BASE_URL.to_string())
    }

    /// A Gemini model with the base URL overridden, which is what tests point
    /// at a local mock.
    pub fn with_base_url(api_key: String, name: String, base_url: String) -> Self {
        Self {
            id: name.clone(),
            provider: Provider::Gemini,
            backend: Backend::Gemini(google::Model::with_base_url(api_key, name, base_url)),
            resting_until: Default::default(),
        }
    }

    pub fn from_spec(spec: &ModelSpec) -> Self {
        let base_url = spec
            .base_url
            .clone()
            .filter(|url| !url.trim().is_empty())
            .unwrap_or_else(|| spec.provider.default_base_url().to_string());
        let backend = match spec.provider {
            Provider::Gemini => Backend::Gemini(google::Model::with_base_url(
                spec.api_key.clone(),
                spec.model.clone(),
                base_url,
            )),
            Provider::OpenAi | Provider::OpenRouter => Backend::OpenAi(openai::Model::new(
                spec.api_key.clone(),
                spec.model.clone(),
                base_url,
            )),
        };
        Self { id: spec.id.clone(), provider: spec.provider, backend, resting_until: Default::default() }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// The provider's model id.
    pub fn name(&self) -> &str {
        match &self.backend {
            Backend::Gemini(model) => model.name(),
            Backend::OpenAi(model) => model.name(),
        }
    }

    fn is_resting(&self) -> bool {
        self.resting_until.lock().unwrap().is_some_and(|until| until > Instant::now())
    }

    fn rest(&self, time: Duration) {
        tracing::warn!(model = %self.reference(), seconds = time.as_secs(), "model reached its limit; left for last");
        *self.resting_until.lock().unwrap() = Some(Instant::now() + time);
    }

    pub fn reference(&self) -> ModelRef {
        ModelRef { id: self.id.clone(), name: self.name().to_string() }
    }

    /// Asks a text question and reads the answer as JSON matching [schema]
    /// (Gemini's `responseSchema` dialect; converted for other providers).
    /// [system] says what the model is for; [prompt] carries the data. `None`
    /// when the model returns no content or content that is not JSON.
    pub async fn generate_json(
        &self,
        system: String,
        prompt: String,
        schema: serde_json::Value,
    ) -> Result<Option<serde_json::Value>, ModelError> {
        Ok(self.ask_text(system, prompt, schema).await?.decode().ok())
    }

    async fn ask_text(
        &self,
        system: String,
        prompt: String,
        schema: serde_json::Value,
    ) -> Result<Reply, ModelError> {
        Ok(match &self.backend {
            Backend::Gemini(model) => {
                model.ask(Some(system), vec![google::Content::Text { text: prompt }], schema).await?
            }
            Backend::OpenAi(model) => {
                model
                    .ask(Some(system), vec![openai::UserPart::Text(prompt)], schema::to_json_schema(&schema))
                    .await?
            }
        })
    }

    async fn ask_image(
        &self,
        bytes: &[u8],
        mime: &str,
        schema: serde_json::Value,
    ) -> Result<Reply, ModelError> {
        tracing::info!(model = %self.reference(), mime, bytes = bytes.len(), "Extracting image content");
        let base64 = general_purpose::STANDARD.encode(bytes);
        let instruction = RECEIPT_INSTRUCTION.to_string();
        let mime = mime.to_string();
        Ok(match &self.backend {
            Backend::Gemini(model) => {
                let input = vec![
                    google::Content::Text { text: instruction },
                    google::Content::Image { data: base64, mime_type: mime },
                ];
                model.ask(None, input, schema).await?
            }
            Backend::OpenAi(model) => {
                let parts =
                    vec![openai::UserPart::Text(instruction), openai::UserPart::Image { mime, base64 }];
                model.ask(None, parts, schema::to_json_schema(&schema)).await?
            }
        })
    }
}

/// What one call to a model cost and returned, kept whether or not the answer
/// was usable.
#[derive(Debug, Clone)]
pub struct Call {
    pub provider: Provider,
    /// The model's text, untouched. `None` when the request itself failed.
    pub raw_text: Option<String>,
    pub duration: Duration,
    pub usage: Usage,
}

/// One model that was tried and did not produce an answer.
#[derive(Debug, Clone)]
pub struct Attempt {
    pub model: ModelRef,
    pub failure: Failure,
    pub error: String,
    pub call: Call,
}

/// A result together with the model that produced it, and the ones that were
/// tried first and failed.
#[derive(Debug, Clone)]
pub struct Generated<T> {
    pub value: T,
    pub model: ModelRef,
    pub call: Call,
    pub attempts: Vec<Attempt>,
}

#[derive(Debug)]
pub enum ChainError {
    /// No model is assigned to the task.
    Empty,
    /// Every model was tried; each attempt says why it failed.
    AllFailed(Vec<Attempt>),
}

impl std::fmt::Display for ChainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChainError::Empty => write!(f, "no model is assigned to this task"),
            ChainError::AllFailed(attempts) => {
                write!(f, "every model failed: ")?;
                for (i, attempt) in attempts.iter().enumerate() {
                    if i > 0 {
                        write!(f, "; ")?;
                    }
                    write!(f, "{}: {}", attempt.model, attempt.error)?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for ChainError {}

/// The longest limit an image waits out.
const MAX_WAIT: Duration = Duration::from_secs(60);
/// How long to wait when the provider does not say.
const DEFAULT_WAIT: Duration = Duration::from_secs(15);
/// How long a used-up model is left for last. Quotas reset at times providers
/// do not report, so it is asked again now and then.
const REST: Duration = Duration::from_secs(60 * 60);

/// An ordered fallback list for one task.
///
/// Each model is tried in turn until one returns a usable answer. Every kind
/// of failure moves on — a rejected key, a quota, a timeout, a 5xx, or an
/// answer that is empty or does not fit the schema — because each of those is
/// specific to the model that gave it, and the next one may well succeed.
///
/// Limits get two exceptions. Reading an image waits out a short one and asks
/// the same model once more, since nobody is watching and the next model may
/// read worse. And a model whose quota is used up goes to the end of the list
/// for a while: still there if every other model fails, but no longer asked
/// first each time.
#[derive(Debug, Clone, Default)]
pub struct ModelChain {
    models: Vec<Model>,
}

impl ModelChain {
    pub fn new(models: Vec<Model>) -> Self {
        Self { models }
    }

    pub fn is_empty(&self) -> bool {
        self.models.is_empty()
    }

    pub fn models(&self) -> &[Model] {
        &self.models
    }

    pub async fn extract_image_bytes<T: DeserializeOwned + StructuredOutput>(
        &self,
        bytes: Vec<u8>,
        mime: &str,
    ) -> Result<Generated<T>, ChainError> {
        let bytes = &bytes;
        self.run(MAX_WAIT, |model| model.ask_image(bytes, mime, T::to_schema())).await
    }

    pub async fn generate_json(
        &self,
        system: &str,
        prompt: &str,
        schema: &serde_json::Value,
    ) -> Result<Generated<serde_json::Value>, ChainError> {
        // Someone may be waiting for this one: fall back rather than wait.
        self.run(Duration::ZERO, |model| {
            model.ask_text(system.to_string(), prompt.to_string(), schema.clone())
        })
        .await
    }

    async fn run<'a, T, F, Fut>(&'a self, max_wait: Duration, ask: F) -> Result<Generated<T>, ChainError>
    where
        T: DeserializeOwned,
        F: Fn(&'a Model) -> Fut,
        Fut: std::future::Future<Output = Result<Reply, ModelError>>,
    {
        if self.models.is_empty() {
            return Err(ChainError::Empty);
        }
        let (resting, ready): (Vec<&Model>, Vec<&Model>) = self.models.iter().partition(|m| m.is_resting());
        let mut queue: VecDeque<&Model> = ready.into_iter().chain(resting).collect();
        let mut attempts = Vec::new();
        let mut waited = false;
        while let Some(model) = queue.pop_front() {
            let started = Instant::now();
            let replied = ask(model).await;
            let mut call = Call {
                provider: model.provider,
                raw_text: None,
                duration: started.elapsed(),
                usage: Usage::default(),
            };
            let mut limit = None;
            let (failure, error) = match replied {
                Ok(reply) => {
                    let decoded = reply.decode();
                    call.usage = reply.usage;
                    call.raw_text = reply.text;
                    match decoded {
                        Ok(value) => {
                            return Ok(Generated { value, model: model.reference(), call, attempts });
                        }
                        Err((failure, why)) => {
                            (failure, format!("the model gave no usable answer: {why}"))
                        }
                    }
                }
                Err(e) => {
                    limit = e.limit();
                    (e.failure(), e.to_string())
                }
            };
            tracing::warn!(model = %model.reference(), %error, "model failed");
            attempts.push(Attempt { model: model.reference(), failure, error, call });

            let retried = std::mem::take(&mut waited);
            match limit {
                Some(Limit::Exhausted) => model.rest(REST),
                Some(Limit::Busy(Some(wait))) if wait > MAX_WAIT => model.rest(wait.min(REST)),
                Some(Limit::Busy(wait)) if !retried => {
                    let wait = wait.unwrap_or(DEFAULT_WAIT);
                    if wait <= max_wait {
                        tracing::info!(model = %model.reference(), seconds = wait.as_secs_f64(), "waiting out a rate limit");
                        tokio::time::sleep(wait).await;
                        queue.push_front(model);
                        waited = true;
                    }
                }
                _ => {}
            }
        }
        Err(ChainError::AllFailed(attempts))
    }
}
