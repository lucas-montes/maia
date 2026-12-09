//! The read side of Maia, shared by the server and the desktop.
//!
//! The server is the database's only writer: SQLite allows one, and two
//! processes migrating the same file was a real source of corruption. The
//! desktop opens it read-only ([`open_read_only`]) and sends every change
//! through the server's HTTP API. So everything here only ever reads, and
//! every write -- migrations included -- stays in the `maia` crate.
//!
//! Configuration lives here too, since both sides resolve the same files to
//! find the database, the port and the API key.

pub mod config;
pub mod dashboard;
pub mod exercises;
pub mod finance;
pub mod food;
pub mod insights;
pub mod mail;
pub mod notes;
pub mod nutrition;
pub mod overview;
pub mod pricing;
pub mod receipts;
mod rows;
pub mod sources;
pub mod sync;
pub mod tasks;
pub mod trades;
pub mod training;
pub mod urls;
pub mod workouts;

pub use config::Config;

use std::path::Path;

use rusqlite::{Connection, OpenFlags};

/// Opens the database so that SQLite itself refuses writes.
///
/// `SQLITE_OPEN_READ_ONLY` makes the engine reject them, rather than relying
/// on every caller remembering not to write; `query_only` additionally stops
/// statements like `PRAGMA user_version = ...` that read-only mode lets by.
pub fn open_read_only(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_URI,
    )?;
    conn.pragma_update(None, "query_only", true)?;
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every read runs against the schema the server's migrations make, on the
    /// read-only connection the desktop uses.
    ///
    /// The queries are plain strings, so a renamed column only shows up when
    /// the query runs; this runs each one once.
    #[test]
    fn every_read_runs_on_a_freshly_migrated_database() {
        let dir = std::env::temp_dir().join(format!("maia-read-smoke-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("maia.db");
        drop(maia::db::init_db(&path).unwrap());
        let conn = open_read_only(&path).unwrap();

        assert!(sync::times(&conn).unwrap().phone.is_none());
        mail::accounts(&conn).unwrap();
        mail::labels(&conn).unwrap();
        mail::messages(&conn, &mail::MessageFilter::default()).unwrap();
        assert!(mail::message(&conn, "x").unwrap().is_none());
        notes::list(&conn).unwrap();
        assert!(notes::get(&conn, "x").unwrap().is_none());
        receipts::list(&conn).unwrap();
        assert!(receipts::get(&conn, "x").unwrap().is_none());
        assert!(receipts::picture_paths(&conn, "x").unwrap().is_none());
        tasks::in_range(&conn, 0, i64::MAX).unwrap();
        assert!(tasks::detail(&conn, "x").unwrap().is_none());
        assert_eq!(tasks::next_sort_order(&conn, 0).unwrap(), 0);
        tasks::goals(&conn).unwrap();
        tasks::tags(&conn).unwrap();
        urls::list(&conn).unwrap();
        assert!(urls::for_push(&conn, "x").unwrap().is_none());
        dashboard::counts(&conn);
        overview::overview(&conn, &chrono::Local::now()).unwrap();
        workouts::exercises(&conn).unwrap();
        exercises::list(&conn).unwrap();
        assert!(exercises::detail(&conn, "x").unwrap().is_none());
        training::workouts(&conn).unwrap();
        assert_eq!(training::workout_kcal(&conn, "x").unwrap(), None);
        training::templates(&conn, 0).unwrap();
        assert!(training::last_times(&conn, &["x".into()]).unwrap().is_empty());
        training::body_metrics(&conn).unwrap();
        assert!(workouts::workout(&conn, "x").unwrap().is_none());
        assert!(workouts::template(&conn, "x").unwrap().is_none());
        nutrition::ingredients(&conn).unwrap();
        assert!(nutrition::ingredient_for_push(&conn, "x").unwrap().is_none());
        assert!(!nutrition::is_usable_ingredient(&conn, "x"));
        nutrition::nutrient_price_comparison(&conn, "EUR", pricing::Period::Month, "protein", 0).unwrap();
        nutrition::stores(&conn).unwrap();
        nutrition::meals(&conn).unwrap();
        nutrition::foods(&conn).unwrap();
        assert!(nutrition::food_for_push(&conn, "x").unwrap().is_none());
        food::meals(&conn, "EUR").unwrap();
        food::recipes(&conn, "EUR", 0).unwrap();
        food::period_prices(&conn, "EUR", pricing::Period::Month, 0).unwrap();
        food::grams_eaten(&conn, "x", 0, 1).unwrap();
        finance::accounts(&conn).unwrap();
        assert!(finance::account_facts(&conn, "x").unwrap().is_none());
        finance::account_roots(&conn).unwrap();
        finance::transactions(&conn).unwrap();
        assert!(finance::current_balance(&conn, "x").unwrap().is_none());
        finance::positions(&conn).unwrap();
        finance::fx_rates(&conn, "EUR", &finance::FxRateFilter::default()).unwrap();
        finance::fx_rate_codes(&conn, "EUR").unwrap();
        insights::exercise_volume(&conn, "week").unwrap();
        insights::nutrition_calories(&conn, "week").unwrap();
        insights::nutrition_macros(&conn, "week").unwrap();
        insights::category_totals(&conn, "week").unwrap();
        assert!(insights::account_balance(&conn, "x", "week").unwrap().is_none());

        // And the connection itself refuses to write.
        assert!(conn.execute("INSERT INTO stores (id, name, created_at, updated_at) VALUES ('s','S',1,1)", []).is_err());
        assert!(conn.execute_batch("PRAGMA user_version = 999").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
