# The `maia-read` crate — one writer, shared reads

**Status:** completed 2026-11-28.

## Change summary
Three crates, with the single-writer rule built into the dependency graph:

| Crate | Path | What it holds | Depends on |
|---|---|---|---|
| `maia` | `server/` | The server: migrations, every write, the HTTP API, watchers | `maia-read`, `ai` |
| `maia-read` | `server/read/` | `config.rs`, `open_read_only`, and every read of `maia.db` | `ai` |
| `maia-ui` | `desktop/src-tauri/` | Tauri commands: reads through `maia-read`, writes through the server's HTTP API | `maia-read`, `ai` (`maia` only as a dev-dependency) |

SQLite allows one writer, and the server is it. The desktop opens the database with
`maia_read::open_read_only`: `SQLITE_OPEN_READ_ONLY` plus `PRAGMA query_only`, which also refuses
writes such as `PRAGMA user_version = …` that read-only mode lets through. A test asserts both.

## What moved
- **From the server:** `config.rs` and `pricing.rs` whole; the read half of `trades` (`TradeSide`,
  `TradeDetails` — previously in `statements::draft` —, `OpeningPosition`, `Position`, `trade_of`,
  `positions`); `SourceId` and `root_for_source` (now `maia_read::sources`). The server re-exports
  them (`maia::config`, `maia::pricing`, `maia::trades::*`, `statements::SourceId`,
  `statements::draft::{TradeDetails, TradeSide}`), so server code did not change. The writes
  (`record_trade`, `set_opening_position`, `clear_opening_position`) stay in `server/src/trades.rs`.
- **From the desktop:** every SQL query in `desktop/src-tauri/src/lib.rs` (about 2,700 lines), into
  `maia_read::{notes, receipts, tasks, urls, dashboard, workouts, nutrition, finance, insights}`.
  SQL and the JSON shapes the frontend receives are unchanged. A desktop read command is now the lock,
  one `maia_read` call and the envelope: `read`, `read_one` (missing row → "`X` not found") and
  `lookup` (a row read back to build a push payload).
- **Tests moved with the code:** the task-detail, FX-rate and Insights tests now live in `maia-read`.
  `maia-read` dev-depends on `maia` for the schema (`maia::db::init_db` / `init_memory`); the cycle is
  dev-only, which cargo allows. `every_read_runs_on_a_freshly_migrated_database` runs each moved
  query once against a migrated database on a read-only connection, since a renamed column in a query
  string only shows up when it runs.

## Behaviour changes
- A failing query is now an error result instead of a panic (`.unwrap()`/`.expect()` on
  `prepare`/`query_map`), which used to poison the connection's mutex. Rows that fail to map are still
  skipped, as before.
- Error texts were normalized (e.g. "Workout not found", "Database lock error: …"). The frontend shows
  them but does not match on them.

## Build
- The desktop no longer compiles the server: `cargo tree -p maia-ui -e normal` has no `maia`, axum or
  utoipa. A server-only change no longer rebuilds the desktop; a change in `maia-read` rebuilds both.
- The same day, the server's Nix build was fixed: its deps build ran `cargo check --workspace`, which
  since the monorepo merge pulled in the Tauri crate's GTK/dbus `-sys` crates with no system libraries
  and failed. `commonArgs.cargoExtraArgs = "--locked -p maia"` scopes every cargo call, the deps build
  included (see `context/nix/packaging.md`).

## Decisions
- **The desktop keeps reading SQLite.** This replaces `component-architecture-split`'s phase 1 (desktop
  reads over HTTP), which was dropped: the user wants the reads shared as a crate, not turned into
  endpoints.
- **Config is shared, not served.** `config.rs` lives in `maia-read`; the desktop keeps reading
  `/etc/maia/config.json` and writing the secrets overlay itself. Moving config behind server
  endpoints (`GET /settings`, `PUT /settings/secrets`) was considered and declined.

## Where to put new code
- A new desktop read: a function over `&Connection` in the matching `maia_read` module, and a
  one-line command in `lib.rs`.
- A new write: a server endpoint; the desktop calls it through `api.rs` (`push_ok`).
- Migrations stay in `server/src/db.rs`: they call into `statements` and `met`, and only the writer
  migrates.

## Verification
361 server tests (320 `maia` + 41 that moved), 55 `maia-read`, 16 `maia-ui`;
`nix build .#maia .#maia-desktop` builds both.
