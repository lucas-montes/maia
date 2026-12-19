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
    /// Calls a day to this model, on top of its service's limit; `None`: only
    /// the service's. Counts only for a cloud model.
    pub calls_per_day: Option<u32>,
    pub enabled: bool,
    /// `nix` when seeded from the config, `user` when added from Settings.
    pub origin: String,
}

impl ModelRow {
    /// The URL it is called at; `None` for an unknown provider.
    pub fn base_url(&self) -> Option<String> {
        let provider = ai::Provider::parse(&self.provider)?;
        Some(
            self.base_url
                .clone()
                .filter(|u| !u.trim().is_empty())
                .unwrap_or_else(|| provider.default_base_url().to_string()),
        )
    }

    /// The host its daily calls are counted by, and whether it is local
    /// (never counted). `None` for an unknown provider.
    pub fn service(&self) -> Option<(String, bool)> {
        let url = self.base_url()?;
        Some((ai::health::host(&url), ai::health::is_local(&url)))
    }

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
    /// How much a receipt reading may miss.
    pub reading: ReceiptReading,
    /// When an idle local model is unloaded.
    pub local: LocalModels,
    /// The strategies documents are read with.
    pub strategies: Vec<Strategy>,
    /// Which strategy reads each new document.
    pub automatic: Automatic,
    /// Scheduled reading.
    pub schedule: Schedule,
    /// Each cloud service's calls a day where set (`ai_service_limits`):
    /// `None` is no limit; a service not listed has
    /// [`ai::DEFAULT_SERVICE_CALLS`].
    pub services: BTreeMap<String, Option<u32>>,
}

impl Setup {
    /// The day's cloud limits: each service's, and the models' own.
    pub fn limits(&self) -> ai::Limits {
        ai::Limits {
            services: self.services.clone(),
            models: self
                .models
                .iter()
                .filter_map(|m| Some((m.id.clone(), m.calls_per_day?)))
                .collect(),
            ..ai::Limits::default()
        }
    }

    /// The cloud services of the models, each with its models' ids, by host.
    pub fn cloud_services(&self) -> BTreeMap<String, Vec<String>> {
        let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for m in &self.models {
            if let Some((service, false)) = m.service() {
                out.entry(service).or_default().push(m.id.clone());
            }
        }
        out
    }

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

    pub fn strategy(&self, id: &str) -> Option<&Strategy> {
        self.strategies.iter().find(|s| s.id == id)
    }

    /// The strategy that reads each new document of [kind].
    pub fn automatic(&self, kind: ReadKind) -> Option<&Strategy> {
        self.automatic.of(kind).and_then(|id| self.strategy(id))
    }

    /// The names of the strategies with a step that uses model [id].
    pub fn strategies_of(&self, id: &str) -> Vec<String> {
        self.strategies
            .iter()
            .filter(|s| {
                s.steps
                    .iter()
                    .any(|r| r.model_id == id || r.ocr_model_id.as_deref() == Some(id))
            })
            .map(|s| s.name.clone())
            .collect()
    }

    /// The tasks [id] does, as their keys: a route of a pipeline, or a step of
    /// a strategy (receipts are `receipt_ocr`, statements
    /// `statement_extraction`).
    pub fn tasks_of(&self, id: &str) -> Vec<&'static str> {
        let uses = |r: &Route| r.model_id == id || r.ocr_model_id.as_deref() == Some(id);
        let mut tasks: Vec<&'static str> = self
            .routes
            .iter()
            .filter(|(_, routes)| routes.iter().any(uses))
            .map(|(task, _)| *task)
            .collect();
        for s in self.strategies.iter().filter(|s| s.steps.iter().any(uses)) {
            let task = match s.kind {
                ReadKind::Receipt => Task::ReceiptOcr.key(),
                ReadKind::Statement => Task::StatementExtraction.key(),
            };
            if !tasks.contains(&task) {
                tasks.push(task);
            }
        }
        tasks
    }
}

/// Reads the models and every task's routes.
pub fn load(conn: &Connection) -> rusqlite::Result<Setup> {
    let mut stmt = conn.prepare(
        "SELECT id, provider, model, base_url, vision, max_concurrent, requests_per_minute,
                enabled, origin, calls_per_day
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
                calls_per_day: r.get::<_, Option<i64>>(9)?.map(|n| n.max(0) as u32),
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
    let local = local_models(conn)?;
    let strategies = strategies(conn)?;
    let automatic = Automatic {
        receipt: setting(conn, RECEIPT_STRATEGY_KEY)?
            .filter(|id| strategies.iter().any(|s| &s.id == id)),
        statement: setting(conn, STATEMENT_STRATEGY_KEY)?
            .filter(|id| strategies.iter().any(|s| &s.id == id)),
    };
    let schedule = schedule(conn, &strategies)?;
    let services = service_limits(conn)?;
    Ok(Setup {
        services,
        models,
        routes,
        reading,
        local,
        strategies,
        automatic,
        schedule,
    })
}

/// What a strategy reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReadKind {
    /// A receipt's picture: every model must read pictures.
    Receipt,
    /// A statement PDF's text.
    Statement,
}

impl ReadKind {
    pub const ALL: [ReadKind; 2] = [ReadKind::Receipt, ReadKind::Statement];

    pub fn as_str(self) -> &'static str {
        match self {
            ReadKind::Receipt => "receipt",
            ReadKind::Statement => "statement",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == value)
    }

    /// Whether its models read pictures.
    pub fn vision(self) -> bool {
        self == ReadKind::Receipt
    }
}

/// How a strategy runs its steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Logic {
    /// In order; the first usable answer wins.
    First,
    /// Every step reads; every answer is kept, the best becomes current.
    Every,
    /// In order, until the current reading passes its checks (a receipt that
    /// does not miss too much, a statement that adds up).
    UntilComplete,
}

impl Logic {
    pub const ALL: [Logic; 3] = [Logic::First, Logic::Every, Logic::UntilComplete];

    /// Its spelling in the database.
    pub fn as_str(self) -> &'static str {
        match self {
            Logic::First => "first",
            Logic::Every => "every",
            Logic::UntilComplete => "until_complete",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.as_str() == value)
    }
}

/// A named, ordered list of steps (routes) with the logic that runs them,
/// chosen when a document is read (AI ›
/// Strategies).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Strategy {
    pub id: String,
    pub kind: ReadKind,
    pub name: String,
    pub logic: Logic,
    pub steps: Vec<Route>,
}

impl Strategy {
    /// A fingerprint of what it does (logic and steps, not its name): a
    /// document the scheduled reading read with it is read with it again
    /// only once this changes. FNV-1a, so it is stable across builds.
    pub fn fingerprint(&self) -> String {
        let mut text = String::from(self.logic.as_str());
        for step in &self.steps {
            text.push('|');
            text.push_str(step.ocr_model_id.as_deref().unwrap_or(""));
            text.push('>');
            text.push_str(&step.model_id);
            text.push(if step.with_picture { '+' } else { '-' });
        }
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in text.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        format!("{hash:016x}")
    }
}

/// The strategy that reads each new document of a kind, by id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Automatic {
    pub receipt: Option<String>,
    pub statement: Option<String>,
}

impl Automatic {
    pub fn of(&self, kind: ReadKind) -> Option<&str> {
        match kind {
            ReadKind::Receipt => self.receipt.as_deref(),
            ReadKind::Statement => self.statement.as_deref(),
        }
    }
}

/// `ai_settings` keys of [Automatic].
pub const RECEIPT_STRATEGY_KEY: &str = "receipt_strategy";
pub const STATEMENT_STRATEGY_KEY: &str = "statement_strategy";

/// Every strategy, by kind and position, with its steps.
pub fn strategies(conn: &Connection) -> rusqlite::Result<Vec<Strategy>> {
    let mut stmt = conn
        .prepare("SELECT id, kind, name, logic FROM ai_strategies ORDER BY kind, position, name")?;
    let heads = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut steps = conn.prepare(
        "SELECT model_id, ocr_model_id, with_picture FROM ai_strategy_steps
          WHERE strategy_id = ?1 ORDER BY position",
    )?;
    let mut out = Vec::new();
    for (id, kind, name, logic) in heads {
        let (Some(kind), Some(logic)) = (ReadKind::parse(&kind), Logic::parse(&logic)) else {
            tracing::warn!(%id, %kind, %logic, "a strategy of an unknown kind or logic; skipped");
            continue;
        };
        let routes = steps
            .query_map([&id], |r| {
                Ok(Route {
                    model_id: r.get(0)?,
                    ocr_model_id: r.get(1)?,
                    with_picture: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        out.push(Strategy {
            id,
            kind,
            name,
            logic,
            steps: routes,
        });
    }
    Ok(out)
}

/// A value of `ai_settings`.
pub fn setting(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT value FROM ai_settings WHERE key = ?1", [key], |r| {
        r.get(0)
    })
    .optional()
}

/// `ai_settings` key of [ReceiptReading::min_missing].
pub const MIN_MISSING_KEY: &str = "receipt_min_missing";
/// The most [ReceiptReading::min_missing] can be.
pub const MAX_MIN_MISSING: u32 = 50;

/// How much a receipt reading may miss before it needs the user, and before
/// an until-complete strategy reads on. Set in AI › Strategies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReceiptReading {
    /// Missing optional fields and failed checks that make a reading
    /// incomplete (1 to [MAX_MIN_MISSING]). A missing key field always does.
    pub min_missing: u32,
}

impl Default for ReceiptReading {
    fn default() -> Self {
        Self { min_missing: 3 }
    }
}

/// The receipt reading settings, the defaults for any not set.
pub fn receipt_reading(conn: &Connection) -> rusqlite::Result<ReceiptReading> {
    let d = ReceiptReading::default();
    Ok(ReceiptReading {
        min_missing: setting(conn, MIN_MISSING_KEY)?
            .and_then(|v| v.parse().ok())
            .filter(|n| (1..=MAX_MIN_MISSING).contains(n))
            .unwrap_or(d.min_missing),
    })
}

/// `ai_settings` key of [LocalModels::unload_after_secs].
pub const UNLOAD_AFTER_KEY: &str = "local_unload_after_secs";
/// The longest [LocalModels::unload_after_secs] can be: an hour.
pub const MAX_UNLOAD_AFTER_SECS: u32 = 3600;

/// How the server treats models on a local server (Ollama). Set in AI ›
/// Models.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalModels {
    /// Seconds a local model sits idle, no call waiting or running, before it
    /// is unloaded from the server's memory (0 to [MAX_UNLOAD_AFTER_SECS]);
    /// 0 never unloads it.
    pub unload_after_secs: u32,
}

impl Default for LocalModels {
    fn default() -> Self {
        Self {
            unload_after_secs: 5,
        }
    }
}

/// The local model settings, the defaults for any not set.
pub fn local_models(conn: &Connection) -> rusqlite::Result<LocalModels> {
    let d = LocalModels::default();
    Ok(LocalModels {
        unload_after_secs: setting(conn, UNLOAD_AFTER_KEY)?
            .and_then(|v| v.parse().ok())
            .filter(|n| *n <= MAX_UNLOAD_AFTER_SECS)
            .unwrap_or(d.unload_after_secs),
    })
}

/// `ai_settings` keys of [Schedule].
pub const RECEIPT_SCHEDULED_KEY: &str = "receipt_scheduled_strategy";
pub const STATEMENT_SCHEDULED_KEY: &str = "statement_scheduled_strategy";
pub const SCHEDULE_START_KEY: &str = "schedule_window_start";
pub const SCHEDULE_END_KEY: &str = "schedule_window_end";
pub const SCHEDULE_MAX_TRIES_KEY: &str = "schedule_max_tries";
/// The most [Schedule::max_tries] can be.
pub const MAX_TRIES: u32 = 20;

/// Scheduled reading: in a daily window, documents that failed, need review
/// or were never read are read again with a strategy chosen per kind.
/// Set in AI › Scheduled reading. context/receipts/reading.md#scheduled-reading.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Schedule {
    /// The strategy that reads receipts in the window; `None` reads none.
    pub receipt: Option<String>,
    /// The strategy that reads statement PDFs in the window; `None` reads none.
    pub statement: Option<String>,
    /// When the window opens and closes, `HH:MM` local time. It may cross
    /// midnight; the same time for both is the whole day.
    pub start: String,
    pub end: String,
    /// Scheduled reads of a document that keeps failing, per strategy, until
    /// the strategy's steps change (1 to [MAX_TRIES]).
    pub max_tries: u32,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            receipt: None,
            statement: None,
            start: "02:00".into(),
            end: "06:00".into(),
            max_tries: 3,
        }
    }
}

impl Schedule {
    pub fn strategy(&self, kind: ReadKind) -> Option<&str> {
        match kind {
            ReadKind::Receipt => self.receipt.as_deref(),
            ReadKind::Statement => self.statement.as_deref(),
        }
    }

    /// Whether [minute] of the day (0 to 1439) is inside the window.
    pub fn open_at(&self, minute: u32) -> bool {
        let (Some(start), Some(end)) = (minutes(&self.start), minutes(&self.end)) else {
            return false;
        };
        match start.cmp(&end) {
            std::cmp::Ordering::Equal => true,
            std::cmp::Ordering::Less => (start..end).contains(&minute),
            std::cmp::Ordering::Greater => minute >= start || minute < end,
        }
    }
}

/// `HH:MM` as minutes of the day; `None` when it is not a time.
pub fn minutes(time: &str) -> Option<u32> {
    let (h, m) = time.trim().split_once(':')?;
    if h.is_empty() || h.len() > 2 || m.len() != 2 {
        return None;
    }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// The schedule as stored, the defaults for any not set; a strategy that is
/// gone, or of the other kind, reads as none.
pub fn schedule(conn: &Connection, strategies: &[Strategy]) -> rusqlite::Result<Schedule> {
    let d = Schedule::default();
    let strategy = |key: &str, kind: ReadKind| -> rusqlite::Result<Option<String>> {
        Ok(setting(conn, key)?
            .filter(|id| strategies.iter().any(|s| &s.id == id && s.kind == kind)))
    };
    let time = |key: &str, default: String| -> rusqlite::Result<String> {
        Ok(setting(conn, key)?
            .filter(|t| minutes(t).is_some())
            .unwrap_or(default))
    };
    Ok(Schedule {
        receipt: strategy(RECEIPT_SCHEDULED_KEY, ReadKind::Receipt)?,
        statement: strategy(STATEMENT_SCHEDULED_KEY, ReadKind::Statement)?,
        start: time(SCHEDULE_START_KEY, d.start)?,
        end: time(SCHEDULE_END_KEY, d.end)?,
        max_tries: setting(conn, SCHEDULE_MAX_TRIES_KEY)?
            .and_then(|v| v.parse().ok())
            .filter(|n| (1..=MAX_TRIES).contains(n))
            .unwrap_or(d.max_tries),
    })
}

/// Each cloud service's limit as set (`ai_service_limits`, v38).
pub fn service_limits(conn: &Connection) -> rusqlite::Result<BTreeMap<String, Option<u32>>> {
    let mut stmt = conn.prepare("SELECT service, calls_per_day FROM ai_service_limits")?;
    stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<i64>>(1)?.map(|n| n.max(0) as u32),
        ))
    })?
    .collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    fn window(start: &str, end: &str) -> Schedule {
        Schedule {
            start: start.into(),
            end: end.into(),
            ..Schedule::default()
        }
    }

    #[test]
    fn a_time_is_hours_and_minutes() {
        assert_eq!(minutes("02:00"), Some(120));
        assert_eq!(minutes("2:05"), Some(125));
        assert_eq!(minutes("23:59"), Some(1439));
        for bad in ["24:00", "12:60", "12", "1:5", "", "ab:cd", "123:00"] {
            assert_eq!(minutes(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_window_may_cross_midnight_and_the_same_times_are_the_whole_day() {
        let night = window("02:00", "06:00");
        assert!(!night.open_at(119));
        assert!(night.open_at(120));
        assert!(night.open_at(359));
        assert!(!night.open_at(360));

        let late = window("23:00", "01:30");
        assert!(late.open_at(23 * 60));
        assert!(late.open_at(0));
        assert!(late.open_at(89));
        assert!(!late.open_at(90));
        assert!(!late.open_at(12 * 60));

        assert!(window("04:00", "04:00").open_at(0));
        assert!(!window("x", "04:00").open_at(0));
    }

    #[test]
    fn a_fingerprint_changes_with_the_steps_not_the_name() {
        let step = |m: &str| Route {
            model_id: m.into(),
            ocr_model_id: None,
            with_picture: true,
        };
        let a = Strategy {
            id: "1".into(),
            kind: ReadKind::Receipt,
            name: "A".into(),
            logic: Logic::First,
            steps: vec![step("x"), step("y")],
        };
        let renamed = Strategy {
            name: "B".into(),
            ..a.clone()
        };
        let reordered = Strategy {
            steps: vec![step("y"), step("x")],
            ..a.clone()
        };
        let other_logic = Strategy {
            logic: Logic::Every,
            ..a.clone()
        };
        assert_eq!(a.fingerprint(), renamed.fingerprint());
        assert_ne!(a.fingerprint(), reordered.fingerprint());
        assert_ne!(a.fingerprint(), other_logic.fingerprint());
    }
}
