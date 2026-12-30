# Glossary

| Term | Definition |
|---|---|
| **Crud** | Proc-macro in `maia-macros` that derives `create`, `find`, `update`, `delete`, `list` for SQLite models |
| **StructuredOutput** | Proc-macro in `ai-derive` that generates Gemini API schema for structured JSON extraction |
| **MET** | Metabolic Equivalent of Task — measures energy cost of physical activities |
| **WatchedDir** | A directory the daemon monitors via inotify for new files (receipt images, bank statements, etc.) |
| **Receipt** | AI-extracted structured data from a receipt image (store, date, total, products) |
| **Product** | What a shop sells, as its receipts print it, food or not (`products`, per store). Optionally linked to an ingredient. A receipt line is a product, never an ingredient: the one the store knows, or one the user links or creates; a line without one is open. A product is open while it has no category. See `receipts/products.md` |
| **Sighting** | One receipt line seen as a product (`product_sightings`), with its price that day |
| **Fact (product)** | One value given to a product field, with where it came from: receipt, manual, openfoodfacts or ai (`product_facts`) |
| **Instrument** | One security (`instruments`, v36, server-only): ticker, ISIN, CUSIP, name, currency, kind. Trades, opening positions and income are tied to one; positions are held by instrument. Spellings a source prints are its aliases. See `statements/trades.md#instruments` |
| **ISIN** | 12-character security id (country, 9 characters, a Luhn check digit). A US ISIN is `US` + CUSIP + the digit, so each gives the other |
| **CUSIP** | 9-character North American security id; Firstrade's PDFs print it. `00099A109` is its cash sweep, not a holding |
| **Strategy** | Named steps and a logic that read receipts or statement PDFs (`ai_strategies`, v35). One per kind reads new documents; any other is chosen from Read ▾. See `receipts/reading.md#strategies` |
| **Route (step)** | One model, or two: one transcribes the picture, the other fills the schema. A strategy's steps and the matching pipeline are routes |
| **Event** | One row of the append-only log `events` (v40), written in the same transaction as what it describes; `kind` is `<subject>.<verb>`. A *change* event (actor, model or rule, run, suggestion, before/after) is kept forever and is the History; a *signal* event (something happened) is pruned after 30 days once every cursor passed it. See `workflows.md` |
| **Workflow** | Background work as triggers (daily window, every N minutes, event kinds, another workflow finishing, Run now), conditions and steps (`workflows`, v42), run by the engine at least once per event, one run per workflow and 2 at once. Not the phone's Task. See `workflows.md` |
| **Step** | One capability in Rust (`Step` trait, `Registry::builtin()`) with a settings schema, returning whether it changed something and a summary; a workflow lists its steps |
| **Run** | One go of a workflow (`workflow_runs`): its trigger, the events it took, state, tries, each step's summary |
| **Suggestion** | A value a matcher proposes for a product or receipt (`suggestions`, v46): ingredient, new ingredient, name, brand, barcode, category, package, or a transaction. Accepted through the same writes as by hand, or rejected and never suggested again. See `receipts/suggestions.md` |
| **Scheduled reading** | The seeded workflow "Read what is left": in a daily window (or Run now) it reads failed, needing review and never read receipts and statement PDFs again with a strategy chosen per kind, once per strategy as it is. AI › Scheduled reading opens its page. See `receipts/reading.md#scheduled-reading` |
| **Reading on arrival** | The seeded workflow "Read new receipts": an upload publishes `receipt.uploaded` and the workflow reads the receipt with the strategy that reads new receipts. Turned off, uploads are kept unread. Read ▾ and the startup resume are recorded as its runs. See `receipts/reading.md#the-steps` |
| **Cloud budget** | The most calls a day to cloud (not local) models, every caller together: per service (the host, one account; 20 unless set) and per model (none unless set). Past one, that model is not asked until midnight. See `receipts/reading.md#the-days-cloud-budget` |
| **Logic** | How a strategy runs its steps: `first` (stops at the first usable answer), `untilComplete` (stops once the current reading is not incomplete), `every` (every step, every answer kept) |
| **BMR/TDEE** | Basal Metabolic Rate / Total Daily Energy Expenditure. The server works both out from the phone's profile exactly as the phone does: TDEE = BMR × the activity factor. See `energy.md` |
| **PAL (activity factor)** | The phone's `ActivityLevel` multiplier (1.2 to 1.9, unset = 1.55) turning BMR into TDEE; it already covers exercise, so workout burn is never added on top |
| **Observed TDEE** | TDEE seen in the data: 28 days of intake less the weight trend's change at 7,700 kcal a kg. "TDEE seen" on the Overview |
| **Profile** | The phone's body settings (age with the date it was set, sex, body fat, activity level), pushed to `POST /profile` and kept in `profile` (v31) |
| **Knowledge Base** | System for storing notes, bookmarks, and links with similarity search (not yet implemented) |
| **Native Messaging Host** | Chrome extension companion binary that receives browser events and saves them locally |
| **Saved URL** | A link captured from the Chrome tool or added manually, stored as a DB-only record with title, URL, source, tags, and is_new flag. No snapshot files or note/goal linking — opened externally via `tauri-plugin-opener`. |
| **Sync Server** | The root `maia` crate (Axum+rusqlite+tokio) implementing FitFat OpenAPI on deterministic `0.0.0.0:3030`; runs as the `maia` NixOS service as its own process. The desktop app is a client of it. Schema versioned by `PRAGMA user_version` (v36), history in `MIGRATIONS` in `src/db.rs` |
| **SyncAck** | Push response `{server_time}` (OpenAPI `SyncAck`); client ignores body, `204` also accepted |
| **server_time** | Epoch-ms cursor returned by every Pull (`server_time`); persisted as next `since` per resource |
| **since cursor** | Epoch-ms query param `?since=<ms>`; server returns only rows where `updated_at > since` and `deleted_at > since` for `deleted[]` |
| **Bearer API key** | `Authorization: Bearer <apiKey>` on every sync request; single key, `sync_api_key` in the secrets file. There is no default: `maia serve` refuses to start without one |
| **FitFat Sync** | Offline-first delta sync per `~/Projects/fitfat/docs/api/openapi.yaml` and `context/sync/sync-contract.md` §11 MVP (Pull `since`, Push camelCase Drift `toJson`) |
| **FitFat Visualization** | `maia-ui` `ViewId="fitfat"` reading `sync-server` HTTP (`GET /workouts|/meals|/body-metrics`) with per-chart `since` filters, Chart.js, no duplicate Tauri DB logic |
| **Per-Chart Filter** | Each FitFat chart owns its `since`/`date` state (`data-fitfat-filter`), `fetch(...?since=<ms>)` re-fetches only that chart |
| **QR Auth Payload** | The pairing code in Settings › Sync and on the Overview (`desktop/src/lib/pairing.ts`): `{"url":"http://<lan-ip>:3030","apiKey":"<Bearer>","version":1}` drawn as SVG by `qrcode`, with copy buttons, not logged |
| **Phone sync time** | `phone_sync` (schema v26, one row): when a phone last finished a sync. `GET /transactions` writes it, being the last pull of a full sync and called by nothing else; keep that true or move the write. Read by `maia_read::sync::times` |
| **UUID v7** | Time-ordered UUID (`Uuid::now_v7()`) used for all PKs (`TEXT PRIMARY KEY`), `uuid` crate `v7` feature, replaces `v4` for `since` cursor ordering |
| **Deployment config** | `/etc/maia/config.json`, generated by Nix via `environment.etc`. Parsed into `maia_read::config::File` (every key defaulted, unknown keys an error): `database`, `bind_addr`, paths, `base_currency`, `models`, `tasks`, `statements { root, intake_dir }`, `trading212`, `fx`, `secrets_file`, plus `open_firewall` (read only by Settings). Holds no secrets. No environment variables are read, except XDG/HOME for defaults |
| **Secrets file** | `services.maia.secretsFile`, default `~/.config/maia/secrets.json` (mode 0600, edited by hand, never written by maia). Parsed into `maia_read::config::Secrets`: `sync_api_key`, `models.<id>` (key), `trading212.{api_key,api_secret}`, `mail.{google,microsoft}.{client_id,client_secret}`. Read at start by the server and the desktop; a change needs `systemctl restart maia` and reopening the app |
| **Model chain** | `ai::ModelChain`: a task's ordered list of saved models, each tried until one answers. The result carries the `ModelRef` (`"<id> (<model>)"`) that is stored beside it |
| **Shared database** | `/var/lib/maia/maia.db`, opened by both the `maia` service and the desktop app. Both run as the same user (`services.maia.user`, which must match whoever launches the app), so owner permissions cover both and SQLite's `-wal`/`-shm` sidecars cannot lock either out. A group was tried first and needed a setgid directory plus umask coordination on the GUI binary to avoid the sidecars locking one side out. Nothing chowns what is already there, so an imported database must arrive owned by `user`: `cp` as root leaves it root-owned and SQLite opens read-write |
| **Schema versioning** | `PRAGMA user_version` is the only version signal; migrations are the append-only `MIGRATIONS` list in `sync-server/src/db.rs`. No migrations table. A database newer than the binary (a Nix rollback) is refused. See `context/plans/maia-headless-server.md` |
| **deleted[]** | POST `deleted: string[]` + GET `deleted: string[]` via `deleted_at > since`, soft-delete `UPDATE ... SET deleted_at=server_time` (T02-T03) |
| **Utoipa OpenAPI** | `utoipa 4` + `utoipa-swagger-ui 7` at `/docs` + `/api-docs/openapi.json`, `ApiDoc::openapi()` in `sync-server/src/openapi.rs`, `Bearer` `bearerAuth` |
| **crane** | Nix library for Rust builds, used by `nix/packages.nix`. `buildDepsOnly` produces the shared `cargoArtifacts` target tree; `buildPackage -p <crate>` reuses it. See `context/nix/packaging.md` |
| **crane-tauri** | Third-party layer (`crane-tauri.lib.buildTauriApp`) that drives `cargo tauri` inside crane with `src = ../maia-ui` and `cargoRoot = ../.` (workspace root, because `src-tauri` has a `../../sync-server` path dep) and rewrites `frontendDist` to the built `frontend` drv. Produces `app` and `wrappedApp` |
| **Swagger vendoring** | `SWAGGER_UI_DOWNLOAD_URL = "file://…"` pointing at a `fetchurl`ed copy of GitHub's Swagger UI `v5.17.12` zip plus a `preBuild` (`swaggerZipSetup`) materializing a writable local copy, because Rust `fs::copy` from a read-only store mount panics with EACCES. See `nix/packages.nix` |
