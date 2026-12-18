//! The day's budget of calls to cloud models (`ai::Budget`), counted in
//! `ai_call_counts` by local day and model, so a restart remembers it. Every
//! call counts, whoever made it; the limit is `cloud_calls_per_day` in
//! `ai_settings` (AI › Scheduled reading). Server-only.
//! context/receipts/reading.md#the-days-cloud-budget.

use std::sync::Arc;

use rusqlite::params;

use crate::db;

/// The day a call counts on: the server's local date.
pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// The database side of `ai::CallLedger`.
pub struct Ledger(pub db::DbPool);

impl ai::CallLedger for Ledger {
    fn load(&self, day: &str) -> u32 {
        let read = self.0.get().map_err(anyhow::Error::from).and_then(|conn| {
            Ok(conn.query_row(
                "SELECT coalesce(sum(calls), 0) FROM ai_call_counts WHERE day = ?1",
                [day],
                |r| r.get::<_, i64>(0),
            )?)
        });
        match read {
            Ok(n) => n.max(0) as u32,
            Err(e) => {
                tracing::warn!(error = %e, "could not read the day's cloud calls; counting from 0");
                0
            }
        }
    }

    fn add(&self, day: &str, model_id: &str) {
        let written = self.0.get().map_err(anyhow::Error::from).and_then(|conn| {
            conn.execute(
                "INSERT INTO ai_call_counts (day, model_id, calls) VALUES (?1, ?2, 1)
                 ON CONFLICT (day, model_id) DO UPDATE SET calls = calls + 1",
                params![day, model_id],
            )?;
            Ok(())
        });
        if let Err(e) = written {
            tracing::warn!(model = %model_id, error = %e, "could not count a cloud call");
        }
    }
}

/// The budget kept in [pool], with no limit until the settings are read.
pub fn new(pool: &db::DbPool) -> Arc<ai::Budget> {
    Arc::new(ai::Budget::new(
        None,
        today,
        Some(Arc::new(Ledger(pool.clone()))),
    ))
}

/// Each model's calls on [day], most first.
pub fn calls_by_model(
    conn: &rusqlite::Connection,
    day: &str,
) -> rusqlite::Result<Vec<(String, u32)>> {
    let mut stmt = conn.prepare(
        "SELECT model_id, calls FROM ai_call_counts WHERE day = ?1 ORDER BY calls DESC, model_id",
    )?;
    stmt.query_map([day], |r| {
        Ok((r.get(0)?, r.get::<_, i64>(1)?.max(0) as u32))
    })?
    .collect()
}
