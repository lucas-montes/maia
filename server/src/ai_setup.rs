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

use crate::db;

const PIPELINES_SEEDED: &str = "pipelines_seeded";

/// Adds each model the config declares that the database does not have, and,
/// on the first start, each task's routes from the config's `tasks`.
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
    if ai_setup::setting(&tx, PIPELINES_SEEDED)?.is_none() {
        for task in Task::ALL {
            let mut seen: Vec<&String> = Vec::new();
            for id in task.seed(&config.tasks) {
                if seen.contains(&id) {
                    continue;
                }
                let known: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM ai_models WHERE id = ?1)",
                    [id],
                    |r| r.get(0),
                )?;
                if !known {
                    tracing::warn!(task = task.key(), %id, "the config's task names a model it does not declare; not seeded");
                    continue;
                }
                tx.execute(
                    "INSERT INTO ai_routes (task, position, model_id, ocr_model_id, with_picture)
                     VALUES (?1, ?2, ?3, NULL, 1)",
                    params![task.key(), seen.len() as i64, id],
                )?;
                seen.push(id);
            }
        }
        tx.execute(
            "INSERT INTO ai_settings (key, value) VALUES (?1, ?2)",
            params![PIPELINES_SEEDED, now.to_string()],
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

    /// The one-model routes of [task], by model id, in order.
    pub fn ids(&self, task: Task) -> Vec<String> {
        self.setup.single_model_ids(task)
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
        c.tasks.receipt_ocr = vec!["local".into(), "missing".into(), "local".into()];
        c.tasks.receipt_matching = vec!["text".into()];
        c
    }

    #[test]
    fn models_are_seeded_once_and_pipelines_only_on_the_first_start() {
        let pool = db::init_db(std::path::Path::new(":memory:")).unwrap();
        let conn = pool.get().unwrap();
        let mut c = config();
        seed(&conn, &c, 1).unwrap();
        let setup = ai_setup::load(&conn).unwrap();
        assert_eq!(setup.models.len(), 2);
        assert_eq!(setup.models[0].origin, "nix");
        assert_eq!(setup.single_model_ids(Task::ReceiptOcr), ["local"]);
        assert_eq!(setup.single_model_ids(Task::ReceiptMatching), ["text"]);

        // An edit from Settings stays; a pipeline change in the config does
        // nothing after the first start; a new model is added.
        conn.execute(
            "UPDATE ai_models SET model = 'edited' WHERE id = 'local'",
            [],
        )
        .unwrap();
        conn.execute("DELETE FROM ai_routes WHERE task = 'receipt_matching'", [])
            .unwrap();
        c.models[0].model = "from-nix".into();
        c.models.push(spec("new", true));
        c.tasks.receipt_ocr_better = vec!["new".into()];
        seed(&conn, &c, 2).unwrap();
        let setup = ai_setup::load(&conn).unwrap();
        assert_eq!(setup.models.len(), 3);
        assert_eq!(setup.models[0].model, "edited");
        assert!(setup.single_model_ids(Task::ReceiptOcrBetter).is_empty());
        assert!(setup.single_model_ids(Task::ReceiptMatching).is_empty());
    }

    #[tokio::test]
    async fn a_change_reaches_the_running_server_on_reload() {
        let pool = db::init_db(std::path::Path::new(":memory:")).unwrap();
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
        let mut c = config();
        c.tasks.receipt_ocr = vec!["text".into(), "local".into()];
        seed(&pool.get().unwrap(), &c, 1).unwrap();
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
