//! Which models exist and which do each task, as the database holds them
//! (migration v30), with the receipt reading settings. The server writes them
//! (`maia::ai_setup`); Nix only seeds the models. API keys stay in the
//! secrets file, by model id.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::config::Task;

/// A model the server can call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRow {
    pub id: String,
    /// `gemini`, `openai` (any compatible server) or `openrouter`.
    pub provider: String,
    /// The provider's model name, e.g. `gemma4:e2b`.
    pub model: String,
    pub base_url: Option<String>,
    pub vision: bool,
    pub max_concurrent: Option<usize>,
    pub requests_per_minute: Option<u32>,
    pub enabled: bool,
    /// `nix` when seeded from the config, `user` when added from Settings.
    pub origin: String,
}

impl ModelRow {
    /// The spec the `ai` crate builds a model from, with its key. `None` for
    /// an unknown provider.
    pub fn spec(&self, api_key: &str) -> Option<ai::ModelSpec> {
        Some(ai::ModelSpec {
            id: self.id.clone(),
            provider: ai::Provider::parse(&self.provider)?,
            base_url: self.base_url.clone().filter(|u| !u.trim().is_empty()),
            model: self.model.clone(),
            api_key: api_key.trim().to_string(),
            vision: self.vision,
            max_concurrent: self.max_concurrent,
            requests_per_minute: self.requests_per_minute,
        })
    }
}

/// One way a task can be done, tried in its pipeline's order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Route {
    /// The model that fills the schema.
    pub model_id: String,
    /// A model that first transcribes the picture to text, for a two-step
    /// route. `None`: one model reads the picture (or the text) itself.
    pub ocr_model_id: Option<String>,
    /// In a two-step route, whether the second model also gets the picture.
    #[serde(default = "yes")]
    pub with_picture: bool,
}

fn yes() -> bool {
    true
}

/// Everything about models the database holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Setup {
    /// Every model, by id.
    pub models: Vec<ModelRow>,
    /// Each task's routes, in order. A task without routes has no entry.
    pub routes: BTreeMap<&'static str, Vec<Route>>,
    /// Whether and when a receipt is read again with better models.
    pub reading: ReceiptReading,
}

impl Setup {
    /// The ids of the one-model routes of [task], in order. Two-step routes
    /// are not run yet and are left out.
    pub fn single_model_ids(&self, task: Task) -> Vec<String> {
        self.routes
            .get(task.key())
            .into_iter()
            .flatten()
            .filter(|r| r.ocr_model_id.is_none())
            .map(|r| r.model_id.clone())
            .collect()
    }

    /// The enabled models as specs, keys from [keys] (model id → key).
    pub fn specs(&self, keys: &BTreeMap<String, String>) -> Vec<ai::ModelSpec> {
        self.models
            .iter()
            .filter(|m| m.enabled)
            .filter_map(|m| {
                let spec = m.spec(keys.get(&m.id).map(String::as_str).unwrap_or_default());
                if spec.is_none() {
                    tracing::warn!(id = %m.id, provider = %m.provider, "unknown model provider; skipped");
                }
                spec
            })
            .collect()
    }

    /// The tasks [id] has a route in, as their keys.
    pub fn tasks_of(&self, id: &str) -> Vec<&'static str> {
        self.routes
            .iter()
            .filter(|(_, routes)| {
                routes
                    .iter()
                    .any(|r| r.model_id == id || r.ocr_model_id.as_deref() == Some(id))
            })
            .map(|(task, _)| *task)
            .collect()
    }
}

/// Reads the models and every task's routes.
pub fn load(conn: &Connection) -> rusqlite::Result<Setup> {
    let mut stmt = conn.prepare(
        "SELECT id, provider, model, base_url, vision, max_concurrent, requests_per_minute,
                enabled, origin
           FROM ai_models ORDER BY id",
    )?;
    let models = stmt
        .query_map([], |r| {
            Ok(ModelRow {
                id: r.get(0)?,
                provider: r.get(1)?,
                model: r.get(2)?,
                base_url: r.get(3)?,
                vision: r.get(4)?,
                max_concurrent: r.get::<_, Option<i64>>(5)?.map(|n| n.max(1) as usize),
                requests_per_minute: r.get::<_, Option<i64>>(6)?.map(|n| n.max(1) as u32),
                enabled: r.get(7)?,
                origin: r.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut stmt = conn.prepare(
        "SELECT task, model_id, ocr_model_id, with_picture FROM ai_routes ORDER BY task, position",
    )?;
    let mut routes: BTreeMap<&'static str, Vec<Route>> = BTreeMap::new();
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            Route {
                model_id: r.get(1)?,
                ocr_model_id: r.get(2)?,
                with_picture: r.get(3)?,
            },
        ))
    })?;
    for row in rows {
        let (task, route) = row?;
        match Task::parse(&task) {
            Some(task) => routes.entry(task.key()).or_default().push(route),
            None => tracing::warn!(%task, "a route for an unknown task; skipped"),
        }
    }
    let reading = receipt_reading(conn)?;
    Ok(Setup {
        models,
        routes,
        reading,
    })
}

/// A value of `ai_settings`.
pub fn setting(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT value FROM ai_settings WHERE key = ?1", [key], |r| {
        r.get(0)
    })
    .optional()
}

/// Whether a receipt reading that misses too much is read again with the
/// `receipt_ocr_better` pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Escalate {
    /// At once, by the reading job.
    Auto,
    /// Only when the user asks, from the receipt page.
    Button,
    Off,
}

impl Escalate {
    pub fn as_str(self) -> &'static str {
        match self {
            Escalate::Auto => "auto",
            Escalate::Button => "button",
            Escalate::Off => "off",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(Escalate::Auto),
            "button" => Some(Escalate::Button),
            "off" => Some(Escalate::Off),
            _ => None,
        }
    }
}

/// `ai_settings` keys of [ReceiptReading].
pub const ESCALATE_KEY: &str = "receipt_escalate";
pub const MIN_MISSING_KEY: &str = "receipt_min_missing";
/// The most [ReceiptReading::min_missing] can be.
pub const MAX_MIN_MISSING: u32 = 50;

/// What happens after a receipt is read: whether it is read again, and how
/// much a reading may miss first. Set in Settings › Models & pipelines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReceiptReading {
    pub escalate: Escalate,
    /// Missing optional fields and failed checks that make a reading
    /// incomplete (1 to [MAX_MIN_MISSING]). A missing key field always does.
    pub min_missing: u32,
}

impl Default for ReceiptReading {
    fn default() -> Self {
        Self {
            escalate: Escalate::Auto,
            min_missing: 3,
        }
    }
}

/// The receipt reading settings, the defaults for any not set.
pub fn receipt_reading(conn: &Connection) -> rusqlite::Result<ReceiptReading> {
    let d = ReceiptReading::default();
    Ok(ReceiptReading {
        escalate: setting(conn, ESCALATE_KEY)?
            .and_then(|v| Escalate::parse(&v))
            .unwrap_or(d.escalate),
        min_missing: setting(conn, MIN_MISSING_KEY)?
            .and_then(|v| v.parse().ok())
            .filter(|n| (1..=MAX_MIN_MISSING).contains(n))
            .unwrap_or(d.min_missing),
    })
}

/// The groups of fields a merge takes from one model each (field trust).
pub const FIELD_GROUPS: [&str; 5] = ["shop", "date", "totals", "vat", "lines"];

/// [task]'s field trust: for each group, the models in the order they are
/// trusted. A group nobody set is left out.
pub fn trust(conn: &Connection, task: Task) -> rusqlite::Result<BTreeMap<String, Vec<String>>> {
    let mut stmt = conn.prepare(
        "SELECT field_group, model_id FROM ai_field_trust WHERE task = ?1
          ORDER BY field_group, position",
    )?;
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in stmt.query_map([task.key()], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))? {
        let (group, model) = row?;
        out.entry(group).or_default().push(model);
    }
    Ok(out)
}
