# Maia — Project Overview

## What is Maia?
A personal productivity suite with AI-powered features for tasks, notes, receipts and money,
food and training. It is a self-hosted HTTP service with a Tauri desktop client, a Flutter phone
client (`mobile/`, its own context), a Chrome extension, and file watchers. All three clients
run against one `maia.db`.

## Architecture
- **Server** (the `maia` crate, `server/`): Axum + rusqlite (bundled) + tokio, implementing the
  FitFat offline-first sync API on `0.0.0.0:3030`: Bearer `Authorization`, `server_time` epoch
  ms, `since` cursors, `deleted[]` tombstones, WAL + foreign keys, UUID v7 TEXT keys. Binary
  `serve` / `migrate` / `status`; runs as the `maia` NixOS service. Schema versioned by
  `PRAGMA user_version` (`LATEST_VERSION` in `src/db.rs`, now v47).
- **Shared reads** (`maia-read`, `server/read/`): `config.rs` and every read of `maia.db`, used by
  the server and the desktop. Nothing in it writes.
- **Desktop** (`maia-ui`, `desktop/`): opens `maia.db` with `maia_read::open_read_only`
  (`SQLITE_OPEN_READ_ONLY` + `PRAGMA query_only`); every write goes through the server's HTTP
  API. Depends on `maia` only as a dev-dependency (the schema in tests). Packaged as
  `maia-desktop`, installed by `services.maia.desktop.enable`. See `context/desktop/ui.md`.
- **Event log and workflows** (`src/events/`, `src/workflows/`): receipt, product, ingredient,
  statement and suggestion writes publish events in their own transaction (change events are the History; signals are pruned after 30 days), and
  all background work is a workflow of triggers, conditions and steps run by one engine (at
  most 2 runs at once, at-least-once per event). Composed in the desktop's System › Workflows.
  See `workflows.md`.
- **File watchers** inside the service only publish what they see, and seeded workflows do the
  work (`src/workflows/files.rs`, made at start; each also runs every 15 minutes and at start):
  the statement folders publish `file.appeared` (`data: {folder: "statements", path}`, also for
  each file already waiting at start) for **Import statements** (`import_statement_file`:
  `scan_folder`, a PDF read there by its strategy), and the notes folder publishes `file.changed`
  (`{folder: "notes"}`, one per debounced burst) for **Mirror notes** (`mirror_note`:
  `notes_mirror::reconcile`; on only with `notes_dir`). Watchers: the notes markdown mirror
  (`src/notes_mirror/watch.rs`) and the
  statement intake (`src/statements/watch.rs`).
- **Upkeep workflows** (`src/workflows/upkeep.rs`), seeded at start from the config (a
  migration cannot see it) and then edited as workflows: **FX rates** (every
  `fx.interval_hours`, step `fetch_fx_rates`, see Money below), **Housekeeping** (daily:
  `prune_model_errors`, `prune_events`, `prune_runs`) and **Due tasks** (every minute,
  `notify_due_tasks`: `notify-send` once per task whose due instant newly passed, marked in
  server-only `tasks.notified_at` so a restart does not replay; `src/notifier.rs`). Each runs
  once at start. The unit sets `XDG_RUNTIME_DIR` and `DBUS_SESSION_BUS_ADDRESS` to reach the
  user's session bus. A run that changed nothing publishes no `workflow.finished` unless a
  workflow follows it whatever it changed; `prune_runs` deletes such runs (no events handled)
  once past the signal retention, keeping each workflow's latest per trigger.
- **Matching workflows** (`src/workflows/matching.rs`), seeded at start: **Match a read
  receipt** (`receipt.read`: rules, other stores, likeness), **Match after an import**
  (`statement.imported`: rules, missed payments) and **Nightly matching** (after "Read what is
  left": every matching step, the model and Open Food Facts included); each ends with
  `matching_coverage`. See `receipts/suggestions.md`.
- **Chrome extension** (`chrome_ext/`): posts the current page, optionally its HTML, to `/urls`.
- **AI** (`ai` crate): Gemini, OpenRouter or any OpenAI-compatible endpoint (OpenAI, Ollama).
  Models, the strategies that read receipts and Firstrade PDFs (named steps with a logic,
  chosen from Read ▾), and receipt matching's pipeline live in the database and are edited in the desktop's
  AI pages, applied without a restart; Nix only seeds the models, and
  keys stay in the secrets file. A pipeline is ordered routes: one model, or two steps (an
  OCR model transcribes, another fills the schema). Chains are cut from one `ai::ModelSet`,
  so a model has one set of call slots (`maxConcurrent`, `requestsPerMinute`) and one
  cool-down record (`model_health`) across tasks. Receipt readings can be merged by
  per-field trust; what went wrong is kept in `model_errors` for a set number of days.
  The model that answered is recorded beside each result. Every call to a cloud model counts
  against its service's daily limit (20 unless set) and its model's own, if set; the workflow "Read what is left" reads, in a nightly window,
  again what failed, needs review or was never read (`src/scheduled_reading.rs`, `src/workflows/steps.rs`).
  `receipts/reading.md`.
- **Open Food Facts**: server-side ingredient lookup by barcode, and a search by brand and name for open products (`src/openfoodfacts.rs`, step `lookup_openfoodfacts`; [receipts/suggestions.md](receipts/suggestions.md)).

## Key Constraints
- Workspace (root `Cargo.toml`), edition 2024: `server` (`maia`), `server/ai`, `server/read`
  (`maia-read`), `desktop/src-tauri` (`maia-ui`).
- One writer: only `maia` writes the database. A new desktop read goes in `maia-read`; a new
  write is a server endpoint.
- Local-first: files + SQLite on one machine.

## Current State

### Service and storage
- Migrations are an append-only `MIGRATIONS` list; each step runs in its own `BEGIN IMMEDIATE`
  transaction with a `VACUUM INTO` snapshot before every version change (10 kept). The server
  refuses to start on a database newer than itself.
- **Phone backups** (`src/phone_backups.rs`): the phone sends a whole gzipped JSON archive by
  hand (Sync › Backups › Back up to server, `POST /backup`, 256 MB). Each one is kept as
  `<dataDir>/backup/phone/<uuid v7>.json.gz` (atomic write) with a `phone_backups` row: time,
  bytes, rows per table (`tables`, JSON), preference count, or `error` when it could not be read
  (still kept: the phone restores it). The newest `phone_backup_keep` (`app_settings`, default 30,
  1–365, `GET`/`PUT /backup/keep`, Settings › Sync) are kept; older rows go with their files.
  `GET /backup/latest` serves the newest; the phone restores only that one. At start the
  single `backup/fitfat-backup.json.gz` kept before v34 is moved into the history. Other files in
  `backup/` (hand-made `.db` copies) are left alone.
- **Configuration**: one direction, no merging. `services.maia` renders
  `/etc/maia/config.json`; `maia_read::config::{File, Secrets}` parse it and the hand-edited
  secrets file it names (`secrets_file`) with serde, every key defaulted and unknown keys an
  error; `Config::from_parts` resolves every default path once. Nothing in maia writes either
  file; Settings only shows them. Defaults: `dataDir` `/var/lib/maia` for service state,
  statements and intake folders under `${xdg.dataHome}/maia/statements`, secrets at
  `~/.config/maia/secrets.json`, mail refresh tokens in `<dataDir>/mail_tokens.json`.
- `/docs` serves utoipa's Swagger UI, but `src/openapi.rs` has empty `paths()` /
  `components()`, so the document is empty.

### Phone sync
- Pull: `GET` per entity with `?since` and `deleted`. `GET /workouts` and `GET /templates`
  return the whole aggregate (nested `exercises[]` with `sets[]`, plus `deletedExercises[]` /
  `deletedSets[]`) whenever any child changed. Push: `POST` per entity in the phone's
  camelCase `toJson()`; the phone pushes its full state per entity and pulls with `since=0`.
- `POST /exercises` adds custom exercises (never overwrites catalog rows); `POST /tags` stores
  real names sent as `tagName` on link batches; a phone store push never renames or revives a
  store. `GET /transactions` is the last thing a phone fetches and notes the sync time
  (`phone_sync`, v26).
- The phone only reads finance: it pulls accounts and transactions and never pushes either (the
  server still accepts both pushes). Receipts go the other way: the phone only sends them and
  drops its copy once the server accepts it.
- The contract: `mobile/context/sync/sync-contract.md`.

### Notes
- Every live note mirrors to `<notes_dir>/<ISO-date>-<title-slug>-<id-prefix(8)>.md` (YAML
  frontmatter `id`/`title`/`created_at`/`updated_at`/`tags`, body below). SQLite is the source
  of truth: a deleted note's file is removed and never recreated; a file deleted from disk is
  recreated. A file with no known `id` is adopted as a new note (fresh UUID v7), matched by
  frontmatter `id`, never by path, so a rename is not delete + create.
- Self-writes are never re-imported: the export stamps the file's mtime to `updated_at`, and a
  content-hash `SignatureMap` covers mtime granularity, and a file already as it should be is not
  written again (a write would publish a change and start another pass). `reconcile()` runs at
  startup before the listener binds, in the workflow Mirror notes (each `file.changed`, every
  15 minutes) and inside `push_notes` after each commit.
- `GET /notes/audio/:id` serves voice-clip bytes; the notes pull carries a `noteAudio` list
  (metadata, no bytes). The desktop saves a note through the server, which rewrites its file.

### Tasks, calendar and goals
- Tasks are the calendar: an event is a task with a day and maybe a time. The desktop creates,
  edits and deletes one-off events; repeating series are made on the phone. `GET /agenda`
  feeds the Waybar modules (`context/waybar-agenda.md`).
- Goals are made on the phone, with progress recorded by hand (`goal_progress_entries`); the
  server does not store where a self-tracking goal reads from (`track_source`), so the desktop
  shows only recorded progress.
- Mail and calendar accounts (Outlook, Gmail): in progress, `plans/mail-and-calendar-accounts.md`.

### Money
- **The server is the only source of FX rates.** `src/fx.rs`, run by the workflow FX rates every `fx.interval_hours`
  (default 6, and at start; `fx.enabled` and the interval only seed it), finds every non-base currency a dated row uses and backfills
  the missing days from Frankfurter (ECB, no key), one calendar year per request, writing only
  changed rows. `POST /fx-rates/refresh` runs one pull; `POST /fx-rates` answers 405.
- **Statements**: one dropped file is one statement per account, keyed
  `<source>:<account>:<source_hash>`; overlap between files is a line-level `dedupe_key`
  question. A user-owned intake folder (`services.maia.statementsIntakeDir`) is drained into
  `<dump>/<source>/` by file name. `POST /statements/preview` is the real import run in a
  transaction and rolled back. Files move through `staged/`, `parsed/` (every entry imported or
  skipped), `discarded/` and `failed/`, derived from their statements' state. A file is read
  while it still lies in `dump/` (a PDF can take a minute) and has no rows until it is staged;
  `GET /statements` lists such files under `reading` (`watch::waiting_files`), and the desktop
  list shows them as "Being read" under the same key their statements get (`source_path`).
  Files in `failed/` are listed under `failed` with their log's error, and `POST
  /statements/retry` sends one back to `dump/`. The file page is built like a receipt's: the
  file and its final JSON, blocks, entries fixed in place. See
  `context/statements/entry-lifecycle.md`, `account-tree.md`, `trades.md`, `pdf-readings.md`.
- **Accounts** are leaves of server-only institution roots (`account_roots`), typed
  `cash` / `savings` / `securities`; ids are UUID v7, identity set or moved with
  `PUT /accounts/:id/identity` (desktop-only).
- **Trades** book their cash leg (one transfer, cash ↔ securities leaf, plus a server-only
  `trades` row); positions, average cost and realised gain are derived; `opening_positions`
  seeds a cost basis. Each trade, opening and income line is tied to an **instrument**
  (ticker, ISIN, CUSIP; v36), which positions group by; `/instruments` lists, edits and merges
  them, and a Firstrade PDF's holdings are checked against the trades.
- **Scenarios** (`finance_scenarios`, `/finance-scenarios/*`) project the usual month forward,
  deterministically.

### Receipts and products
- Reading, matching and products: `context/receipts/reading.md`, `matching.md`, `products.md`, `suggestions.md`.
  Reading is one state machine for receipts and statement PDFs:
  `context/reading-state-machine.md`. A receipt is never an expense.

### Desktop
- `context/desktop/ui.md`: shell, the standard every page follows, palettes, every page.

## Gotchas
- The old `shared` crate and its `purchases` module are gone; receipt parsing lives in
  `src/receipt_ocr.rs` and `src/reads/`. Do not reach for the old shape.
- The in-memory test pool is `max_size(1)`: tests must drop pooled connections around HTTP calls.
- `cargo test --workspace` fails building `utoipa-swagger-ui`; test per package
  (`-p maia`, `-p maia-read`, `-p maia-ui`, `-p ai`), which works.
