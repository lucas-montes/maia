//! The day's calls to cloud models (`ai::Budget`), counted in
//! `ai_call_counts` by local day, model and service, so a restart remembers
//! them. Every call counts, whoever made it, against its service's limit
//! (`ai_service_limits`, 20 when not set) and its model's own
//! (`ai_models.calls_per_day`), both set in AI › Scheduled reading and
//! AI › Models. Server-only. context/receipts/reading.md#the-days-cloud-budget.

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
    fn load(&self, day: &str) -> Vec<(String, String, u32)> {
        let read = self.0.get().map_err(anyhow::Error::from).and_then(|conn| {
            let mut stmt =
                conn.prepare("SELECT model_id, service, calls FROM ai_call_counts WHERE day = ?1")?;
            let rows = stmt
                .query_map([day], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)?.max(0) as u32))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        });
        read.unwrap_or_else(|e| {
            tracing::warn!(error = %e, "could not read the day's cloud calls; counting from 0");
            Vec::new()
        })
    }

    fn add(&self, day: &str, model_id: &str, service: &str) {
        let written = self.0.get().map_err(anyhow::Error::from).and_then(|conn| {
            conn.execute(
                "INSERT INTO ai_call_counts (day, model_id, service, calls) VALUES (?1, ?2, ?3, 1)
                 ON CONFLICT (day, model_id) DO UPDATE
                    SET calls = calls + 1, service = excluded.service",
                params![day, model_id, service],
            )?;
            Ok(())
        });
        if let Err(e) = written {
            tracing::warn!(model = %model_id, error = %e, "could not count a cloud call");
        }
    }
}

/// The budget kept in [pool], with the default limits until the settings are
/// read.
pub fn new(pool: &db::DbPool) -> Arc<ai::Budget> {
    Arc::new(ai::Budget::new(
        ai::Limits::default(),
        today,
        Some(Arc::new(Ledger(pool.clone()))),
    ))
}
