use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose};
use serde::de::DeserializeOwned;

use crate::budget::{Budget, Spent};
use crate::health::{self, Availability, HealthRecord, HealthStore, RateWindow, Verdict};
use crate::http::Limit;
use crate::reply::{Failure, Reply, Usage};
use crate::{google, openai, schema};

pub trait StructuredOutput {
    fn to_schema() -> serde_json::Value;

    /// What a vision model is told beside the image. A type that knows what
    /// it is reading says so here.
    fn instruction() -> &'static str {
        IMAGE_INSTRUCTION
    }
}

#[derive(Debug)]
pub enum ModelError {
    ReqwestError(reqwest::Error),
    SerdeError(serde_json::Error),
    Io(std::io::Error),
    /// The model API rejected the request (bad key, quota, malformed request).
    /// Carries the provider's own error message so the cause is legible.
    Api {
        status: u16,
        message: String,
        limit: Option<Limit>,
    },
    /// The day's calls to its cloud service, or to the model itself, are used
    /// up ([`Budget`]): the call was not made.
    Budget(Spent),
}

/// How a refusal for the day's cloud budget starts, so a reading that failed
/// for it can be told apart.
pub const BUDGET_USED: &str = "daily cloud budget used up";

impl std::fmt::Display for ModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ModelError::ReqwestError(e) => write!(f, "{e}"),
            ModelError::SerdeError(e) => write!(f, "{e}"),
            ModelError::Io(e) => write!(f, "{e}"),
            ModelError::Api {
                status, message, ..
            } => write!(f, "{status}: {message}"),
            ModelError::Budget(spent) => {
                write!(f, "{BUDGET_USED} ({spent}): asked again tomorrow")
            }
        }
    }
}

impl std::error::Error for ModelError {}

impl ModelError {
    fn failure(&self) -> Failure {
        match self {
            ModelError::Api {
                limit: Some(Limit::Busy(_)),
                ..
            } => Failure::RateLimited,
            ModelError::Api {
                limit: Some(Limit::Exhausted),
                ..
            } => Failure::QuotaExhausted,
            ModelError::Api { .. } => Failure::Api,
            ModelError::Budget(_) => Failure::BudgetUsed,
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

    fn status(&self) -> Option<u16> {
        match self {
            ModelError::Api { status, .. } => Some(*status),
            ModelError::ReqwestError(e) => e.status().map(|s| s.as_u16()),
            _ => None,
        }
    }

    /// An error that happened here, not at the provider: it says nothing
    /// about the model's health.
    fn is_local(&self) -> bool {
        matches!(
            self,
            ModelError::Io(_) | ModelError::SerdeError(_) | ModelError::Budget(_)
        )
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
            google::GeminiError::Api {
                status,
                message,
                limit,
            } => ModelError::Api {
                status,
                message,
                limit,
            },
        }
    }
}

impl From<openai::OpenAiError> for ModelError {
    fn from(err: openai::OpenAiError) -> Self {
        match err {
            openai::OpenAiError::Http(e) => ModelError::ReqwestError(e),
            openai::OpenAiError::Api {
                status,
                message,
                limit,
            } => ModelError::Api {
                status,
                message,
                limit,
            },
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
    /// Calls it takes at once, across every task. `None`: 1 for an endpoint
    /// on this machine or the local network, 4 otherwise.
    pub max_concurrent: Option<usize>,
    /// Calls it may start in any 60 seconds. `None`: no limit.
    pub requests_per_minute: Option<u32>,
}

impl ModelSpec {
    /// The URL calls go to.
    pub fn effective_base_url(&self) -> String {
        self.base_url
            .clone()
            .filter(|url| !url.trim().is_empty())
            .unwrap_or_else(|| self.provider.default_base_url().to_string())
    }

    pub fn effective_max_concurrent(&self) -> usize {
        self.max_concurrent
            .unwrap_or(if health::is_local(&self.effective_base_url()) {
                1
            } else {
                4
            })
            .max(1)
    }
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
    vision: bool,
    /// Its health and its call limits. Shared by clones, so every chain built
    /// from one [`ModelSet`] sees the same state and the same limits.
    shared: Arc<Shared>,
    /// One call at a time to the server this model is on, shared by every
    /// model there: set for a local server (Ollama on this machine or the
    /// network), so two models are never asked at once and loaded side by
    /// side in its memory. `None` for a remote provider.
    host: Option<Arc<tokio::sync::Semaphore>>,
    /// On this machine or the local network: never counted against a budget.
    local: bool,
    /// The host it is called at, which its day's calls are counted by.
    service: String,
    /// The day's cloud calls, for a model that is not local; `None` counts
    /// nothing.
    budget: Option<Arc<Budget>>,
}

/// What every clone of a model shares.
struct Shared {
    health: Mutex<HealthRecord>,
    key_hash: String,
    max_concurrent: usize,
    permits: tokio::sync::Semaphore,
    requests_per_minute: Option<u32>,
    rate: Option<RateWindow>,
    store: Option<Arc<dyn HealthStore>>,
    /// Set for a model on a local server: it is let go from that server's
    /// memory once nobody waits for it or asks it.
    unload: Option<Unload>,
}

/// How long a local model sits idle, no call waiting or running, before it is
/// unloaded: long enough for one receipt's next step to ask it again.
const UNLOAD_AFTER: Duration = Duration::from_secs(5);
/// [Unload::after_ms] that never unloads.
const NEVER: u64 = u64::MAX;

/// Unloading a local model once a batch of calls to it is over, as Ollama
/// does on `POST /api/generate {"model": …, "keep_alive": 0}`. A server
/// without that endpoint answers 404, which is only logged.
struct Unload {
    /// `scheme://host:port/api/generate`.
    url: String,
    /// The provider's model id.
    name: String,
    /// Calls waiting for a slot or running.
    wanted: AtomicUsize,
    /// Bumped by every call, so an idle timer that a new call overtook does
    /// nothing.
    calls: AtomicU64,
    /// The idle pause; [NEVER] keeps the model loaded.
    after_ms: AtomicU64,
    client: reqwest::Client,
}

impl Unload {
    fn for_spec(spec: &ModelSpec) -> Option<Self> {
        let base_url = spec.effective_base_url();
        (spec.provider == Provider::OpenAi && health::is_local(&base_url)).then(|| Self {
            url: format!("{}/api/generate", origin(&base_url)),
            name: spec.model.clone(),
            wanted: AtomicUsize::new(0),
            calls: AtomicU64::new(0),
            after_ms: AtomicU64::new(UNLOAD_AFTER.as_millis() as u64),
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .build()
                .unwrap_or_default(),
        })
    }
}

/// One call that waits for a model or asks it; when the last one ends, the
/// model's idle timer starts.
struct Wanting {
    shared: Arc<Shared>,
}

impl Wanting {
    fn new(shared: &Arc<Shared>) -> Option<Self> {
        let unload = shared.unload.as_ref()?;
        unload.calls.fetch_add(1, Ordering::SeqCst);
        unload.wanted.fetch_add(1, Ordering::SeqCst);
        Some(Self {
            shared: shared.clone(),
        })
    }
}

impl Drop for Wanting {
    fn drop(&mut self) {
        let Some(unload) = &self.shared.unload else {
            return;
        };
        if unload.wanted.fetch_sub(1, Ordering::SeqCst) != 1 {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let call = unload.calls.load(Ordering::SeqCst);
        let shared = self.shared.clone();
        runtime.spawn(async move { unload_when_idle(shared, call).await });
    }
}

/// Unloads the model unless a call came after [call]. It holds one of the
/// model's slots while it asks, so a new call waits for it instead of racing
/// it and losing its freshly loaded model.
async fn unload_when_idle(shared: Arc<Shared>, call: u64) {
    let Some(unload) = &shared.unload else {
        return;
    };
    let after_ms = unload.after_ms.load(Ordering::SeqCst);
    if after_ms == NEVER {
        return;
    }
    tokio::time::sleep(Duration::from_millis(after_ms)).await;
    let idle =
        || unload.wanted.load(Ordering::SeqCst) == 0 && unload.calls.load(Ordering::SeqCst) == call;
    if !idle() {
        return;
    }
    let Ok(_slot) = shared.permits.acquire().await else {
        return;
    };
    if !idle() {
        return;
    }
    let body = serde_json::json!({ "model": unload.name, "keep_alive": 0 });
    match unload.client.post(&unload.url).json(&body).send().await {
        Ok(response) if response.status().is_success() => {
            tracing::info!(model = %unload.name, "unloaded the idle local model");
        }
        Ok(response) => {
            tracing::debug!(model = %unload.name, status = %response.status(), "the local server did not unload the model");
        }
        Err(error) => {
            tracing::debug!(model = %unload.name, %error, "could not ask the local server to unload the model");
        }
    }
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared")
            .field("health", &self.health)
            .field("max_concurrent", &self.max_concurrent)
            .field("requests_per_minute", &self.requests_per_minute)
            .finish_non_exhaustive()
    }
}

impl Shared {
    fn new(
        id: &str,
        api_key: &str,
        max_concurrent: usize,
        requests_per_minute: Option<u32>,
    ) -> Self {
        Self {
            health: Mutex::new(HealthRecord::ok(id, health::now_ms())),
            key_hash: health::key_hash(api_key),
            max_concurrent,
            permits: tokio::sync::Semaphore::new(max_concurrent),
            requests_per_minute,
            rate: requests_per_minute.map(RateWindow::new),
            store: None,
            unload: None,
        }
    }
}

/// A model's health and load, for Settings.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    #[serde(flatten)]
    pub health: HealthRecord,
    /// The state as it applies now: a cool-down that ended reads `ok`.
    pub available: bool,
    pub in_flight: usize,
    pub max_concurrent: usize,
    pub requests_per_minute: Option<u32>,
}

/// A permit to call a model, given back when dropped.
struct Turn<'a> {
    _permit: tokio::sync::SemaphorePermit<'a>,
    _host: Option<tokio::sync::SemaphorePermit<'a>>,
    /// Dropped last, so the idle timer starts once the slots are free.
    _wanting: Option<Wanting>,
}

/// Default MIME for [`Vllm::extract_image`], which takes only a path.
const DEFAULT_IMAGE_MIME: &str = "image/jpeg";

/// What a vision model is told beside the image when the type says nothing.
pub const IMAGE_INSTRUCTION: &str =
    "Extract all information from this image. Return as structured JSON matching the schema.";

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
        Ok(self
            .ask_image(&bytes, mime, T::instruction(), T::to_schema())
            .await?
            .decode()
            .ok())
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
        let shared = Arc::new(Shared::new(&name, &api_key, 4, None));
        let service = health::host(&base_url);
        Self {
            id: name.clone(),
            provider: Provider::Gemini,
            backend: Backend::Gemini(google::Model::with_base_url(api_key, name, base_url)),
            vision: true,
            shared,
            host: None,
            local: false,
            service,
            budget: None,
        }
    }

    /// A model of its own: its health is not stored and its limits are not
    /// shared with any other. Chains that should share them are built from a
    /// [`ModelSet`].
    pub fn from_spec(spec: &ModelSpec) -> Self {
        Self::with_shared(spec, None, None)
    }

    fn with_shared(
        spec: &ModelSpec,
        store: Option<Arc<dyn HealthStore>>,
        saved: Option<HealthRecord>,
    ) -> Self {
        let base_url = spec.effective_base_url();
        let mut shared = Shared::new(
            &spec.id,
            &spec.api_key,
            spec.effective_max_concurrent(),
            spec.requests_per_minute,
        );
        if let Some(record) = saved {
            *shared
                .health
                .get_mut()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                health::restored(record, &shared.key_hash, health::now_ms());
        }
        shared.store = store;
        shared.unload = Unload::for_spec(spec);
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
        Self {
            id: spec.id.clone(),
            provider: spec.provider,
            backend,
            vision: spec.vision,
            shared: Arc::new(shared),
            host: None,
            local: health::is_local(&spec.effective_base_url()),
            service: health::host(&spec.effective_base_url()),
            budget: None,
        }
    }

    pub fn vision(&self) -> bool {
        self.vision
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

    /// On this machine or the local network, where calls cost nothing.
    pub fn local(&self) -> bool {
        self.local
    }

    /// The host it is called at: what its service's daily limit counts by.
    pub fn service(&self) -> &str {
        &self.service
    }

    /// Whether the day's budget still lets it be asked (always, when local).
    pub fn affordable(&self) -> bool {
        self.budget
            .as_ref()
            .is_none_or(|b| b.can_take(&self.id, &self.service))
    }

    /// Counts one call against the day's cloud budget, or refuses it.
    fn spend(&self) -> Result<(), ModelError> {
        match &self.budget {
            Some(budget) => budget
                .try_take(&self.id, &self.service)
                .map_err(ModelError::Budget),
            None => Ok(()),
        }
    }

    fn health(&self) -> std::sync::MutexGuard<'_, HealthRecord> {
        self.shared
            .health
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether it may be asked at [now], and until when it rests otherwise.
    pub fn availability(&self, now: i64) -> Availability {
        health::availability(&self.health(), now)
    }

    /// Its health and load right now.
    pub fn status(&self) -> ModelStatus {
        let health = self.health().clone();
        let available = health::availability(&health, health::now_ms()) == Availability::Ready;
        ModelStatus {
            health,
            available,
            in_flight: self.shared.max_concurrent - self.shared.permits.available_permits(),
            max_concurrent: self.shared.max_concurrent,
            requests_per_minute: self.shared.requests_per_minute,
        }
    }

    /// Forgets a cool-down or a refused key: the next chain asks it in turn.
    pub fn reset_health(&self) {
        self.set_health(HealthRecord::ok(&self.id, health::now_ms()));
    }

    fn set_health(&self, record: HealthRecord) {
        *self.health() = record.clone();
        if let Some(store) = &self.shared.store {
            store.save(&record);
        }
    }

    /// It answered: whatever cooled it down is over.
    fn reached(&self) {
        let fine = {
            let record = self.health();
            record.state == health::State::Ok && record.consecutive == 0
        };
        if !fine {
            tracing::info!(model = %self.reference(), "model answers again");
            self.reset_health();
        }
    }

    fn troubled(&self, trouble: health::Trouble, failure: Failure, error: &str) {
        let record = health::after_trouble(
            &self.health(),
            trouble,
            failure,
            error,
            &self.shared.key_hash,
            health::now_ms(),
        );
        tracing::warn!(
            model = %self.reference(),
            state = record.state.as_str(),
            until = ?record.cooling_until,
            "model cooled down"
        );
        self.set_health(record);
    }

    /// Waits for a free call slot, and for the per-minute limit.
    async fn turn(&self) -> Turn<'_> {
        let wanting = Wanting::new(&self.shared);
        // Only a closed semaphore fails, and nothing closes this one.
        let permit = self
            .shared
            .permits
            .acquire()
            .await
            .expect("model permits are never closed");
        // Then the server's own slot, which other models on it wait for too.
        let host = match &self.host {
            Some(host) => Some(host.acquire().await.expect("host permits are never closed")),
            None => None,
        };
        if let Some(rate) = &self.shared.rate {
            rate.take().await;
        }
        Turn {
            _permit: permit,
            _host: host,
            _wanting: wanting,
        }
    }

    pub fn reference(&self) -> ModelRef {
        ModelRef {
            id: self.id.clone(),
            name: self.name().to_string(),
        }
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
        self.spend()?;
        Ok(match &self.backend {
            Backend::Gemini(model) => {
                model
                    .ask(
                        Some(system),
                        vec![google::Content::Text { text: prompt }],
                        schema,
                    )
                    .await?
            }
            Backend::OpenAi(model) => {
                model
                    .ask(
                        Some(system),
                        vec![openai::UserPart::Text(prompt)],
                        schema::to_json_schema(&schema),
                    )
                    .await?
            }
        })
    }

    async fn ask_image(
        &self,
        bytes: &[u8],
        mime: &str,
        instruction: &str,
        schema: serde_json::Value,
    ) -> Result<Reply, ModelError> {
        self.spend()?;
        tracing::info!(model = %self.reference(), mime, bytes = bytes.len(), "Extracting image content");
        let base64 = general_purpose::STANDARD.encode(bytes);
        let instruction = instruction.to_string();
        let mime = mime.to_string();
        Ok(match &self.backend {
            Backend::Gemini(model) => {
                let input = vec![
                    google::Content::Text { text: instruction },
                    google::Content::Image {
                        data: base64,
                        mime_type: mime,
                    },
                ];
                model.ask(None, input, schema).await?
            }
            Backend::OpenAi(model) => {
                let parts = vec![
                    openai::UserPart::Text(instruction),
                    openai::UserPart::Image { mime, base64 },
                ];
                model
                    .ask(None, parts, schema::to_json_schema(&schema))
                    .await?
            }
        })
    }
}

impl Model {
    /// The picture with [instruction], answered in plain text: no schema, no
    /// JSON mode, as an OCR model expects.
    async fn ask_image_plain(
        &self,
        bytes: &[u8],
        mime: &str,
        instruction: &str,
    ) -> Result<Reply, ModelError> {
        self.spend()?;
        tracing::info!(model = %self.reference(), mime, bytes = bytes.len(), "Transcribing an image");
        let base64 = general_purpose::STANDARD.encode(bytes);
        Ok(match &self.backend {
            Backend::Gemini(model) => {
                let input = vec![
                    google::Content::Text {
                        text: instruction.to_string(),
                    },
                    google::Content::Image {
                        data: base64,
                        mime_type: mime.to_string(),
                    },
                ];
                model.ask_plain(None, input).await?
            }
            Backend::OpenAi(model) => {
                let parts = vec![
                    openai::UserPart::Text(instruction.to_string()),
                    openai::UserPart::Image {
                        mime: mime.to_string(),
                        base64,
                    },
                ];
                model.ask_plain(None, parts).await?
            }
        })
    }

    /// Whether it is asked in its turn now: not cooling down, not disabled.
    pub fn ready(&self) -> bool {
        matches!(self.availability(health::now_ms()), Availability::Ready)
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

/// Where a chain is with one model, for a queue to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Waiting for one of the model's call slots.
    Waiting,
    /// The call is under way.
    Asking,
}

/// Told the model id and the stage each time a chain moves on.
pub type Observer<'a> = &'a (dyn Fn(&str, Stage) + Send + Sync);

/// An ordered fallback list for one task.
///
/// Each model is tried in turn until one returns a usable answer. Every kind
/// of failure moves on — a rejected key, a quota, a timeout, a 5xx, or an
/// answer that is empty or does not fit the schema — because each of those is
/// specific to the model that gave it, and the next one may well succeed.
///
/// A model that is cooling down (see [`crate::health`]) is skipped, and asked
/// only after every other model failed: the one that recovers soonest first,
/// a model with a refused key last.
///
/// Reading an image waits out a short rate limit and asks the same model once
/// more, since nobody is watching and the next model may read worse.
///
/// Each call holds one of the model's slots, and only while the request runs:
/// not while waiting out a limit, not while the next model is asked.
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
        self.extract_image_bytes_observed(bytes, mime, &|_, _| {})
            .await
    }

    /// [`ModelChain::extract_image_bytes`], telling [observer] which model it
    /// waits for or asks.
    pub async fn extract_image_bytes_observed<T: DeserializeOwned + StructuredOutput>(
        &self,
        bytes: Vec<u8>,
        mime: &str,
        observer: Observer<'_>,
    ) -> Result<Generated<T>, ChainError> {
        let bytes = &bytes;
        self.run(MAX_WAIT, observer, |model| {
            model.ask_image(bytes, mime, T::instruction(), T::to_schema())
        })
        .await
    }

    pub async fn generate_json(
        &self,
        system: &str,
        prompt: &str,
        schema: &serde_json::Value,
    ) -> Result<Generated<serde_json::Value>, ChainError> {
        // Someone may be waiting for this one: fall back rather than wait.
        self.run(Duration::ZERO, &|_, _| {}, |model| {
            model.ask_text(system.to_string(), prompt.to_string(), schema.clone())
        })
        .await
    }

    /// [`ModelChain::generate_json`] for work nobody waits on, such as reading
    /// a statement: a short rate limit is waited out and the same model asked
    /// once more, as when reading an image.
    pub async fn generate_json_waiting(
        &self,
        system: &str,
        prompt: &str,
        schema: &serde_json::Value,
    ) -> Result<Generated<serde_json::Value>, ChainError> {
        self.run(MAX_WAIT, &|_, _| {}, |model| {
            model.ask_text(system.to_string(), prompt.to_string(), schema.clone())
        })
        .await
    }

    /// The picture as plain text, line by line, with [instruction]: the first
    /// step of a two-step route, for a model made to transcribe (an OCR model)
    /// rather than to fill a schema.
    pub async fn transcribe_image_observed(
        &self,
        bytes: &[u8],
        mime: &str,
        instruction: &str,
        observer: Observer<'_>,
    ) -> Result<Generated<String>, ChainError> {
        self.run_reading(
            MAX_WAIT,
            observer,
            |model| model.ask_image_plain(bytes, mime, instruction),
            Reply::plain,
        )
        .await
    }

    /// Fills `T`'s schema from [text] another model read off the picture: the
    /// second step of a two-step route. With [picture] the model sees it too.
    pub async fn extract_from_text_observed<T: DeserializeOwned + StructuredOutput>(
        &self,
        text: &str,
        picture: Option<(&[u8], &str)>,
        observer: Observer<'_>,
    ) -> Result<Generated<T>, ChainError> {
        let transcript = format!(
            "The text below was read off the picture by an OCR model. It may have misread \
             characters or lost the layout; where the picture is given, trust the picture.\n\n{text}"
        );
        match picture {
            Some((bytes, mime)) => {
                let instruction = format!("{}\n\n{transcript}", T::instruction());
                let instruction = &instruction;
                self.run(MAX_WAIT, observer, |model| {
                    model.ask_image(bytes, mime, instruction, T::to_schema())
                })
                .await
            }
            None => {
                let transcript = &transcript;
                self.run(MAX_WAIT, observer, |model| {
                    model.ask_text(
                        T::instruction().to_string(),
                        transcript.clone(),
                        T::to_schema(),
                    )
                })
                .await
            }
        }
    }

    /// The models in the order they are asked now: those ready in list order,
    /// then those cooling down, soonest back first, then those disabled.
    fn order(&self) -> Vec<&Model> {
        let now = health::now_ms();
        let mut order: Vec<(Availability, usize, &Model)> = self
            .models
            .iter()
            .enumerate()
            .map(|(i, m)| (m.availability(now), i, m))
            .collect();
        order.sort_by_key(|(availability, i, _)| (*availability, *i));
        order.into_iter().map(|(_, _, m)| m).collect()
    }

    async fn run<'a, T, F, Fut>(
        &'a self,
        max_wait: Duration,
        observer: Observer<'_>,
        ask: F,
    ) -> Result<Generated<T>, ChainError>
    where
        T: DeserializeOwned,
        F: Fn(&'a Model) -> Fut,
        Fut: std::future::Future<Output = Result<Reply, ModelError>>,
    {
        self.run_reading(max_wait, observer, ask, Reply::decode::<T>)
            .await
    }

    /// [`ModelChain::run`], reading each answer with [read] (a JSON value or
    /// a plain transcript).
    async fn run_reading<'a, T, F, Fut, R>(
        &'a self,
        max_wait: Duration,
        observer: Observer<'_>,
        ask: F,
        read: R,
    ) -> Result<Generated<T>, ChainError>
    where
        F: Fn(&'a Model) -> Fut,
        Fut: std::future::Future<Output = Result<Reply, ModelError>>,
        R: Fn(&Reply) -> Result<T, (Failure, String)>,
    {
        if self.models.is_empty() {
            return Err(ChainError::Empty);
        }
        let mut queue: VecDeque<&Model> = self.order().into();
        let mut attempts = Vec::new();
        let mut waited = false;
        while let Some(model) = queue.pop_front() {
            observer(model.id(), Stage::Waiting);
            let turn = model.turn().await;
            observer(model.id(), Stage::Asking);
            let started = Instant::now();
            let replied = ask(model).await;
            drop(turn);
            let mut call = Call {
                provider: model.provider,
                raw_text: None,
                duration: started.elapsed(),
                usage: Usage::default(),
            };
            let mut limit = None;
            let (failure, error) = match replied {
                Ok(reply) => {
                    model.reached();
                    let decoded = read(&reply);
                    call.usage = reply.usage;
                    call.raw_text = reply.text;
                    match decoded {
                        Ok(value) => {
                            return Ok(Generated {
                                value,
                                model: model.reference(),
                                call,
                                attempts,
                            });
                        }
                        Err((failure, why)) => {
                            (failure, format!("the model gave no usable answer: {why}"))
                        }
                    }
                }
                Err(e) => {
                    limit = e.limit();
                    let failure = e.failure();
                    let error = e.to_string();
                    if !e.is_local() {
                        match health::verdict(failure, e.status(), limit, MAX_WAIT) {
                            Verdict::Reachable => model.reached(),
                            Verdict::Trouble(trouble) => model.troubled(trouble, failure, &error),
                            Verdict::Unknown => {}
                        }
                    }
                    (failure, error)
                }
            };
            tracing::warn!(model = %model.reference(), %error, "model failed");
            attempts.push(Attempt {
                model: model.reference(),
                failure,
                error,
                call,
            });

            let retried = std::mem::take(&mut waited);
            if let Some(Limit::Busy(wait)) = limit {
                let wait = wait.unwrap_or(DEFAULT_WAIT);
                if !retried && wait <= max_wait {
                    tracing::info!(model = %model.reference(), seconds = wait.as_secs_f64(), "waiting out a rate limit");
                    tokio::time::sleep(wait).await;
                    queue.push_front(model);
                    waited = true;
                }
            }
        }
        Err(ChainError::AllFailed(attempts))
    }
}

/// Every configured model, built once, so every task's chain shares one
/// health record and one set of call slots per model.
#[derive(Debug, Clone, Default)]
pub struct ModelSet {
    models: Vec<Model>,
}

/// The server a URL is on, `scheme://host:port` in lower case: models whose
/// URLs share it are one server.
fn origin(base_url: &str) -> String {
    let (scheme, rest) = base_url.split_once("://").unwrap_or(("http", base_url));
    let authority = rest.split('/').next().unwrap_or_default();
    format!(
        "{}://{}",
        scheme.to_ascii_lowercase(),
        authority.to_ascii_lowercase()
    )
}

/// Gives the models on one local server one set of slots between them: as
/// many calls at once as the most any of them takes (1 unless `maxConcurrent`
/// says more), so an Ollama with two models never runs both at once.
fn share_hosts(mut models: Vec<Model>, specs: &[ModelSpec]) -> Vec<Model> {
    let local: Vec<Option<String>> = specs
        .iter()
        .map(|spec| {
            let url = spec.effective_base_url();
            health::is_local(&url).then(|| origin(&url))
        })
        .collect();
    let mut hosts: Vec<(String, Arc<tokio::sync::Semaphore>)> = Vec::new();
    for (model, key) in models.iter_mut().zip(&local) {
        let Some(key) = key else { continue };
        let host = match hosts.iter().find(|(k, _)| k == key) {
            Some((_, host)) => host.clone(),
            None => {
                let most = specs
                    .iter()
                    .zip(&local)
                    .filter(|(_, k)| k.as_ref() == Some(key))
                    .map(|(spec, _)| spec.effective_max_concurrent())
                    .max()
                    .unwrap_or(1);
                let host = Arc::new(tokio::sync::Semaphore::new(most));
                hosts.push((key.clone(), host.clone()));
                host
            }
        };
        model.host = Some(host);
    }
    models
}

impl ModelSet {
    /// Models without a store: health is kept in memory only.
    pub fn new(specs: &[ModelSpec]) -> Self {
        Self {
            models: share_hosts(specs.iter().map(Model::from_spec).collect(), specs),
        }
    }

    /// Models whose health is restored from [saved] and kept in [store].
    pub fn with_store(
        specs: &[ModelSpec],
        store: Arc<dyn HealthStore>,
        saved: Vec<HealthRecord>,
    ) -> Self {
        let models = specs
            .iter()
            .map(|spec| {
                let record = saved.iter().find(|r| r.model_id == spec.id).cloned();
                Model::with_shared(spec, Some(store.clone()), record)
            })
            .collect();
        Self {
            models: share_hosts(models, specs),
        }
    }

    /// Counts every call of the models that are not local against [budget].
    pub fn with_budget(mut self, budget: Arc<Budget>) -> Self {
        for model in self.models.iter_mut().filter(|m| !m.local) {
            model.budget = Some(budget.clone());
        }
        self
    }

    /// How long a local model sits idle before it is unloaded (5 s unless
    /// set); `None` keeps it loaded. Applies to the timers that start next.
    pub fn unload_idle_after(&self, after: Option<Duration>) {
        let ms = after.map_or(NEVER, |d| d.as_millis().min(u128::from(NEVER - 1)) as u64);
        for model in &self.models {
            if let Some(unload) = &model.shared.unload {
                unload.after_ms.store(ms, Ordering::SeqCst);
            }
        }
    }

    pub fn get(&self, id: &str) -> Option<&Model> {
        self.models.iter().find(|m| m.id == id)
    }

    pub fn models(&self) -> &[Model] {
        &self.models
    }

    /// The chain for task [ids], skipping (and logging) an id with no model,
    /// and a model that cannot read images when [vision] is required.
    pub fn chain(&self, ids: &[String], vision: bool) -> ModelChain {
        let models = ids
            .iter()
            .filter_map(|id| {
                let Some(model) = self.get(id) else {
                    tracing::warn!(%id, "task names a model that is not configured; skipped");
                    return None;
                };
                if vision && !model.vision {
                    tracing::warn!(%id, "model is not vision-capable; skipped for OCR");
                    return None;
                }
                Some(model.clone())
            })
            .collect();
        ModelChain::new(models)
    }
}
