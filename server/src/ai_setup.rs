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
        let models = match previous {
            Some(p) if p.specs == specs => p.models.clone(),
            _ => crate::model_health::model_set(&specs, pool),
        };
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

    /// Whether [task] has a route it can run: a model of its chain, or a
    /// two-step route whose models are both running (an OCR model reads
    /// pictures).
    pub fn can_run(&self, task: Task) -> bool {
        self.chain(task).is_some()
            || self.setup.routes.get(task.key()).is_some_and(|routes| {
                routes.iter().any(|r| {
                    r.ocr_model_id.as_ref().is_some_and(|ocr| {
                        self.models.get(ocr).is_some_and(|m| m.vision())
                            && self.models.get(&r.model_id).is_some()
                    })
                })
            })
    }

    /// The one-model routes of [task], by model id, in order.
    pub fn ids(&self, task: Task) -> Vec<String> {
        self.setup.single_model_ids(task)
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
        "SELECT DISTINCT task FROM ai_routes WHERE model_id = ?1 OR ocr_model_id = ?1 ORDER BY task",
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
             OR (model_id = ?1 AND ocr_model_id IS NULL AND task IN ('receipt_ocr', 'receipt_ocr_better'))
          ORDER BY task",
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
             origin, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)"
    } else {
        "UPDATE ai_models SET provider = ?2, model = ?3, base_url = ?4, vision = ?5,
                max_concurrent = ?6, requests_per_minute = ?7, enabled = ?8, updated_at = ?10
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
            now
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

/// Replaces [task]'s routes. Each model must exist; a reading task's routes
/// read pictures, so a one-model route there, and the first step of any
/// two-step route, must be a vision model, and so must a second step that
/// gets the picture. Text tasks have no picture, so no two-step routes.
pub fn set_routes(
    conn: &Connection,
    task: Task,
    routes: &[ai_setup::Route],
) -> Result<(), Refusal> {
    let setup = ai_setup::load(conn)?;
    let model = |id: &str| -> Result<&ai_setup::ModelRow, Refusal> {
        setup
            .models
            .iter()
            .find(|m| m.id == id)
            .ok_or_else(|| Refusal::Invalid(format!("no model {id}")))
    };
    let vision = |id: &str, why: &str| -> Result<(), Refusal> {
        match model(id)?.vision {
            true => Ok(()),
            false => Err(Refusal::Invalid(format!(
                "{id} cannot read pictures, and {why}"
            ))),
        }
    };
    for r in routes {
        match &r.ocr_model_id {
            None if task.vision() => vision(&r.model_id, "this pipeline reads pictures")?,
            None => {
                model(&r.model_id)?;
            }
            Some(_) if !task.vision() => {
                return Err(Refusal::Invalid(
                    "only a pipeline that reads pictures has two-step routes".into(),
                ));
            }
            Some(ocr) => {
                vision(ocr, "the first step transcribes the picture")?;
                if r.with_picture {
                    vision(&r.model_id, "the second step is sent the picture")?;
                } else {
                    model(&r.model_id)?;
                }
            }
        }
    }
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

/// Sets the receipt reading settings: whether a reading that misses too much
/// is read again, and how much it may miss.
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
    let tx = conn.unchecked_transaction()?;
    for (key, value) in [
        (
            ai_setup::ESCALATE_KEY,
            reading.escalate.as_str().to_string(),
        ),
        (ai_setup::MIN_MISSING_KEY, reading.min_missing.to_string()),
    ] {
        tx.execute(
            "INSERT INTO ai_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// For tests: the config's models seeded, then [routes] (task key → model
/// ids, one-model routes in order) set, as Settings would.
#[cfg(test)]
pub fn route_for_tests(conn: &Connection, config: &Config, routes: &[(&str, &[&str])]) {
    seed(conn, config, 0).unwrap();
    for (task, ids) in routes {
        let routes: Vec<ai_setup::Route> = ids
            .iter()
            .map(|id| ai_setup::Route {
                model_id: id.to_string(),
                ocr_model_id: None,
                with_picture: true,
            })
            .collect();
        set_routes(conn, Task::parse(task).unwrap(), &routes).unwrap();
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
        assert!(state.chain(Task::ReceiptOcr).is_some());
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
