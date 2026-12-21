//! The models and pipelines the server runs, from the database
//! (`maia_read::ai_setup`), and their seeding from the config.
//!
//! Nix only seeds models: each one the config declares is added once, and an
//! edit made from Settings is never overwritten. The pipelines are seeded from
//! the config's `tasks` on the first start only (`pipelines_seeded` in
//! `ai_settings`), so a database that had none keeps working as before.
//!
//! What runs is an [`Ai`]: the models built once, with their health and call
//! slots, and each task's chain cut from them. A change in the database builds
//! a new one ([`crate::server::AppState::reload_ai`]); a reading under way keeps
//! the chain it started with.

use std::{collections::BTreeMap, sync::Arc};

use maia_read::{
    ai_setup::{self, Setup},
    config::{Config, Task},
};
use rusqlite::{Connection, params};
use serde::Deserialize;

use crate::db;

/// Adds each model the config declares that the database does not have. Which
/// tasks use them, and everything else about reading, is set in Settings.
pub fn seed(conn: &Connection, config: &Config, now: i64) -> anyhow::Result<()> {
    let tx = conn.unchecked_transaction()?;
    for m in &config.models {
        tx.execute(
            "INSERT OR IGNORE INTO ai_models
                (id, provider, model, base_url, vision, max_concurrent, requests_per_minute,
                 enabled, origin, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, 'nix', ?8, ?8)",
            params![
                m.id,
                m.provider.as_str(),
                m.model,
                m.base_url,
                m.vision,
                m.max_concurrent.map(|n| n as i64),
                m.requests_per_minute.map(i64::from),
                now
            ],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Every key the server knows: the secrets file's, and those of models a test
/// or a checkout built in code.
pub fn keys(config: &Config) -> BTreeMap<String, String> {
    let mut keys = config.model_keys.clone();
    for m in config.models.iter().filter(|m| !m.api_key.is_empty()) {
        keys.entry(m.id.clone())
            .or_insert_with(|| m.api_key.clone());
    }
    keys
}

/// The models and chains that run.
#[derive(Clone)]
pub struct Ai {
    pub setup: Setup,
    /// The enabled models, built once: every chain shares each model's health
    /// (cool-downs) and its call slots (`maxConcurrent`).
    pub models: ai::ModelSet,
    /// The day's calls to cloud models and their limit, shared by every
    /// build: a rebuild carries it over.
    pub budget: Arc<ai::Budget>,
    specs: Vec<ai::ModelSpec>,
    chains: BTreeMap<&'static str, Arc<ai::ModelChain>>,
}

impl Ai {
    /// Builds what [setup] says. The models of [previous] are kept when their
    /// specs did not change, so a pipeline edit keeps every model's slots and
    /// calls under way.
    pub fn build(
        setup: Setup,
        keys: &BTreeMap<String, String>,
        pool: &db::DbPool,
        previous: Option<&Ai>,
    ) -> Self {
        let specs = setup.specs(keys);
        let budget = previous
            .map(|p| p.budget.clone())
            .unwrap_or_else(|| crate::cloud_budget::new(pool));
        budget.set_limits(setup.limits());
        let models = match previous {
            Some(p) if p.specs == specs => p.models.clone(),
            _ => crate::model_health::model_set(&specs, pool).with_budget(budget.clone()),
        };
        models.unload_idle_after(match setup.local.unload_after_secs {
            0 => None,
            secs => Some(std::time::Duration::from_secs(secs.into())),
        });
        let chains = Task::ALL
            .into_iter()
            .filter_map(|task| {
                let chain = models.chain(&setup.single_model_ids(task), task.vision());
                (!chain.is_empty()).then(|| (task.key(), Arc::new(chain)))
            })
            .collect();
        Ai {
            setup,
            models,
            budget,
            specs,
            chains,
        }
    }

    /// Reads the database and builds it.
    pub fn load(
        pool: &db::DbPool,
        keys: &BTreeMap<String, String>,
        previous: Option<&Ai>,
    ) -> anyhow::Result<Self> {
        let setup = ai_setup::load(&*pool.get()?)?;
        Ok(Self::build(setup, keys, pool, previous))
    }

    /// [task]'s chain; `None` when no usable model is in its pipeline, and
    /// handlers answer `503` instead of calling a model.
    pub fn chain(&self, task: Task) -> Option<Arc<ai::ModelChain>> {
        self.chains.get(task.key()).cloned()
    }

    /// Whether [route] can run now: its models are enabled and built, and
    /// those that read the picture of a [vision] document can.
    pub fn runnable(&self, route: &ai_setup::Route, vision: bool) -> bool {
        let reads =
            |id: &str, picture: bool| self.models.get(id).is_some_and(|m| !picture || m.vision());
        match &route.ocr_model_id {
            None => reads(&route.model_id, vision),
            Some(ocr) => reads(ocr, true) && reads(&route.model_id, route.with_picture),
        }
    }

    /// Whether [strategy] has a step that can run.
    pub fn can_run(&self, strategy: &ai_setup::Strategy) -> bool {
        strategy
            .steps
            .iter()
            .any(|r| self.runnable(r, strategy.kind.vision()))
    }

    /// The strategy that reads new documents of [kind], when one is chosen
    /// and can run.
    pub fn automatic(&self, kind: ai_setup::ReadKind) -> Option<&ai_setup::Strategy> {
        self.setup.automatic(kind).filter(|s| self.can_run(s))
    }

    /// The steps of [strategy] still to run, with their positions, in the
    /// order they run: those already [done] and those that cannot run left
    /// out. In order for `every`; otherwise the steps whose models are ready
    /// first, then those cooling down, each in order.
    pub fn steps(
        &self,
        strategy: &ai_setup::Strategy,
        done: &[usize],
    ) -> Vec<(usize, ai_setup::Route)> {
        let vision = strategy.kind.vision();
        let todo = strategy
            .steps
            .iter()
            .cloned()
            .enumerate()
            .filter(|(i, r)| !done.contains(i) && self.runnable(r, vision));
        if strategy.logic == ai_setup::Logic::Every {
            return todo.collect();
        }
        let ready = |(_, r): &(usize, ai_setup::Route)| {
            std::iter::once(&r.model_id)
                .chain(&r.ocr_model_id)
                .all(|m| self.models.get(m).is_some_and(|m| m.ready()))
        };
        let (mut order, later): (Vec<_>, Vec<_>) = todo.partition(ready);
        order.extend(later);
        order
    }
}

/// A model that keeps a step from being asked now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resting {
    pub model_id: String,
    pub model: String,
    /// When it is asked again (epoch ms); `None` when its key was refused.
    pub until: Option<i64>,
}

/// A rest this short is waited out, so one lost connection does not make a
/// whole batch go by unread.
const SHORT_REST_MS: i64 = if cfg!(test) { 0 } else { 60_000 };

impl Ai {
    /// The model [route] has to wait for, the one that rests longest; `None`
    /// when the step can be asked now.
    pub fn resting(&self, route: &ai_setup::Route) -> Option<Resting> {
        let now = ai::health::now_ms();
        std::iter::once(&route.model_id)
            .chain(&route.ocr_model_id)
            .filter_map(|id| self.models.get(id))
            .filter_map(|m| {
                let until = match m.availability(now) {
                    ai::health::Availability::Ready => return None,
                    ai::health::Availability::Cooling(until) => Some(until),
                    ai::health::Availability::Disabled => None,
                };
                Some(Resting {
                    model_id: m.id().to_string(),
                    model: m.name().to_string(),
                    until,
                })
            })
            .max_by_key(|r| r.until.unwrap_or(i64::MAX))
    }

    /// [Ai::resting], after waiting out a short rest.
    pub async fn rested(&self, route: &ai_setup::Route) -> Option<Resting> {
        let resting = self.resting(route)?;
        let Some(until) = resting.until else {
            return Some(resting);
        };
        let wait = until - ai::health::now_ms();
        if wait > SHORT_REST_MS {
            return Some(resting);
        }
        tokio::time::sleep(std::time::Duration::from_millis(wait.max(0) as u64)).await;
        self.resting(route)
    }

    /// Whether every step of [strategy] has to wait longer than is waited out.
    pub fn all_resting(&self, strategy: &ai_setup::Strategy) -> bool {
        let steps = self.steps(strategy, &[]);
        let soon = ai::health::now_ms() + SHORT_REST_MS;
        !steps.is_empty()
            && steps.iter().all(|(_, route)| {
                self.resting(route)
                    .is_some_and(|r| r.until.is_none_or(|until| until > soon))
            })
    }
}

/// Whether a strategy stops after a step: `first` once a step answered,
/// `untilComplete` once the current reading passes, `every` never.
pub fn stops(logic: ai_setup::Logic, answered: bool, passes: bool) -> bool {
    match logic {
        ai_setup::Logic::First => answered,
        ai_setup::Logic::UntilComplete => passes,
        ai_setup::Logic::Every => false,
    }
}

// ---- Writes, from Settings (`handlers::ai_setup`) ----

/// Why a change was refused.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// `404`.
    NotFound(String),
    /// `409`: it would break something that exists.
    Conflict(String),
    /// `400`: the request itself is wrong.
    Invalid(String),
}

impl From<rusqlite::Error> for Refusal {
    fn from(e: rusqlite::Error) -> Self {
        Refusal::Invalid(format!("database: {e}"))
    }
}

/// A model as Settings sends it. On an update, `None` leaves a field as it is
/// (and `Some(None)` clears a nullable one).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelInput {
    pub id: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub base_url: Option<Option<String>>,
    pub vision: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub max_concurrent: Option<Option<u32>>,
    #[serde(default, deserialize_with = "present")]
    pub requests_per_minute: Option<Option<u32>>,
    #[serde(default, deserialize_with = "present")]
    pub calls_per_day: Option<Option<u32>>,
    pub enabled: Option<bool>,
}

/// A field that is there, even as `null`, is `Some`: `null` clears it.
fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Ok(Some(Option::deserialize(d)?))
}

/// A model id: letters, digits and `._:-`, not `merged` (the merged reading's).
fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    id != crate::receipt_readings::MERGED
        && chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && id.len() <= 64
        && chars.all(|c| c.is_ascii_alphanumeric() || "._:-".contains(c))
}

fn checked(row: &mut ai_setup::ModelRow) -> Result<(), Refusal> {
    let Some(provider) = ai::Provider::parse(&row.provider) else {
        return Err(Refusal::Invalid(format!(
            "unknown provider “{}”: gemini, openai or openrouter",
            row.provider
        )));
    };
    row.provider = provider.as_str().to_string();
    row.model = row.model.trim().to_string();
    if row.model.is_empty() {
        return Err(Refusal::Invalid("the model name is empty".into()));
    }
    row.base_url = row
        .base_url
        .take()
        .map(|u| u.trim().trim_end_matches('/').to_string())
        .filter(|u| !u.is_empty());
    if let Some(url) = &row.base_url
        && !(url.starts_with("http://") || url.starts_with("https://"))
    {
        return Err(Refusal::Invalid(format!(
            "“{url}” is not an http(s) address"
        )));
    }
    Ok(())
}

/// The pipelines a model is in, by task key.
fn routes_using(conn: &Connection, id: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT task FROM ai_routes WHERE model_id = ?1 OR ocr_model_id = ?1
         UNION
         SELECT DISTINCT 'strategy ' || s.name FROM ai_strategy_steps st
           JOIN ai_strategies s ON s.id = st.strategy_id
          WHERE st.model_id = ?1 OR st.ocr_model_id = ?1
         ORDER BY 1",
    )?;
    stmt.query_map([id], |r| r.get(0))?.collect()
}

/// The pipelines that need [id] to read pictures: a one-model route of a
/// reading task, the first step of a two-step route, or a second step that
/// gets the picture.
fn needs_vision(conn: &Connection, id: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT task FROM ai_routes
          WHERE ocr_model_id = ?1
             OR (model_id = ?1 AND ocr_model_id IS NOT NULL AND with_picture = 1)
         UNION
         SELECT DISTINCT 'strategy ' || s.name FROM ai_strategy_steps st
           JOIN ai_strategies s ON s.id = st.strategy_id
          WHERE st.ocr_model_id = ?1
             OR (st.model_id = ?1 AND st.ocr_model_id IS NOT NULL AND st.with_picture = 1)
             OR (st.model_id = ?1 AND st.ocr_model_id IS NULL AND s.kind = 'receipt')
         ORDER BY 1",
    )?;
    stmt.query_map([id], |r| r.get(0))?.collect()
}

/// Adds a model (`origin = user`).
pub fn add_model(conn: &Connection, input: ModelInput, now: i64) -> Result<String, Refusal> {
    let id = input.id.unwrap_or_default().trim().to_string();
    if !valid_id(&id) {
        return Err(Refusal::Invalid(format!(
            "“{id}” is not a model id: letters, digits and . _ : -, starting with a letter or digit"
        )));
    }
    let taken: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM ai_models WHERE id = ?1)",
        [&id],
        |r| r.get(0),
    )?;
    if taken {
        return Err(Refusal::Conflict(format!("there is already a model {id}")));
    }
    let mut row = ai_setup::ModelRow {
        id: id.clone(),
        provider: input.provider.unwrap_or_default(),
        model: input.model.unwrap_or_default(),
        base_url: input.base_url.flatten(),
        vision: input.vision.unwrap_or(false),
        max_concurrent: input.max_concurrent.flatten().map(|n| n.max(1) as usize),
        requests_per_minute: input.requests_per_minute.flatten().map(|n| n.max(1)),
        calls_per_day: input.calls_per_day.flatten(),
        enabled: input.enabled.unwrap_or(true),
        origin: "user".into(),
    };
    checked(&mut row)?;
    write_model(conn, &row, now, true)?;
    Ok(id)
}

/// Changes a model. Taking vision away from a model a pipeline needs to read
/// pictures is refused, naming the pipelines.
pub fn update_model(
    conn: &Connection,
    id: &str,
    input: ModelInput,
    now: i64,
) -> Result<(), Refusal> {
    let setup = ai_setup::load(conn)?;
    let Some(mut row) = setup.models.into_iter().find(|m| m.id == id) else {
        return Err(Refusal::NotFound(format!("no model {id}")));
    };
    if input.id.as_deref().is_some_and(|new| new != id) {
        return Err(Refusal::Invalid("a model's id cannot change".into()));
    }
    if let Some(v) = input.provider {
        row.provider = v;
    }
    if let Some(v) = input.model {
        row.model = v;
    }
    if let Some(v) = input.base_url {
        row.base_url = v;
    }
    if let Some(v) = input.vision {
        row.vision = v;
    }
    if let Some(v) = input.max_concurrent {
        row.max_concurrent = v.map(|n| n.max(1) as usize);
    }
    if let Some(v) = input.requests_per_minute {
        row.requests_per_minute = v.map(|n| n.max(1));
    }
    if let Some(v) = input.calls_per_day {
        row.calls_per_day = v;
    }
    if let Some(v) = input.enabled {
        row.enabled = v;
    }
    checked(&mut row)?;
    if !row.vision {
        let tasks = needs_vision(conn, id)?;
        if !tasks.is_empty() {
            return Err(Refusal::Conflict(format!(
                "{id} reads pictures in {}: take it out of them first",
                tasks.join(", ")
            )));
        }
    }
    write_model(conn, &row, now, false)?;
    Ok(())
}

fn write_model(
    conn: &Connection,
    m: &ai_setup::ModelRow,
    now: i64,
    new: bool,
) -> rusqlite::Result<()> {
    let sql = if new {
        "INSERT INTO ai_models
            (id, provider, model, base_url, vision, max_concurrent, requests_per_minute, enabled,
             origin, created_at, updated_at, calls_per_day)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, ?11)"
    } else {
        "UPDATE ai_models SET provider = ?2, model = ?3, base_url = ?4, vision = ?5,
                max_concurrent = ?6, requests_per_minute = ?7, enabled = ?8, updated_at = ?10,
                calls_per_day = ?11
          WHERE id = ?1 AND ?9 = ?9"
    };
    conn.execute(
        sql,
        params![
            m.id,
            m.provider,
            m.model,
            m.base_url,
            m.vision,
            m.max_concurrent.map(|n| n as i64),
            m.requests_per_minute.map(i64::from),
            m.enabled,
            m.origin,
            now,
            m.calls_per_day.map(i64::from)
        ],
    )?;
    Ok(())
}

/// Deletes a model no pipeline uses; one that is used is refused, naming the
/// pipelines. Its field trust goes with it.
pub fn delete_model(conn: &Connection, id: &str) -> Result<(), Refusal> {
    let used = routes_using(conn, id)?;
    if !used.is_empty() {
        return Err(Refusal::Conflict(format!(
            "{id} is in the pipelines {}: take it out of them first",
            used.join(", ")
        )));
    }
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM ai_field_trust WHERE model_id = ?1", [id])?;
    if tx.execute("DELETE FROM ai_models WHERE id = ?1", [id])? == 0 {
        return Err(Refusal::NotFound(format!("no model {id}")));
    }
    tx.commit()?;
    Ok(())
}

/// Replaces [task]'s routes: only matching has a pipeline; documents are read
/// by strategies. Each model must exist; text tasks have no picture, so no
/// two-step routes.
pub fn set_routes(
    conn: &Connection,
    task: Task,
    routes: &[ai_setup::Route],
) -> Result<(), Refusal> {
    if task != Task::ReceiptMatching {
        return Err(Refusal::Invalid(format!(
            "{} is done by strategies, not a pipeline",
            task.api_name()
        )));
    }
    check_routes(&ai_setup::load(conn)?, false, routes)?;
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM ai_routes WHERE task = ?1", [task.key()])?;
    for (i, r) in routes.iter().enumerate() {
        tx.execute(
            "INSERT INTO ai_routes (task, position, model_id, ocr_model_id, with_picture)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                task.key(),
                i as i64,
                r.model_id,
                r.ocr_model_id,
                r.with_picture
            ],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// A strategy as Settings sends it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StrategyInput {
    /// Only when adding one; it never changes.
    pub kind: Option<ai_setup::ReadKind>,
    pub name: String,
    pub logic: ai_setup::Logic,
    pub steps: Vec<ai_setup::Route>,
}

fn check_strategy(
    conn: &Connection,
    id: Option<&str>,
    kind: ai_setup::ReadKind,
    input: &StrategyInput,
) -> Result<String, Refusal> {
    let name = input.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(Refusal::Invalid(
            "a strategy's name is 1 to 60 characters".into(),
        ));
    }
    if input.steps.is_empty() {
        return Err(Refusal::Invalid("a strategy needs a step".into()));
    }
    let taken: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM ai_strategies WHERE kind = ?1 AND name = ?2 AND id IS NOT ?3)",
        params![kind.as_str(), name, id],
        |r| r.get(0),
    )?;
    if taken {
        return Err(Refusal::Conflict(format!(
            "there is already a strategy {name}"
        )));
    }
    check_routes(&ai_setup::load(conn)?, kind.vision(), &input.steps)?;
    Ok(name)
}

fn write_steps(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    steps: &[ai_setup::Route],
) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM ai_strategy_steps WHERE strategy_id = ?1", [id])?;
    for (i, r) in steps.iter().enumerate() {
        tx.execute(
            "INSERT INTO ai_strategy_steps (strategy_id, position, model_id, ocr_model_id, with_picture)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, i as i64, r.model_id, r.ocr_model_id, r.with_picture],
        )?;
    }
    Ok(())
}

/// Adds a strategy, last of its kind; the first of a kind reads new documents
/// of it.
pub fn add_strategy(conn: &Connection, input: StrategyInput, now: i64) -> Result<String, Refusal> {
    let kind = input
        .kind
        .ok_or_else(|| Refusal::Invalid("say what it reads: kind receipt or statement".into()))?;
    let name = check_strategy(conn, None, kind, &input)?;
    let id = uuid::Uuid::now_v7().to_string();
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO ai_strategies (id, kind, name, logic, position, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4,
                 (SELECT coalesce(max(position) + 1, 0) FROM ai_strategies WHERE kind = ?2), ?5, ?5)",
        params![id, kind.as_str(), name, input.logic.as_str(), now],
    )?;
    write_steps(&tx, &id, &input.steps)?;
    let key = automatic_key(kind);
    tx.execute(
        "INSERT OR IGNORE INTO ai_settings (key, value) VALUES (?1, ?2)",
        params![key, id],
    )?;
    tx.commit()?;
    Ok(id)
}

/// Changes a strategy's name, logic and steps. A read under way keeps the
/// steps it started with.
pub fn update_strategy(
    conn: &Connection,
    id: &str,
    input: StrategyInput,
    now: i64,
) -> Result<(), Refusal> {
    let kind = ai_setup::strategies(conn)?
        .into_iter()
        .find(|s| s.id == id)
        .map(|s| s.kind)
        .ok_or_else(|| Refusal::NotFound(format!("no strategy {id}")))?;
    if input.kind.is_some_and(|k| k != kind) {
        return Err(Refusal::Invalid("a strategy's kind does not change".into()));
    }
    let name = check_strategy(conn, Some(id), kind, &input)?;
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE ai_strategies SET name = ?2, logic = ?3, updated_at = ?4 WHERE id = ?1",
        params![id, name, input.logic.as_str(), now],
    )?;
    write_steps(&tx, id, &input.steps)?;
    tx.commit()?;
    Ok(())
}

/// Deletes a strategy. The one that reads new documents is refused: choose
/// another first.
pub fn delete_strategy(conn: &Connection, id: &str) -> Result<(), Refusal> {
    let setup = ai_setup::load(conn)?;
    let Some(strategy) = setup.strategy(id) else {
        return Err(Refusal::NotFound(format!("no strategy {id}")));
    };
    if setup.automatic.of(strategy.kind) == Some(id) {
        return Err(Refusal::Conflict(format!(
            "{} reads new {}s: choose another for that first",
            strategy.name,
            strategy.kind.as_str()
        )));
    }
    if setup.schedule.strategy(strategy.kind) == Some(id) {
        return Err(Refusal::Conflict(format!(
            "{} reads {}s in the scheduled window: choose another for that first",
            strategy.name,
            strategy.kind.as_str()
        )));
    }
    conn.execute("DELETE FROM ai_strategies WHERE id = ?1", [id])?;
    Ok(())
}

fn automatic_key(kind: ai_setup::ReadKind) -> &'static str {
    match kind {
        ai_setup::ReadKind::Receipt => ai_setup::RECEIPT_STRATEGY_KEY,
        ai_setup::ReadKind::Statement => ai_setup::STATEMENT_STRATEGY_KEY,
    }
}

/// Sets the strategy that reads new documents of each kind; `None` reads none
/// of them until one is chosen.
pub fn set_automatic(conn: &Connection, automatic: &ai_setup::Automatic) -> Result<(), Refusal> {
    let strategies = ai_setup::strategies(conn)?;
    let tx = conn.unchecked_transaction()?;
    for kind in ai_setup::ReadKind::ALL {
        let key = automatic_key(kind);
        match automatic.of(kind) {
            Some(id) => {
                if !strategies.iter().any(|s| s.id == id && s.kind == kind) {
                    return Err(Refusal::Invalid(format!(
                        "no {} strategy {id}",
                        kind.as_str()
                    )));
                }
                tx.execute(
                    "INSERT INTO ai_settings (key, value) VALUES (?1, ?2)
                     ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                    params![key, id],
                )?;
            }
            None => {
                tx.execute("DELETE FROM ai_settings WHERE key = ?1", [key])?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

/// Each model of [routes] must exist. Where pictures are read ([vision]), a
/// one-model route and the first step of a two-step route must read
/// pictures, and so must a second step that gets the picture. Text has no
/// picture, so no two-step routes.
fn check_routes(
    setup: &ai_setup::Setup,
    vision: bool,
    routes: &[ai_setup::Route],
) -> Result<(), Refusal> {
    let model = |id: &str| -> Result<&ai_setup::ModelRow, Refusal> {
        setup
            .models
            .iter()
            .find(|m| m.id == id)
            .ok_or_else(|| Refusal::Invalid(format!("no model {id}")))
    };
    for r in routes {
        match &r.ocr_model_id {
            None if vision => vision_of(&model, &r.model_id, "this reads pictures")?,
            None => {
                model(&r.model_id)?;
            }
            Some(_) if !vision => {
                return Err(Refusal::Invalid(
                    "only what reads pictures has two-step routes".into(),
                ));
            }
            Some(ocr) => {
                vision_of(&model, ocr, "the first step transcribes the picture")?;
                if r.with_picture {
                    vision_of(&model, &r.model_id, "the second step is sent the picture")?;
                } else {
                    model(&r.model_id)?;
                }
            }
        }
    }
    Ok(())
}

fn vision_of<'a>(
    model: &impl Fn(&str) -> Result<&'a ai_setup::ModelRow, Refusal>,
    id: &str,
    why: &str,
) -> Result<(), Refusal> {
    match model(id)?.vision {
        true => Ok(()),
        false => Err(Refusal::Invalid(format!(
            "{id} cannot read pictures, and {why}"
        ))),
    }
}

/// Replaces [task]'s field trust: for each group, the models in trusted order.
pub fn set_trust(
    conn: &Connection,
    task: Task,
    groups: &BTreeMap<String, Vec<String>>,
) -> Result<(), Refusal> {
    let setup = ai_setup::load(conn)?;
    for (group, ids) in groups {
        if !ai_setup::FIELD_GROUPS.contains(&group.as_str()) {
            return Err(Refusal::Invalid(format!(
                "unknown group “{group}”: {}",
                ai_setup::FIELD_GROUPS.join(", ")
            )));
        }
        for id in ids {
            if !setup.models.iter().any(|m| &m.id == id) {
                return Err(Refusal::Invalid(format!("no model {id}")));
            }
        }
    }
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM ai_field_trust WHERE task = ?1", [task.key()])?;
    for (group, ids) in groups {
        let mut seen: Vec<&String> = Vec::new();
        for id in ids {
            if seen.contains(&id) {
                continue;
            }
            tx.execute(
                "INSERT INTO ai_field_trust (task, field_group, position, model_id)
                 VALUES (?1, ?2, ?3, ?4)",
                params![task.key(), group, seen.len() as i64, id],
            )?;
            seen.push(id);
        }
    }
    tx.commit()?;
    Ok(())
}

/// Sets how much a receipt reading may miss.
pub fn set_receipt_reading(
    conn: &Connection,
    reading: ai_setup::ReceiptReading,
) -> Result<(), Refusal> {
    if !(1..=ai_setup::MAX_MIN_MISSING).contains(&reading.min_missing) {
        return Err(Refusal::Invalid(format!(
            "minMissing is 1 to {}",
            ai_setup::MAX_MIN_MISSING
        )));
    }
    conn.execute(
        "INSERT INTO ai_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![ai_setup::MIN_MISSING_KEY, reading.min_missing.to_string()],
    )?;
    Ok(())
}

/// Sets the scheduled reading: each strategy must be of its kind, the
/// window's times `HH:MM`, the tries 1 to [`ai_setup::MAX_TRIES`].
pub fn set_schedule(conn: &Connection, schedule: &ai_setup::Schedule) -> Result<(), Refusal> {
    let strategies = ai_setup::strategies(conn)?;
    for kind in ai_setup::ReadKind::ALL {
        if let Some(id) = schedule.strategy(kind)
            && !strategies.iter().any(|s| s.id == id && s.kind == kind)
        {
            return Err(Refusal::Invalid(format!(
                "no {} strategy {id}",
                kind.as_str()
            )));
        }
    }
    for (name, time) in [("start", &schedule.start), ("end", &schedule.end)] {
        if ai_setup::minutes(time).is_none() {
            return Err(Refusal::Invalid(format!(
                "the window's {name} “{time}” is not a time: HH:MM"
            )));
        }
    }
    if !(1..=ai_setup::MAX_TRIES).contains(&schedule.max_tries) {
        return Err(Refusal::Invalid(format!(
            "maxTries is 1 to {}",
            ai_setup::MAX_TRIES
        )));
    }
    let tx = conn.unchecked_transaction()?;
    let set = |key: &str, value: Option<String>| -> rusqlite::Result<()> {
        match value {
            Some(v) => tx.execute(
                "INSERT INTO ai_settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![key, v],
            ),
            None => tx.execute("DELETE FROM ai_settings WHERE key = ?1", [key]),
        }
        .map(|_| ())
    };
    set(ai_setup::RECEIPT_SCHEDULED_KEY, schedule.receipt.clone())?;
    set(
        ai_setup::STATEMENT_SCHEDULED_KEY,
        schedule.statement.clone(),
    )?;
    set(
        ai_setup::SCHEDULE_START_KEY,
        Some(schedule.start.trim().to_string()),
    )?;
    set(
        ai_setup::SCHEDULE_END_KEY,
        Some(schedule.end.trim().to_string()),
    )?;
    set(
        ai_setup::SCHEDULE_MAX_TRIES_KEY,
        Some(schedule.max_tries.to_string()),
    )?;
    tx.commit()?;
    Ok(())
}

/// Sets a cloud service's calls a day (`None`: no limit). [service] is a
/// host, as `ai::health::host` writes it.
pub fn set_service_limit(
    conn: &Connection,
    service: &str,
    calls_per_day: Option<u32>,
) -> Result<(), Refusal> {
    let service = service.trim().to_ascii_lowercase();
    if service.is_empty() || service.contains(['/', ' ']) {
        return Err(Refusal::Invalid(format!("“{service}” is not a host")));
    }
    conn.execute(
        "INSERT INTO ai_service_limits (service, calls_per_day) VALUES (?1, ?2)
         ON CONFLICT (service) DO UPDATE SET calls_per_day = excluded.calls_per_day",
        params![service, calls_per_day.map(i64::from)],
    )?;
    Ok(())
}

/// Sets how long an idle local model stays loaded.
pub fn set_local_models(conn: &Connection, local: ai_setup::LocalModels) -> Result<(), Refusal> {
    if local.unload_after_secs > ai_setup::MAX_UNLOAD_AFTER_SECS {
        return Err(Refusal::Invalid(format!(
            "unloadAfterSecs is 0 to {}",
            ai_setup::MAX_UNLOAD_AFTER_SECS
        )));
    }
    conn.execute(
        "INSERT INTO ai_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![
            ai_setup::UNLOAD_AFTER_KEY,
            local.unload_after_secs.to_string()
        ],
    )?;
    Ok(())
}

/// For tests: the config's models seeded, then [routes] (task key → model
/// ids, one-model routes in order) set as Settings would. A reading task
/// (`receipt_ocr`, `statement_extraction`, and their `_better` lists) becomes
/// strategies, as migration v35 makes them: the usual models first; with a
/// better list too, the usual then the better models until complete, which
/// reads new documents.
#[cfg(test)]
pub fn route_for_tests(conn: &Connection, config: &Config, routes: &[(&str, &[&str])]) {
    seed(conn, config, 0).unwrap();
    let steps = |ids: &[&str]| -> Vec<ai_setup::Route> {
        ids.iter()
            .map(|id| ai_setup::Route {
                model_id: id.to_string(),
                ocr_model_id: None,
                with_picture: true,
            })
            .collect()
    };
    let ids = |task: &str| {
        routes
            .iter()
            .find(|(t, _)| *t == task)
            .map(|(_, ids)| steps(ids))
    };
    for (kind, first, better) in [
        (
            ai_setup::ReadKind::Receipt,
            "receipt_ocr",
            "receipt_ocr_better",
        ),
        (
            ai_setup::ReadKind::Statement,
            "statement_extraction",
            "statement_extraction_better",
        ),
    ] {
        let add = |name: &str, logic, steps: Vec<ai_setup::Route>| {
            add_strategy(
                conn,
                StrategyInput {
                    kind: Some(kind),
                    name: name.into(),
                    logic,
                    steps,
                },
                0,
            )
            .unwrap()
        };
        let (first, better) = (ids(first), ids(better));
        if let Some(first) = first.clone() {
            add("Usual models", ai_setup::Logic::First, first);
        }
        if let Some(better) = better.clone() {
            add("Better models", ai_setup::Logic::First, better);
        }
        if let (Some(first), Some(better)) = (first, better) {
            let both = first.into_iter().chain(better).collect();
            let id = add(
                "Usual, then better models",
                ai_setup::Logic::UntilComplete,
                both,
            );
            let mut automatic = ai_setup::load(conn).unwrap().automatic;
            match kind {
                ai_setup::ReadKind::Receipt => automatic.receipt = Some(id),
                ai_setup::ReadKind::Statement => automatic.statement = Some(id),
            }
            set_automatic(conn, &automatic).unwrap();
        }
    }
    for (task, ids) in routes {
        if *task == Task::ReceiptMatching.key() || *task == Task::ReceiptMatching.api_name() {
            set_routes(conn, Task::ReceiptMatching, &steps(ids)).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(id: &str, vision: bool) -> ai::ModelSpec {
        ai::ModelSpec {
            id: id.into(),
            provider: ai::Provider::OpenAi,
            base_url: Some("http://127.0.0.1:1/v1".into()),
            model: format!("{id}-model"),
            api_key: String::new(),
            vision,
            max_concurrent: None,
            requests_per_minute: None,
        }
    }

    fn config() -> Config {
        let mut c = Config::new(":memory:".into(), "k".into());
        c.models = vec![spec("local", true), spec("text", false)];
        c
    }

    /// `first` stops at the first answer, `untilComplete` once the current
    /// reading passes, `every` never.
    #[test]
    fn each_logic_stops_when_it_should() {
        use ai_setup::Logic::*;
        for (logic, answered, passes, stop) in [
            (First, false, false, false),
            (First, true, false, true),
            (UntilComplete, true, false, false),
            (UntilComplete, true, true, true),
            (Every, true, true, false),
        ] {
            assert_eq!(
                stops(logic, answered, passes),
                stop,
                "{logic:?} {answered} {passes}"
            );
        }
    }

    /// The steps left run in list order, without those done; a receipt
    /// strategy skips a step whose model cannot read pictures.
    #[test]
    fn a_strategy_runs_the_steps_left() {
        let pool = db::init_db(std::path::Path::new(":memory:")).unwrap();
        let c = config();
        seed(&pool.get().unwrap(), &c, 1).unwrap();
        let step = |id: &str| ai_setup::Route {
            model_id: id.into(),
            ocr_model_id: None,
            with_picture: true,
        };
        for kind in [ai_setup::ReadKind::Receipt, ai_setup::ReadKind::Statement] {
            add_strategy(
                &pool.get().unwrap(),
                StrategyInput {
                    kind: Some(kind),
                    name: "Both".into(),
                    logic: ai_setup::Logic::Every,
                    steps: vec![step("local"), step("local")],
                },
                1,
            )
            .unwrap();
        }
        // Written straight in, as an older version could have.
        pool.get()
            .unwrap()
            .execute(
                "UPDATE ai_strategy_steps SET model_id = 'text' WHERE position = 1",
                [],
            )
            .unwrap();
        let ai = Ai::load(&pool, &keys(&c), None).unwrap();
        let positions = |kind, done: &[usize]| -> Vec<usize> {
            let s = ai.setup.strategies.iter().find(|s| s.kind == kind).unwrap();
            ai.steps(s, done).into_iter().map(|(i, _)| i).collect()
        };
        assert_eq!(positions(ai_setup::ReadKind::Receipt, &[]), [0]);
        assert_eq!(positions(ai_setup::ReadKind::Statement, &[]), [0, 1]);
        assert_eq!(positions(ai_setup::ReadKind::Statement, &[0]), [1]);
    }

    #[test]
    fn models_are_seeded_and_an_edit_is_kept() {
        let pool = db::init_db(std::path::Path::new(":memory:")).unwrap();
        let conn = pool.get().unwrap();
        let mut c = config();
        seed(&conn, &c, 1).unwrap();
        let setup = ai_setup::load(&conn).unwrap();
        assert_eq!(setup.models.len(), 2);
        assert_eq!(setup.models[0].origin, "nix");
        assert!(
            setup.routes.values().all(Vec::is_empty),
            "pipelines are not seeded"
        );

        // An edit from Settings stays; a new model is added.
        conn.execute(
            "UPDATE ai_models SET model = 'edited' WHERE id = 'local'",
            [],
        )
        .unwrap();
        c.models[0].model = "from-nix".into();
        c.models.push(spec("new", true));
        seed(&conn, &c, 2).unwrap();
        let setup = ai_setup::load(&conn).unwrap();
        assert_eq!(setup.models.len(), 3);
        assert_eq!(setup.models[0].model, "edited");
    }

    #[tokio::test]
    async fn a_change_reaches_the_running_server_on_reload() {
        let pool = db::init_db(std::path::Path::new(":memory:")).unwrap();
        route_for_tests(
            &pool.get().unwrap(),
            &config(),
            &[("receipt_ocr", &["local"]), ("receipt_matching", &["text"])],
        );
        let state = crate::server::AppState::new(config(), pool.clone());
        assert!(state.chain(Task::ReceiptMatching).is_some());
        let before = state.ai();
        pool.get()
            .unwrap()
            .execute("DELETE FROM ai_routes WHERE task = 'receipt_matching'", [])
            .unwrap();
        assert!(
            state.chain(Task::ReceiptMatching).is_some(),
            "nothing changes before a reload"
        );
        state.reload_ai().unwrap();
        assert!(state.chain(Task::ReceiptMatching).is_none());
        // Work that took the setup before the reload keeps it.
        assert!(before.chain(Task::ReceiptMatching).is_some());
        assert!(
            state
                .ai()
                .automatic(maia_read::ai_setup::ReadKind::Receipt)
                .is_some()
        );
    }

    #[test]
    fn chains_take_enabled_models_and_vision_ones_for_reading() {
        let pool = db::init_db(std::path::Path::new(":memory:")).unwrap();
        let c = config();
        seed(&pool.get().unwrap(), &c, 1).unwrap();
        // Written straight in, as an older version could have: a text model
        // in a reading pipeline is left out of its chain.
        pool.get()
            .unwrap()
            .execute_batch(
                "INSERT INTO ai_routes (task, position, model_id) VALUES
                   ('receipt_ocr', 0, 'text'), ('receipt_ocr', 1, 'local')",
            )
            .unwrap();
        let ai = Ai::load(&pool, &keys(&c), None).unwrap();
        let ocr = ai.chain(Task::ReceiptOcr).unwrap();
        let ids: Vec<&str> = ocr.models().iter().map(|m| m.id()).collect();
        assert_eq!(ids, ["local"]);
        assert!(ai.chain(Task::StatementExtraction).is_none());

        pool.get()
            .unwrap()
            .execute("UPDATE ai_models SET enabled = 0 WHERE id = 'local'", [])
            .unwrap();
        let again = Ai::load(&pool, &keys(&c), Some(&ai)).unwrap();
        assert!(again.chain(Task::ReceiptOcr).is_none());
        assert!(again.models.get("local").is_none());
    }
}
