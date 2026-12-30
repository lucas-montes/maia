use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, bail};
use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::{Connection, OptionalExtension, params};

/// A pool of SQLite connections rather than one connection behind a mutex.
///
/// A single shared connection serialises every handler on one lock, so one slow
/// query -- `GET /exercises` scans thousands of rows -- stalls every other
/// request including writes. A pool lets reads proceed alongside each other and
/// keeps a write from queueing behind an unrelated long read.
///
/// The pool is not a licence for concurrent writers: SQLite still serialises
/// them, and `busy_timeout` below is what turns that serialisation into a short
/// wait rather than an immediate "database is locked".
pub type DbPool = Pool<SqliteConnectionManager>;
/// One checked-out connection. Named so callers can take one by value — the
/// pool is one connection wide in tests, so a function that opens its own must
/// be handed the caller's to drop first.
pub type DbConnection = r2d2::PooledConnection<SqliteConnectionManager>;

/// Connections held open. Enough to let every core handle a request at once
/// without keeping idle connections around indefinitely after a burst.
const POOL_SIZE: u32 = 8;

pub fn init_db(path: &Path) -> anyhow::Result<DbPool> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    // An in-memory database exists only for the life of its own connection, so
    // the pool is pinned to exactly one and never idles it out. Handing out two
    // would give each caller a different empty schema.
    if path.as_os_str() == ":memory:" {
        let pool = Pool::builder()
            .max_size(1)
            .min_idle(Some(1))
            .idle_timeout(None)
            .build(SqliteConnectionManager::memory())
            .map_err(|e| anyhow::anyhow!("building in-memory pool: {e}"))?;
        let conn = pool.get()?;
        migrate(&conn)?;
        return Ok(pool);
    }

    // The pragmas have to be attached to the manager, not applied once at startup:
    // r2d2 opens further connections as the pool grows, and a connection created
    // without them would fail with "database is locked" the first time it
    // collided with a writer instead of waiting its turn.
    let manager = SqliteConnectionManager::file(path).with_init(|conn| {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA busy_timeout = 10000;
             PRAGMA synchronous = NORMAL;",
        )
    });
    let pool = Pool::builder()
        .max_size(POOL_SIZE)
        .connection_timeout(std::time::Duration::from_secs(10))
        .build(manager)
        .map_err(|e| anyhow::anyhow!("opening database at {}: {e}", path.display()))?;

    // Migrate once on a borrowed connection before the pool is handed out. Every
    // pooled connection sees the same file, so running it once is enough.
    {
        let conn = pool.get()?;
        migrate(&conn)?;
    }

    Ok(pool)
}

pub fn init_memory() -> anyhow::Result<DbPool> {
    init_db(Path::new(":memory:"))
}

// ---------------------------------------------------------------------------
// Schema migrations
//
// The schema is embedded in this binary, so the binary *is* the schema
// authority. `PRAGMA user_version` records which step has been applied and is
// the only version signal; there is no separate migrations table.
//
// To add a migration: append an entry to `MIGRATIONS` with the next version and
// bump `LATEST_VERSION` to match. Never edit or renumber an existing entry.
// ---------------------------------------------------------------------------

/// How many pre-migration snapshots to retain under `<db_dir>/snapshots`.
const SNAPSHOT_KEEP: usize = 10;

/// One step in the schema history.
///
/// `Guarded` exists because SQLite has no `ALTER TABLE ... ADD COLUMN IF NOT
/// EXISTS`, so a column addition has to be conditional in Rust. Holding it as a
/// normal step keeps it versioned, ordered and transactional instead of
/// re-running on every boot.
pub enum Step {
    /// Executed as a single batch.
    Sql(&'static str),
    /// Runs inside the same transaction as any other step.
    Guarded(fn(&Connection) -> anyhow::Result<()>),
}

/// Ordered, append-only schema history. Each version is the `user_version` the
/// step leaves behind.
pub const MIGRATIONS: &[(i64, Step)] = &[
    // The original boot-time DDL, verbatim. Every statement is `IF NOT EXISTS`,
    // so replaying it over a database created before versioning existed is a
    // no-op for tables it already has *and* creates the ones it is missing.
    (1, Step::Sql(V1_SCHEMA)),
    // `receipts` columns that shipped after the v1 DDL was frozen. Existing
    // databases need the `ALTER` because the `CREATE TABLE IF NOT EXISTS`
    // receipts statement in v1 leaves an already-present table untouched.
    (2, Step::Guarded(add_receipt_columns)),
    // `meal_ingredients` was superseded by the `foods` / `food_ingredients` /
    // `meal_foods` layer and nothing on the server reads it any more.
    (3, Step::Sql("DROP TABLE IF EXISTS meal_ingredients;")),
    // The Experiments feature was removed end to end. Its tables only carried
    // rows no client can display or push any more, so drop them rather than
    // leaving dead data in every synced database. Children first: they hold
    // the foreign keys pointing at `experiments`.
    (
        4,
        Step::Sql(
            "DROP TABLE IF EXISTS experiment_checkins;\n\
             DROP TABLE IF EXISTS experiment_tags;\n\
             DROP TABLE IF EXISTS task_experiments;\n\
             DROP TABLE IF EXISTS experiment_goals;\n\
             DROP TABLE IF EXISTS experiment_notes;\n\
             DROP TABLE IF EXISTS experiments;",
        ),
    ),
    // Older seeds copied `body_part` (`Chest`, `Thighs`, …) into
    // `exercise_type`. The phone only understands `cardio` and
    // `weightlifting`, and rendered every other value as cardio. Normalize
    // the stored value without touching `updated_at`: bumping it would make
    // every phone re-pull the whole 3,800-row catalogue.
    (
        5,
        Step::Sql(
            "UPDATE exercises\n\
             SET exercise_type = CASE\n\
                 WHEN lower(coalesce(exercise_type, '')) = 'cardio'\n\
                   OR lower(coalesce(body_part, '')) LIKE '%cardio%' THEN 'cardio'\n\
                 ELSE 'weightlifting'\n\
             END\n\
             WHERE exercise_type IS NULL\n\
                OR exercise_type NOT IN ('cardio', 'weightlifting');",
        ),
    ),
    // A recipe's final weight after cooking. Cooking moves water in or out of
    // the batch without changing its calories, so clients use this as the
    // per-100g denominator. NULL means "use the raw component sum", which is
    // exactly what every existing recipe already does.
    (6, Step::Guarded(add_food_cooked_weight)),
    // Bank/statement staging. One row per statement section (or per monthly
    // brokerage feed bucket), with its lines staged separately so the user can
    // review and import them explicitly. `accounts` gains the provider identity
    // that lets a statement resolve to the same budget account across imports.
    (7, Step::Guarded(add_statement_schema)),
    // The Chrome extension's page capture needs somewhere to put the
    // captured HTML; `content_path` points at a file under `url_content/`
    // alongside the database, mirroring how receipt pictures are stored.
    (8, Step::Guarded(add_url_content_path)),
    // The due-task desktop notifier (`notifier::tick`) needs a persisted
    // marker so a service restart does not replay every already-overdue task
    // as a fresh `notify-send` call. Server-only: `pull_tasks` selects an
    // explicit column list that omits it, so a phone never sees or clears it.
    (9, Step::Guarded(add_task_notified_at)),
    // A price observation can be backed by a page the user found it on (e.g. a
    // supermarket's online catalogue), kept for reference. Per-observation, not
    // per-ingredient: the link belongs to the specific price, not to the
    // ingredient as a permanent attribute. Never auto-fetched.
    (10, Step::Guarded(add_ingredient_price_source_url)),
    // Financial scenario simulations: named, saved "what if" projections over
    // the real transaction history. `assumptions_json` holds a JSON blob
    // (shape owned by `crate::finance_scenarios::Assumptions`), the same
    // store-as-text convention `receipts.parsed_json` already uses. Brand new
    // table, so a plain `CREATE TABLE IF NOT EXISTS` needs no guard.
    (
        11,
        Step::Sql(
            "CREATE TABLE IF NOT EXISTS finance_scenarios (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                assumptions_json TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL DEFAULT 0,
                deleted_at INTEGER
            );",
        ),
    ),
    // A `duplicate` entry means another statement holds the same content. The
    // lookup that marks one only honours a live statement, but an entry marked
    // that way keeps the verdict it was given — so an entry whose claimer was
    // since discarded stays unimportable for good. This releases those
    // entries: they go back to `pending`, with the claim cleared, and the
    // statements that held them are refreshed.
    (
        12,
        Step::Guarded(crate::statements::store::release_stale_duplicates),
    ),
    // The account tree. A root is the institution a set of accounts belongs to
    // — Crédit Agricole, Firstrade — and its leaves are the accounts
    // themselves; a root's balance is the sum of its leaves. Roots are
    // server-only: the phone never sees them.
    (13, Step::Guarded(add_account_roots)),
    // Trades. A trade is booked as a transfer between a broker's cash and
    // securities accounts, at the cash it moved; this table says what that
    // transfer bought or sold, so positions can be derived from it. One row
    // per transaction, gone with it. Server-only, like the account roots: the
    // phone sees the transfer, never this table, and a transaction with no
    // row here is an ordinary movement.
    (
        14,
        Step::Sql(
            "CREATE TABLE IF NOT EXISTS trades (
                transaction_id TEXT PRIMARY KEY
                    REFERENCES transactions(id) ON DELETE CASCADE,
                side TEXT NOT NULL CHECK (side IN ('buy', 'sell')),
                symbol TEXT NOT NULL,
                quantity REAL,
                price REAL,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_trades_symbol ON trades(symbol);",
        ),
    ),
    // What a securities account held before the trades the statements show:
    // an export rarely reaches back to the first purchase, so a sale can take
    // shares no booked trade bought. The user states the holding and what it
    // cost as of a day; positions start from it and count only the trades
    // after. One per account and symbol, gone with the account. Server-only.
    (
        15,
        Step::Sql(
            "CREATE TABLE IF NOT EXISTS opening_positions (
                account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
                symbol TEXT NOT NULL,
                quantity REAL NOT NULL,
                cost_basis REAL NOT NULL,
                as_of INTEGER NOT NULL,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (account_id, symbol)
            );",
        ),
    ),
    // Receipt matching (context/receipts/matching.md). A store learns
    // what identifies it — brand, legal name, country, tax and VAT numbers,
    // address — so two shops of one chain in two countries stay two stores;
    // the phone's store push names its columns, so it never touches these.
    // A receipt records the store it is from and how its store and its
    // transaction were decided (`auto`, `ai`, `manual`). The matchers learn
    // the names a store is printed under, remember what an undo rejected, and
    // log every change a receipt made, so the receipt's page can open, edit
    // and undo each one. All server-only.
    (
        16,
        Step::Guarded(add_receipt_matching),
    ),
    // What a receipt line is: the ingredient a printed name (or article code)
    // stands for at one store, learned from each match, and which line of which
    // receipt recorded which price. Server-only.
    (
        17,
        Step::Sql(
            "CREATE TABLE IF NOT EXISTS product_aliases (
                store_id TEXT NOT NULL REFERENCES stores(id) ON DELETE CASCADE,
                printed TEXT NOT NULL,
                ingredient_id TEXT NOT NULL REFERENCES ingredients(id) ON DELETE CASCADE,
                package_grams REAL,
                source TEXT NOT NULL,
                receipt_id TEXT,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (store_id, printed)
            );
            CREATE TABLE IF NOT EXISTS receipt_line_matches (
                receipt_id TEXT NOT NULL REFERENCES receipts(id) ON DELETE CASCADE,
                line INTEGER NOT NULL,
                printed TEXT NOT NULL,
                ingredient_id TEXT NOT NULL REFERENCES ingredients(id) ON DELETE CASCADE,
                ingredient_price_id TEXT REFERENCES ingredient_prices(id) ON DELETE SET NULL,
                source TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                PRIMARY KEY (receipt_id, line)
            );
            CREATE INDEX IF NOT EXISTS idx_receipt_line_matches_price ON receipt_line_matches(ingredient_price_id);",
        ),
    ),
    // Which model produced a reading or a proposal, now that more than one can
    // be configured and a task falls back through several: `receipts` keeps
    // the model that read it, `receipt_effects` the model an accepted AI
    // proposal came from. Both `"<id> (<provider model>)"`. Server-only.
    (18, Step::Guarded(add_model_provenance)),
    // Energy cost of each exercise (MET), so a workout can be turned into
    // calories burned. Catalogue rows are filled from `met::met_for`;
    // user-created rows (no `body_part`) stay NULL. The filled rows get a new
    // `updated_at` on purpose: that is the only way phones pull the value, at
    // the cost of one catalogue re-pull.
    (19, Step::Guarded(add_exercise_met)),
    // A recipe batch the user marked as finished on the phone. Separate from
    // `archived_at` (delete): a finished recipe stays listed with its eaten
    // bar and only leaves the meal picker. NULL = not marked.
    (20, Step::Guarded(add_food_finished_at)),
    // Every model call made to read a receipt, usable or not, so models and
    // prompts can be compared (`receipt_readings`). Server-only.
    // `receipts.parsed_json` stays the current reading.
    (
        21,
        Step::Sql(
            "CREATE TABLE IF NOT EXISTS receipt_readings (
                id TEXT PRIMARY KEY,
                receipt_id TEXT NOT NULL REFERENCES receipts(id) ON DELETE CASCADE,
                run_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                cause TEXT NOT NULL,
                model_id TEXT NOT NULL,
                provider TEXT NOT NULL,
                model TEXT NOT NULL,
                outcome TEXT NOT NULL,
                error TEXT,
                raw_text TEXT,
                parsed_json TEXT,
                checks_json TEXT,
                duration_ms INTEGER NOT NULL,
                input_tokens INTEGER,
                output_tokens INTEGER,
                thought_tokens INTEGER,
                prompt_hash TEXT NOT NULL,
                schema_hash TEXT NOT NULL,
                image_bytes INTEGER NOT NULL,
                image_mime TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_receipt_readings_receipt ON receipt_readings(receipt_id, created_at);",
        ),
    ),
    // When the user confirmed a receipt, which locks it (`receipt_confirm`).
    // NULL = still to review, which is what every older receipt is, archived
    // or not: archiving never meant it was checked.
    (22, Step::Guarded(add_receipt_confirmed_at)),
    // What the model read, kept when the user corrects it (`matching::correct`).
    // NULL = the current reading is the model's own.
    (23, Step::Guarded(add_receipt_model_json)),
    // Outlook and Gmail accounts, their mail, and which tasks are their events
    // (`context/plans/mail-and-calendar-accounts.md`). Server-only: none of it
    // is on the phone sync surface, so a row that goes is deleted rather than
    // tombstoned, and an account's mail cascades with it. The tasks themselves do
    // sync, like any task. Tokens are never stored here.
    (24, Step::Sql(MAIL_AND_CALENDAR_SCHEMA)),
    // A task changed on the desktop, as the phone last saw it, so that a push
    // from a phone that has not pulled the change cannot undo it
    // (`handlers::tasks`). Server-only.
    (
        25,
        Step::Sql(
            "CREATE TABLE IF NOT EXISTS task_phone_rows (
                task_id TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
                row_json TEXT NOT NULL
            );",
        ),
    ),
    // When a phone last finished a sync, for the desktop to show. One row.
    // Server-only.
    (
        26,
        Step::Sql(
            "CREATE TABLE IF NOT EXISTS phone_sync (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                last_at INTEGER NOT NULL
            );",
        ),
    ),
    // Models that failed in a way that repeats are skipped for a while
    // (`ai::health`), and a restart remembers it (`model_health`). Each
    // reading records the fields it is missing, to decide whether a better
    // model reads the receipt again (`receipt_readings.missing_json`).
    // Server-only. context/receipts/reading.md.
    (27, Step::Guarded(add_model_health)),
    // Every model call made to read a statement PDF, usable or not, with the
    // model's JSON, so readings can be compared and one chosen
    // (`statement_readings`). Keyed by the file's `source_hash`: a reading
    // exists before its statement does. Server-only.
    (
        28,
        Step::Sql(
            "CREATE TABLE IF NOT EXISTS statement_readings (
                id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                source_hash TEXT NOT NULL,
                reader TEXT NOT NULL,
                run_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                cause TEXT NOT NULL,
                model_id TEXT NOT NULL,
                provider TEXT NOT NULL,
                model TEXT NOT NULL,
                outcome TEXT NOT NULL,
                error TEXT,
                raw_text TEXT,
                parsed_json TEXT,
                checks_json TEXT,
                input_text TEXT NOT NULL,
                duration_ms INTEGER NOT NULL,
                input_tokens INTEGER,
                output_tokens INTEGER,
                thought_tokens INTEGER,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_statement_readings_hash ON statement_readings(source_hash, created_at);
            -- Where reading each document stands (`reads::machine`). `key` is the
            -- receipt id, or a statement file's `source_hash`. A receipt's current
            -- reading is `receipts.parsed_json`; a statement's is `current_json`.
            CREATE TABLE IF NOT EXISTS document_reads (
                kind TEXT NOT NULL CHECK (kind IN ('receipt', 'statement')),
                key TEXT NOT NULL,
                state TEXT NOT NULL CHECK (state IN ('queued', 'reading', 'escalating', 'rereading', 'settled', 'needs_review', 'failed', 'locked')),
                current_reading_id TEXT,
                current_json TEXT,
                reader TEXT,
                requested_model TEXT,
                last_error TEXT,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (kind, key)
            );",
        ),
    ),
    // What a shop sells, as its receipts print it, food or not: `products`,
    // found by `product_keys` (which replace `product_aliases`), seen on
    // receipts (`product_sightings`), with where each value came from
    // (`product_facts`). Server-only. context/receipts/products.md.
    (29, Step::Guarded(add_products)),
    // Models, each task's routes and field trust, edited from the desktop;
    // Nix only seeds the models. context/receipts/reading.md.
    (30, Step::Sql(V30_AI_SETUP)),
    // The phone's body profile (age, sex, body fat, activity level), one row,
    // pushed by the phone so the server can work out BMR and TDEE the way the
    // phone does. context/energy.md.
    (
        31,
        Step::Sql(
            "CREATE TABLE IF NOT EXISTS profile (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                age INTEGER,
                age_set_at INTEGER,
                sex TEXT,
                body_fat_percent REAL,
                track_body_fat INTEGER NOT NULL DEFAULT 0,
                activity_level TEXT,
                updated_at INTEGER NOT NULL
            );",
        ),
    ),
    // Which part of a route each reading attempt was: `read` (one model),
    // `ocr` or `extract` (the two steps of a two-step route).
    (32, Step::Guarded(add_reading_steps)),
    // What went wrong with the models, kept `error_retention_days`, then
    // pruned with the failed reading attempts. context/receipts/reading.md.
    (33, Step::Sql(V33_MODEL_ERRORS)),
    // The phone's backups as a history (`phone_backups`, one row per kept
    // file) and `app_settings` for small values that are not about models,
    // such as how many backups are kept. src/phone_backups.rs.
    (34, Step::Sql(V34_PHONE_BACKUPS)),
    // Reading strategies: named lists of routes with a logic (first, every,
    // until complete), which replace the reading pipelines and escalation.
    // context/receipts/reading.md.
    (35, Step::Guarded(add_reading_strategies)),
    // Instruments: the securities held, as their own records. A trade and an
    // opening position point at one; income is tied to one. Server-only.
    // context/statements/trades.md#instruments.
    (36, Step::Guarded(add_instruments)),
    // Scheduled reading and the day's cloud budget: the calls each day per
    // model, what the scheduled reading tried per document and strategy, and
    // its runs. Server-only. context/receipts/reading.md#scheduled-reading.
    (37, Step::Sql(V37_SCHEDULED_READING)),
    // Daily cloud limits per service and per model instead of one for all:
    // each call's service is counted, a model may have its own limit.
    // Server-only. context/receipts/reading.md#the-days-cloud-budget.
    (38, Step::Guarded(limit_per_service_and_model)),
    // Why the last read failed, structured (`document_reads.last_failure`),
    // and why matching failed (`receipts.match_error`). Server-only.
    // context/receipts/reading.md#issues.
    (39, Step::Guarded(structured_failures)),
    // The event log: every change and signal, append-only, written in the
    // same transaction as the change; and a cursor per consumer. Server-only.
    // src/events/mod.rs.
    (40, Step::Sql(V40_EVENTS)),
    // The history from before the event log: one change event per receipt
    // effect and per product fact, at its own time and with its id.
    (41, Step::Sql(V41_BACKFILL_EVENTS)),
    // Workflows (triggers + conditions + steps) and their runs. Server-only.
    // src/workflows/.
    (42, Step::Sql(V42_WORKFLOWS)),
    // The scheduled reading becomes the seeded workflow "Read what is left":
    // its window and strategies from `ai_settings`, its runs copied from
    // `scheduled_runs`, which goes, with the schedule's settings.
    (43, Step::Guarded(scheduled_reading_as_a_workflow)),
    (44, Step::Guarded(reading_on_arrival_as_a_workflow)),
    // Package sizes: on sightings, and a product's as an amount and a unit
    // (`package_grams` becomes `package_amount`), filled from the sightings.
    (45, Step::Guarded(package_sizes)),
    // What a matcher proposes and the user accepts or rejects
    // (`crate::suggestions`).
    (46, Step::Sql(V46_SUGGESTIONS)),
    // Open Food Facts searches by query, kept a while (`crate::openfoodfacts`).
    (47, Step::Sql(V47_OPENFOODFACTS_SEARCHES)),
];

/// v47: what an Open Food Facts search answered, by its query, so a name is
/// not searched again while the answer is fresh.
const V47_OPENFOODFACTS_SEARCHES: &str = "
CREATE TABLE IF NOT EXISTS openfoodfacts_searches (
    query TEXT PRIMARY KEY,
    response_json TEXT NOT NULL,
    fetched_at INTEGER NOT NULL
);
";

/// v46: suggestions. One open suggestion per (kind, target, value); a
/// rejected one stays, so it is never written again.
const V46_SUGGESTIONS: &str = "
CREATE TABLE IF NOT EXISTS suggestions (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    target_table TEXT NOT NULL,
    target_id TEXT NOT NULL,
    value_json TEXT NOT NULL,
    confidence REAL,
    reason TEXT,
    origin TEXT NOT NULL CHECK (origin IN ('rule', 'likeness', 'model', 'openfoodfacts')),
    model TEXT,
    fingerprint TEXT,
    state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'accepted', 'rejected', 'stale')),
    run_id TEXT,
    created_at INTEGER NOT NULL,
    decided_at INTEGER
);
CREATE UNIQUE INDEX IF NOT EXISTS suggestions_one_open
    ON suggestions (kind, target_table, target_id, value_json) WHERE state = 'open';
CREATE INDEX IF NOT EXISTS suggestions_by_state ON suggestions (state, kind, created_at);
CREATE INDEX IF NOT EXISTS suggestions_by_target ON suggestions (target_table, target_id);
CREATE INDEX IF NOT EXISTS suggestions_by_fingerprint ON suggestions (fingerprint) WHERE fingerprint IS NOT NULL;
";

/// v42: `workflows` (each list is JSON: `triggers_json`, `conditions_json`,
/// `steps_json`; `seeded` marks one the server made) and `workflow_runs`
/// (`event_from`..`event_to`: the `events` it handles; `tries` so far).
/// A workflow's cursor is its `event_cursors` row, `workflow:<id>`.
const V42_WORKFLOWS: &str = "
CREATE TABLE IF NOT EXISTS workflows (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    triggers_json TEXT NOT NULL DEFAULT '[]',
    conditions_json TEXT NOT NULL DEFAULT '[]',
    steps_json TEXT NOT NULL DEFAULT '[]',
    settings_json TEXT NOT NULL DEFAULT '{}',
    seeded INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS workflow_runs (
    id TEXT PRIMARY KEY,
    workflow_id TEXT NOT NULL REFERENCES workflows(id) ON DELETE CASCADE,
    trigger TEXT NOT NULL,
    event_from INTEGER,
    event_to INTEGER,
    started_at INTEGER NOT NULL,
    ended_at INTEGER,
    state TEXT NOT NULL CHECK (state IN ('running', 'done', 'failed', 'cancelled')),
    tries INTEGER NOT NULL DEFAULT 1,
    summary_json TEXT,
    error TEXT
);
CREATE INDEX IF NOT EXISTS idx_workflow_runs_workflow ON workflow_runs(workflow_id, started_at);
";

/// v41: `receipt_effects` and `product_facts` as change events, oldest first.
/// A product's first name is `product.created`, a merge `product.merged`.
/// `INSERT OR IGNORE` on the shared id, so a row is never in twice.
const V41_BACKFILL_EVENTS: &str = "
INSERT OR IGNORE INTO events (id, at, kind, class, subject_table, subject_id, actor_kind, actor,
                              before_json, after_json, data_json, undone_at)
SELECT id, at, kind, 'change', subject_table, subject_id, actor_kind, actor,
       before_json, after_json, data_json, undone_at
  FROM (
    SELECT e.id, e.created_at AS at, 'receipt.effect' AS kind,
           'receipts' AS subject_table, e.receipt_id AS subject_id,
           CASE e.source WHEN 'manual' THEN 'user' WHEN 'ai' THEN 'model'
                         WHEN 'auto' THEN 'rule' ELSE 'system' END AS actor_kind,
           CASE WHEN e.source IN ('manual', 'ai', 'auto') THEN e.model ELSE e.source END AS actor,
           e.before_json, e.after_json,
           json_object('effect', e.kind, 'targetTable', e.target_table,
                       'targetId', e.target_id, 'line', e.line) AS data_json,
           e.undone_at, e.rowid AS n
      FROM receipt_effects e
    UNION ALL
    SELECT f.id, f.created_at,
           CASE WHEN f.field = 'merged' THEN 'product.merged'
                WHEN f.field = 'name' AND f.created_at = p.created_at
                     AND f.rowid = (SELECT min(rowid) FROM product_facts
                                     WHERE product_id = f.product_id AND field = 'name')
                     THEN 'product.created'
                ELSE 'product.changed' END,
           'products', f.product_id,
           CASE f.source WHEN 'manual' THEN 'user' WHEN 'ai' THEN 'model'
                         WHEN 'auto' THEN 'rule' WHEN 'receipt' THEN 'rule' ELSE 'system' END,
           CASE WHEN f.source IN ('manual', 'ai', 'auto', 'receipt') THEN NULL ELSE f.source END,
           NULL, json_object(f.field, f.value),
           json_object('reference', f.reference), NULL, f.rowid
      FROM product_facts f LEFT JOIN products p ON p.id = f.product_id
  )
 ORDER BY at, n;
";

/// v40: `events` (`seq` orders them; `class` `change` is kept, `signal` is
/// pruned) and `event_cursors` (the last `seq` each consumer has handled).
const V40_EVENTS: &str = "
CREATE TABLE IF NOT EXISTS events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    at INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind GLOB '[a-z]*.[a-z]*'),
    class TEXT NOT NULL CHECK (class IN ('change', 'signal')),
    subject_table TEXT,
    subject_id TEXT,
    actor_kind TEXT NOT NULL CHECK (actor_kind IN ('rule', 'model', 'user', 'system')),
    actor TEXT,
    run_id TEXT,
    suggestion_id TEXT,
    before_json TEXT,
    after_json TEXT,
    data_json TEXT,
    undone_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_events_subject ON events(subject_table, subject_id, seq);
CREATE INDEX IF NOT EXISTS idx_events_kind ON events(kind, seq);
CREATE TABLE IF NOT EXISTS event_cursors (
    consumer TEXT PRIMARY KEY,
    last_seq INTEGER NOT NULL
);
";

/// v39: `document_reads.last_failure` (`reads::ReadFailure` as JSON) in place
/// of the text in `last_error`, which is converted: a model's failure is the
/// one its last failed call was recorded with. `receipts.parse_error` becomes
/// the failure's summary. `receipts.match_error`: why matching failed.
fn structured_failures(conn: &Connection) -> anyhow::Result<()> {
    if !column_exists(conn, "receipts", "match_error")? {
        conn.execute_batch("ALTER TABLE receipts ADD COLUMN match_error TEXT")?;
    }
    if !column_exists(conn, "document_reads", "last_failure")? {
        conn.execute_batch("ALTER TABLE document_reads ADD COLUMN last_failure TEXT")?;
    }
    if !column_exists(conn, "document_reads", "last_error")? {
        return Ok(());
    }
    let rows: Vec<(String, String, String)> = conn
        .prepare("SELECT kind, key, last_error FROM document_reads WHERE last_error IS NOT NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (kind, key, text) in rows {
        let (table, column) = match kind.as_str() {
            "receipt" => ("receipt_readings", "receipt_id"),
            _ => ("statement_readings", "source_hash"),
        };
        let mut last = conn.prepare_cached(&format!(
            "SELECT outcome FROM {table} WHERE {column} = ?1 AND model_id = ?2 AND outcome <> 'ok'
              ORDER BY created_at DESC LIMIT 1"
        ))?;
        let failure = crate::reads::ReadFailure::from_text(&text, |model| {
            last.query_row(params![key, model], |r| r.get(0)).ok()
        });
        conn.execute(
            "UPDATE document_reads SET last_failure = ?3 WHERE kind = ?1 AND key = ?2",
            params![kind, key, serde_json::to_string(&failure)?],
        )?;
        if kind == "receipt" {
            conn.execute(
                "UPDATE receipts SET parse_error = ?2 WHERE id = ?1",
                params![key, failure.summary],
            )?;
        }
    }
    conn.execute_batch("ALTER TABLE document_reads DROP COLUMN last_error")?;
    Ok(())
}

/// v38: `ai_call_counts.service` (the host a call went to; rows from before
/// have `''`), `ai_models.calls_per_day` (a model's own limit, `NULL` none),
/// `ai_service_limits` (a service's limit; no row: 20, a `NULL` limit: none),
/// and the one global limit `cloud_calls_per_day` gone.
fn limit_per_service_and_model(conn: &Connection) -> anyhow::Result<()> {
    if !column_exists(conn, "ai_call_counts", "service")? {
        conn.execute_batch(
            "ALTER TABLE ai_call_counts ADD COLUMN service TEXT NOT NULL DEFAULT ''",
        )?;
    }
    if !column_exists(conn, "ai_models", "calls_per_day")? {
        conn.execute_batch("ALTER TABLE ai_models ADD COLUMN calls_per_day INTEGER")?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS ai_service_limits (
            service TEXT PRIMARY KEY,
            calls_per_day INTEGER
        );
        DELETE FROM ai_settings WHERE key = 'cloud_calls_per_day';",
    )?;
    Ok(())
}

/// v37: `ai_call_counts` (calls to cloud models per local day and model),
/// `scheduled_attempts` (a document's scheduled reads with a strategy, as it
/// was: `fingerprint`), `scheduled_runs` (`summary` is JSON), and the
/// defaults: 20 cloud calls a day, 3 tries.
const V37_SCHEDULED_READING: &str = "
CREATE TABLE IF NOT EXISTS ai_call_counts (
    day TEXT NOT NULL,
    model_id TEXT NOT NULL,
    calls INTEGER NOT NULL,
    PRIMARY KEY (day, model_id)
);
CREATE TABLE IF NOT EXISTS scheduled_attempts (
    kind TEXT NOT NULL CHECK (kind IN ('receipt', 'statement')),
    key TEXT NOT NULL,
    strategy_id TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    tries INTEGER NOT NULL,
    last_at INTEGER NOT NULL,
    PRIMARY KEY (kind, key, strategy_id)
);
CREATE TABLE IF NOT EXISTS scheduled_runs (
    id TEXT PRIMARY KEY,
    started_at INTEGER NOT NULL,
    ended_at INTEGER,
    trigger TEXT NOT NULL CHECK (trigger IN ('window', 'manual')),
    summary TEXT
);
CREATE INDEX IF NOT EXISTS idx_scheduled_runs_started ON scheduled_runs(started_at);
INSERT OR IGNORE INTO ai_settings (key, value) VALUES ('cloud_calls_per_day', '20');
INSERT OR IGNORE INTO ai_settings (key, value) VALUES ('schedule_max_tries', '3');
";

/// v36: `instruments` (ticker, ISIN and CUSIP, the last two unique when set),
/// `instrument_aliases` (a ticker as one source prints it),
/// `transaction_instruments` (income tied to its security), and
/// `instrument_id` on `trades` and `opening_positions`, null until resolved.
fn add_instruments(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS instruments (
            id TEXT PRIMARY KEY,
            symbol TEXT,
            isin TEXT,
            cusip TEXT,
            name TEXT,
            currency_code TEXT,
            kind TEXT NOT NULL DEFAULT 'other'
                CHECK (kind IN ('etf', 'stock', 'fund', 'bond', 'other')),
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE UNIQUE INDEX IF NOT EXISTS idx_instruments_isin
            ON instruments(isin) WHERE isin IS NOT NULL;
        CREATE UNIQUE INDEX IF NOT EXISTS idx_instruments_cusip
            ON instruments(cusip) WHERE cusip IS NOT NULL;
        CREATE INDEX IF NOT EXISTS idx_instruments_symbol ON instruments(symbol);
        CREATE TABLE IF NOT EXISTS instrument_aliases (
            source TEXT NOT NULL,
            symbol TEXT NOT NULL,
            instrument_id TEXT NOT NULL REFERENCES instruments(id) ON DELETE CASCADE,
            PRIMARY KEY (source, symbol)
        );
        CREATE TABLE IF NOT EXISTS transaction_instruments (
            transaction_id TEXT PRIMARY KEY
                REFERENCES transactions(id) ON DELETE CASCADE,
            instrument_id TEXT NOT NULL REFERENCES instruments(id) ON DELETE CASCADE
        );
        CREATE INDEX IF NOT EXISTS idx_transaction_instruments_instrument
            ON transaction_instruments(instrument_id);",
    )?;
    for table in ["trades", "opening_positions"] {
        if !column_exists(conn, table, "instrument_id")? {
            // Both names come from the list above, never from input.
            conn.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN instrument_id TEXT REFERENCES instruments(id);
                 CREATE INDEX IF NOT EXISTS idx_{table}_instrument ON {table}(instrument_id);"
            ))?;
        }
    }
    // What was booked before: trades, opening positions and income, read
    // from the lines they were booked from.
    let report = crate::instruments::backfill(conn, server_time_ms())?;
    tracing::info!(
        trades = report.trades,
        openings = report.openings,
        income = report.income,
        "instruments resolved for what was booked"
    );
    for conflict in &report.conflicts {
        tracing::warn!("instrument backfill: {conflict}");
    }
    Ok(())
}

/// v35: `ai_strategies` and their steps; `document_reads.strategy_id` and
/// `steps_done` (a JSON array of step positions), so a restart carries on.
/// The pipelines `receipt_ocr`, `receipt_ocr_better`, `statement_extraction`
/// and `statement_extraction_better` become strategies, and the automatic
/// one per kind reads, then reads with the better models when `escalate` was
/// `auto` (always for statements). Field trust of the better pipeline joins
/// the receipt one; error-log rows of the better tasks join theirs. A read
/// that was escalating or re-reading is queued again.
fn add_reading_strategies(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS ai_strategies (
            id TEXT PRIMARY KEY,
            kind TEXT NOT NULL CHECK (kind IN ('receipt', 'statement')),
            name TEXT NOT NULL,
            logic TEXT NOT NULL CHECK (logic IN ('first', 'every', 'until_complete')),
            position INTEGER NOT NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            UNIQUE (kind, name)
        );
        CREATE TABLE IF NOT EXISTS ai_strategy_steps (
            strategy_id TEXT NOT NULL REFERENCES ai_strategies(id) ON DELETE CASCADE,
            position INTEGER NOT NULL,
            model_id TEXT NOT NULL REFERENCES ai_models(id),
            ocr_model_id TEXT REFERENCES ai_models(id),
            with_picture INTEGER NOT NULL DEFAULT 1,
            PRIMARY KEY (strategy_id, position)
        );",
    )?;
    for column in ["strategy_id", "steps_done"] {
        if !column_exists(conn, "document_reads", column)? {
            conn.execute_batch(&format!(
                "ALTER TABLE document_reads ADD COLUMN {column} TEXT;"
            ))?;
        }
    }
    type Row = (String, Option<String>, bool);
    let routes = |task: &str| -> rusqlite::Result<Vec<Row>> {
        let mut stmt = conn.prepare(
            "SELECT model_id, ocr_model_id, with_picture FROM ai_routes WHERE task = ?1 ORDER BY position",
        )?;
        stmt.query_map([task], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect()
    };
    let now = server_time_ms();
    let mut position = 0;
    let mut add = |kind: &str,
                   name: &str,
                   logic: &str,
                   steps: &[Row]|
     -> rusqlite::Result<String> {
        let id = uuid::Uuid::now_v7().to_string();
        conn.execute(
            "INSERT INTO ai_strategies (id, kind, name, logic, position, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![id, kind, name, logic, position, now],
        )?;
        position += 1;
        for (i, (model, ocr, picture)) in steps.iter().enumerate() {
            conn.execute(
                "INSERT INTO ai_strategy_steps (strategy_id, position, model_id, ocr_model_id, with_picture)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, i as i64, model, ocr, picture],
            )?;
        }
        Ok(id)
    };
    let escalate = conn
        .query_row(
            "SELECT value FROM ai_settings WHERE key = 'receipt_escalate'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .unwrap_or_else(|| "auto".into());
    let already: i64 = conn.query_row("SELECT count(*) FROM ai_strategies", [], |r| r.get(0))?;
    if already == 0 {
        for (kind, first, better, escalates, key) in [
            (
                "receipt",
                "receipt_ocr",
                "receipt_ocr_better",
                escalate == "auto",
                "receipt_strategy",
            ),
            (
                "statement",
                "statement_extraction",
                "statement_extraction_better",
                true,
                "statement_strategy",
            ),
        ] {
            let (first, better) = (routes(first)?, routes(better)?);
            let read = (!first.is_empty())
                .then(|| add(kind, "Usual models", "first", &first))
                .transpose()?;
            if !better.is_empty() {
                add(kind, "Better models", "first", &better)?;
            }
            let singles: Vec<Row> = first.iter().filter(|r| r.1.is_none()).cloned().collect();
            if kind == "receipt" && singles.len() > 1 {
                add(kind, "Every usual model", "every", &singles)?;
            }
            let automatic = if escalates && !first.is_empty() && !better.is_empty() {
                let both: Vec<Row> = first.iter().chain(&better).cloned().collect();
                Some(add(
                    kind,
                    "Usual, then better models",
                    "until_complete",
                    &both,
                )?)
            } else {
                read
            };
            if let Some(id) = automatic {
                conn.execute(
                    "INSERT INTO ai_settings (key, value) VALUES (?1, ?2)
                     ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                    params![key, id],
                )?;
            }
        }
    }
    conn.execute_batch(
        "INSERT INTO ai_field_trust (task, field_group, position, model_id)
           SELECT 'receipt_ocr', b.field_group, 1000 + b.position, b.model_id
             FROM ai_field_trust b
            WHERE b.task = 'receipt_ocr_better'
              AND NOT EXISTS (SELECT 1 FROM ai_field_trust o
                               WHERE o.task = 'receipt_ocr' AND o.field_group = b.field_group
                                 AND o.model_id = b.model_id);
         DELETE FROM ai_field_trust WHERE task = 'receipt_ocr_better';
         UPDATE model_errors SET task = 'receipt_ocr' WHERE task = 'receipt_ocr_better';
         UPDATE model_errors SET task = 'statement_extraction' WHERE task = 'statement_extraction_better';
         DELETE FROM ai_routes WHERE task IN
            ('receipt_ocr', 'receipt_ocr_better', 'statement_extraction', 'statement_extraction_better');
         DELETE FROM ai_settings WHERE key = 'receipt_escalate';
         UPDATE document_reads SET state = 'queued' WHERE state IN ('escalating', 'rereading');",
    )?;
    Ok(())
}

/// v34: `phone_backups` (`tables` is `{table: rows}` as JSON, null when the
/// backup could not be read, then `error` says why) and `app_settings`.
const V34_PHONE_BACKUPS: &str = "
CREATE TABLE IF NOT EXISTS phone_backups (
    id TEXT PRIMARY KEY,
    received_at INTEGER NOT NULL,
    file TEXT NOT NULL,
    bytes INTEGER NOT NULL,
    tables TEXT,
    settings INTEGER,
    error TEXT
);
CREATE INDEX IF NOT EXISTS idx_phone_backups_time ON phone_backups(received_at);
CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

/// v33: the error log (`model_errors`). `kind` is an `ai::Failure`, `check` or
/// `cleaned`; `field` the check or field; `source` `receipt:<id>` or
/// `statement:<source>`.
const V33_MODEL_ERRORS: &str = "
CREATE TABLE IF NOT EXISTS model_errors (
    id TEXT PRIMARY KEY,
    created_at INTEGER NOT NULL,
    task TEXT NOT NULL,
    model_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    field TEXT,
    seen TEXT,
    detail TEXT NOT NULL,
    source TEXT,
    reading_id TEXT
);
CREATE INDEX IF NOT EXISTS idx_model_errors_time ON model_errors(created_at);
CREATE INDEX IF NOT EXISTS idx_receipt_readings_time ON receipt_readings(created_at);
";

/// v32: `receipt_readings.step`, which part of a route an attempt was.
fn add_reading_steps(conn: &Connection) -> anyhow::Result<()> {
    if !column_exists(conn, "receipt_readings", "step")? {
        conn.execute_batch(
            "ALTER TABLE receipt_readings ADD COLUMN step TEXT NOT NULL DEFAULT 'read';",
        )?;
    }
    Ok(())
}

/// v30: models and pipelines. `ai_routes.ocr_model_id` makes a two-step route
/// (transcribe, then fill the schema); `ai_field_trust` orders the models per
/// group of fields; `ai_settings` holds small values such as whether the
/// pipelines were seeded.
const V30_AI_SETUP: &str = "
CREATE TABLE IF NOT EXISTS ai_models (
    id TEXT PRIMARY KEY,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    base_url TEXT,
    vision INTEGER NOT NULL DEFAULT 0,
    max_concurrent INTEGER,
    requests_per_minute INTEGER,
    enabled INTEGER NOT NULL DEFAULT 1,
    origin TEXT NOT NULL DEFAULT 'user',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS ai_routes (
    task TEXT NOT NULL,
    position INTEGER NOT NULL,
    model_id TEXT NOT NULL REFERENCES ai_models(id),
    ocr_model_id TEXT REFERENCES ai_models(id),
    with_picture INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (task, position)
);
CREATE TABLE IF NOT EXISTS ai_field_trust (
    task TEXT NOT NULL,
    field_group TEXT NOT NULL,
    position INTEGER NOT NULL,
    model_id TEXT NOT NULL REFERENCES ai_models(id) ON DELETE CASCADE,
    PRIMARY KEY (task, field_group, position)
);
CREATE TABLE IF NOT EXISTS ai_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

/// v29: products. Each learned name becomes a product linked to its ingredient
/// (a code learned from the same receipt for the same ingredient joins it),
/// every read receipt with a store gets its sightings, and `product_aliases`
/// goes.
fn add_products(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS products (
            id TEXT PRIMARY KEY,
            store_id TEXT NOT NULL REFERENCES stores(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            brand TEXT,
            barcode TEXT,
            category TEXT,
            package_grams REAL,
            ingredient_id TEXT REFERENCES ingredients(id) ON DELETE SET NULL,
            link_source TEXT,
            ignored_at INTEGER,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            deleted_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_products_store ON products(store_id);
        CREATE INDEX IF NOT EXISTS idx_products_ingredient ON products(ingredient_id);
        CREATE TABLE IF NOT EXISTS product_keys (
            store_id TEXT NOT NULL REFERENCES stores(id) ON DELETE CASCADE,
            key TEXT NOT NULL,
            product_id TEXT NOT NULL REFERENCES products(id) ON DELETE CASCADE,
            receipt_id TEXT,
            created_at INTEGER NOT NULL,
            PRIMARY KEY (store_id, key)
        );
        CREATE INDEX IF NOT EXISTS idx_product_keys_product ON product_keys(product_id);
        CREATE TABLE IF NOT EXISTS product_sightings (
            receipt_id TEXT NOT NULL REFERENCES receipts(id) ON DELETE CASCADE,
            line INTEGER NOT NULL,
            product_id TEXT NOT NULL REFERENCES products(id) ON DELETE CASCADE,
            printed TEXT NOT NULL,
            quantity REAL,
            unit TEXT,
            unit_price REAL,
            price REAL NOT NULL,
            currency TEXT NOT NULL,
            seen_at INTEGER NOT NULL,
            created_at INTEGER NOT NULL,
            PRIMARY KEY (receipt_id, line)
        );
        CREATE INDEX IF NOT EXISTS idx_product_sightings_product ON product_sightings(product_id, seen_at);
        CREATE TABLE IF NOT EXISTS product_facts (
            id TEXT PRIMARY KEY,
            product_id TEXT NOT NULL REFERENCES products(id) ON DELETE CASCADE,
            field TEXT NOT NULL,
            value TEXT,
            source TEXT NOT NULL,
            reference TEXT,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_product_facts_product ON product_facts(product_id, field);",
    )?;
    let now = server_time_ms();
    if table_exists(conn, "product_aliases")? {
        use crate::matching::catalog;
        type Alias = (
            String,
            String,
            String,
            Option<f64>,
            String,
            Option<String>,
            i64,
        );
        let aliases: Vec<Alias> = conn
            .prepare(
                "SELECT store_id, printed, ingredient_id, package_grams, source, receipt_id, created_at
                 FROM product_aliases ORDER BY printed LIKE 'code:%', created_at",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?
            .collect::<Result<_, _>>()?;
        // (store, ingredient, receipt) → the product its name made.
        let mut made: std::collections::HashMap<(String, String, Option<String>), String> =
            Default::default();
        for (store, key, ingredient, grams, source, receipt, created_at) in aliases {
            let joins = key
                .starts_with("code:")
                .then(|| made.get(&(store.clone(), ingredient.clone(), receipt.clone())))
                .flatten()
                .cloned();
            let product = match joins {
                Some(p) => p,
                None => {
                    // The line as printed, from the effect that learned it.
                    let printed: Option<String> = conn
                        .query_row(
                            "SELECT json_extract(after_json, '$.printed') FROM receipt_effects
                             WHERE kind = 'product_alias_learned' AND target_id = ?1 ORDER BY created_at DESC LIMIT 1",
                            rusqlite::params![format!("{store}|{key}")],
                            |r| r.get(0),
                        )
                        .optional()?
                        .flatten();
                    let name =
                        printed.unwrap_or_else(|| key.trim_start_matches("code:").to_string());
                    let id = uuid::Uuid::now_v7().to_string();
                    // `package_grams` until v45 renames it.
                    let column = if column_exists(conn, "products", "package_grams")? {
                        "package_grams"
                    } else {
                        "package_amount"
                    };
                    conn.execute(
                        &format!(
                            "INSERT INTO products (id, store_id, name, {column}, ingredient_id, link_source, created_at, updated_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)"
                        ),
                        rusqlite::params![id, store, name, grams, ingredient, source, created_at, now],
                    )?;
                    catalog::insert_fact(
                        conn,
                        &id,
                        "name",
                        Some(&name),
                        catalog::FROM_RECEIPT,
                        receipt.as_deref(),
                        now,
                    )?;
                    made.entry((store.clone(), ingredient.clone(), receipt.clone()))
                        .or_insert_with(|| id.clone());
                    id
                }
            };
            catalog::add_key(conn, &store, &key, &product, receipt.as_deref(), created_at)?;
        }
        let receipts: Vec<(String, String)> = conn
            .prepare(
                "SELECT id, parsed_json FROM receipts
                 WHERE deleted_at IS NULL AND parsed = 1 AND parsed_json IS NOT NULL AND store_id IS NOT NULL ORDER BY created_at",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        for (id, json) in receipts {
            if let Ok(reading) = serde_json::from_str::<crate::receipt_ocr::ParsedReceipt>(&json) {
                catalog::sight(conn, &id, &reading, now)?;
            }
        }
        conn.execute_batch(
            "UPDATE receipt_effects SET target_table = 'product_keys' WHERE target_table = 'product_aliases';
             DROP TABLE product_aliases;",
        )?;
    }
    Ok(())
}

/// v27: `model_health`, `receipt_readings.missing_json`.
fn add_model_health(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS model_health (
            model_id TEXT PRIMARY KEY,
            state TEXT NOT NULL CHECK (state IN ('ok', 'cooling', 'disabled')),
            failure TEXT,
            last_error TEXT,
            consecutive INTEGER NOT NULL DEFAULT 0,
            cooling_until INTEGER,
            key_hash TEXT,
            updated_at INTEGER NOT NULL
        );",
    )?;
    if !column_exists(conn, "receipt_readings", "missing_json")? {
        conn.execute_batch("ALTER TABLE receipt_readings ADD COLUMN missing_json TEXT")?;
    }
    Ok(())
}

/// v24. Times are epoch milliseconds.
///
/// `mail_labels` are the provider's own (Gmail labels, Outlook categories) and
/// have nothing to do with `tags`.
///
/// `mail_cursors` is a table because Graph hands out one delta cursor per
/// folder, where Gmail has one for the whole mailbox.
///
/// A calendar event is a task. `task_events` only says which provider event a
/// task was synced from; an event made in maia is a plain task without a row
/// here. An event over several days is one task per day, hence `day` in the key.
/// Its account does not cascade: the tasks have to be tombstoned first, or a
/// phone would keep them for good.
const MAIL_AND_CALENDAR_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS mail_accounts (
        id TEXT PRIMARY KEY,
        provider TEXT NOT NULL CHECK (provider IN ('google', 'microsoft')),
        address TEXT NOT NULL COLLATE NOCASE,
        status TEXT NOT NULL DEFAULT 'connected' CHECK (status IN ('connected', 'reconnect')),
        last_sync_at INTEGER,
        last_error TEXT,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        UNIQUE (provider, address)
    );
    CREATE TABLE IF NOT EXISTS mail_cursors (
        account_id TEXT NOT NULL REFERENCES mail_accounts(id) ON DELETE CASCADE,
        scope TEXT NOT NULL,
        cursor TEXT NOT NULL,
        PRIMARY KEY (account_id, scope)
    );
    CREATE TABLE IF NOT EXISTS mail_messages (
        id TEXT PRIMARY KEY,
        account_id TEXT NOT NULL REFERENCES mail_accounts(id) ON DELETE CASCADE,
        external_id TEXT NOT NULL,
        thread_id TEXT,
        folder TEXT NOT NULL CHECK (folder IN ('inbox', 'archive', 'sent', 'drafts', 'spam', 'trash')),
        from_name TEXT,
        from_address TEXT,
        to_json TEXT NOT NULL DEFAULT '[]',
        cc_json TEXT NOT NULL DEFAULT '[]',
        subject TEXT NOT NULL DEFAULT '',
        snippet TEXT NOT NULL DEFAULT '',
        received_at INTEGER NOT NULL,
        is_read INTEGER NOT NULL DEFAULT 0,
        has_attachments INTEGER NOT NULL DEFAULT 0,
        body_text TEXT,
        body_html TEXT,
        body_fetched_at INTEGER,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        UNIQUE (account_id, external_id)
    );
    CREATE INDEX IF NOT EXISTS idx_mail_messages_folder ON mail_messages(folder, received_at);
    CREATE TABLE IF NOT EXISTS mail_labels (
        id TEXT PRIMARY KEY,
        account_id TEXT NOT NULL REFERENCES mail_accounts(id) ON DELETE CASCADE,
        external_id TEXT NOT NULL,
        name TEXT NOT NULL,
        color TEXT,
        UNIQUE (account_id, external_id)
    );
    CREATE TABLE IF NOT EXISTS mail_message_labels (
        message_id TEXT NOT NULL REFERENCES mail_messages(id) ON DELETE CASCADE,
        label_id TEXT NOT NULL REFERENCES mail_labels(id) ON DELETE CASCADE,
        PRIMARY KEY (message_id, label_id)
    );
    CREATE INDEX IF NOT EXISTS idx_mail_message_labels_label ON mail_message_labels(label_id);
    CREATE TABLE IF NOT EXISTS task_events (
        task_id TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
        account_id TEXT NOT NULL REFERENCES mail_accounts(id),
        external_id TEXT NOT NULL,
        day INTEGER NOT NULL,
        UNIQUE (account_id, external_id, day)
    );
";

/// v23: `receipts.model_json`.
fn add_receipt_model_json(conn: &Connection) -> anyhow::Result<()> {
    if !column_exists(conn, "receipts", "model_json")? {
        conn.execute_batch("ALTER TABLE receipts ADD COLUMN model_json TEXT")?;
    }
    Ok(())
}

/// v22: `receipts.confirmed_at`.
fn add_receipt_confirmed_at(conn: &Connection) -> anyhow::Result<()> {
    if !column_exists(conn, "receipts", "confirmed_at")? {
        conn.execute_batch("ALTER TABLE receipts ADD COLUMN confirmed_at INTEGER")?;
    }
    Ok(())
}

/// v20: `foods.finished_at`, the manual "finished" mark on a recipe batch.
fn add_food_finished_at(conn: &Connection) -> anyhow::Result<()> {
    if !column_exists(conn, "foods", "finished_at")? {
        conn.execute_batch("ALTER TABLE foods ADD COLUMN finished_at INTEGER")?;
    }
    Ok(())
}

/// v19: the `exercises.met` column, filled for catalogue rows that lack one.
/// Rows that already have a value (a replay after a walk-back) are left alone.
fn add_exercise_met(conn: &Connection) -> anyhow::Result<()> {
    if !column_exists(conn, "exercises", "met")? {
        conn.execute_batch("ALTER TABLE exercises ADD COLUMN met REAL")?;
    }
    let rows: Vec<(String, Option<String>, Option<String>)> = conn
        .prepare("SELECT id, body_part, equipment FROM exercises WHERE met IS NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let now = server_time_ms();
    let mut update =
        conn.prepare("UPDATE exercises SET met = ?1, updated_at = ?2 WHERE id = ?3")?;
    for (id, body_part, equipment) in rows {
        if let Some(met) = crate::met::met_for(&id, body_part.as_deref(), equipment.as_deref()) {
            update.execute(rusqlite::params![met, now, id])?;
        }
    }
    Ok(())
}

fn add_model_provenance(conn: &Connection) -> anyhow::Result<()> {
    for (table, column) in [("receipts", "parsed_model"), ("receipt_effects", "model")] {
        if !column_exists(conn, table, column)? {
            // Both names come from the list above, never from input.
            conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} TEXT"))?;
        }
    }
    Ok(())
}

const RECEIPT_MATCHING_TABLES: &str = "CREATE TABLE IF NOT EXISTS store_aliases (
                alias TEXT PRIMARY KEY,
                store_id TEXT NOT NULL REFERENCES stores(id) ON DELETE CASCADE,
                source TEXT NOT NULL,
                receipt_id TEXT,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_store_aliases_store ON store_aliases(store_id);
            CREATE TABLE IF NOT EXISTS receipt_rejections (
                receipt_id TEXT NOT NULL REFERENCES receipts(id) ON DELETE CASCADE,
                kind TEXT NOT NULL,
                target_id TEXT NOT NULL,
                line INTEGER NOT NULL DEFAULT -1,
                created_at INTEGER NOT NULL,
                PRIMARY KEY (receipt_id, kind, target_id, line)
            );
            CREATE TABLE IF NOT EXISTS receipt_effects (
                id TEXT PRIMARY KEY,
                receipt_id TEXT NOT NULL REFERENCES receipts(id) ON DELETE CASCADE,
                kind TEXT NOT NULL,
                target_table TEXT NOT NULL,
                target_id TEXT NOT NULL,
                line INTEGER,
                before_json TEXT,
                after_json TEXT,
                source TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                undone_at INTEGER
            );
            CREATE INDEX IF NOT EXISTS idx_receipt_effects_receipt ON receipt_effects(receipt_id);
            CREATE INDEX IF NOT EXISTS idx_receipt_effects_target ON receipt_effects(target_table, target_id);";

/// v16: the columns receipt matching adds to `stores` and `receipts`, guarded
/// like v2 because a database can be walked back a version and replayed.
fn add_receipt_matching(conn: &Connection) -> anyhow::Result<()> {
    for (table, column) in [
        ("stores", "brand"),
        ("stores", "legal_name"),
        ("stores", "country"),
        ("stores", "tax_id"),
        ("stores", "tax_id_kind"),
        ("stores", "vat_number"),
        ("stores", "address"),
        ("stores", "city"),
        ("stores", "postcode"),
        ("stores", "website"),
        ("stores", "details_source"),
        ("receipts", "store_id"),
        ("receipts", "store_source"),
        ("receipts", "link_source"),
    ] {
        if !column_exists(conn, table, column)? {
            // Both names come from the list above, never from input.
            conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} TEXT"))?;
        }
    }
    conn.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_stores_tax_id
             ON stores(tax_id) WHERE tax_id IS NOT NULL AND deleted_at IS NULL;",
    )?;
    conn.execute_batch(RECEIPT_MATCHING_TABLES)?;
    Ok(())
}

/// The seeded workflow that reads what is left in a daily window (v43).
pub const READ_WHAT_IS_LEFT: &str = maia_read::workflows::READ_WHAT_IS_LEFT;
pub const READ_NEW_RECEIPTS: &str = maia_read::workflows::READ_NEW_RECEIPTS;

/// v44: reading receipts as they arrive as the seeded workflow
/// [READ_NEW_RECEIPTS], on `receipt.uploaded`. Its cursor starts here, so no
/// upload is missed before the engine first looks.
fn reading_on_arrival_as_a_workflow(conn: &Connection) -> anyhow::Result<()> {
    let triggers = serde_json::json!([{ "kind": "event", "kinds": ["receipt.uploaded"] }]);
    let steps = serde_json::json!([{ "step": "read_receipt", "settings": {} }]);
    let added = conn.execute(
        "INSERT OR IGNORE INTO workflows (id, name, enabled, triggers_json, conditions_json,
                steps_json, settings_json, seeded, created_at, updated_at)
         VALUES (?1, 'Read new receipts', 1, ?2, '[]', ?3, '{}', 1, ?4, ?4)",
        params![
            READ_NEW_RECEIPTS,
            triggers.to_string(),
            steps.to_string(),
            server_time_ms()
        ],
    )?;
    if added > 0 {
        conn.execute(
            "INSERT OR IGNORE INTO event_cursors (consumer, last_seq)
             VALUES ('workflow:' || ?1, (SELECT coalesce(max(seq), 0) FROM events))",
            [READ_NEW_RECEIPTS],
        )?;
    }
    Ok(())
}

/// v43: the scheduled reading as the seeded workflow [READ_WHAT_IS_LEFT].
/// Its daily trigger is the window as set (02:00–06:00 unless set), its steps
/// `read_receipts` and `read_statements` with the strategy chosen per kind
/// (none when it no longer exists) and the tries per document; it is on when
/// a strategy is chosen. Each `scheduled_runs` row becomes a run of it (a
/// window run is a `daily` one, so today's window does not run twice; one a
/// restart cut short is `cancelled`), with a step summary per kind. Then
/// `scheduled_runs` and the schedule's keys in `ai_settings` go.
fn scheduled_reading_as_a_workflow(conn: &Connection) -> anyhow::Result<()> {
    use serde_json::{Value, json};
    let setting = |key: &str| -> rusqlite::Result<Option<String>> {
        conn.query_row("SELECT value FROM ai_settings WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()
    };
    let time = |key: &str, default: &str| -> rusqlite::Result<String> {
        Ok(setting(key)?
            .filter(|t| maia_read::ai_setup::minutes(t).is_some())
            .unwrap_or_else(|| default.to_string()))
    };
    let strategy = |key: &str, kind: &str| -> rusqlite::Result<Option<String>> {
        let Some(id) = setting(key)? else {
            return Ok(None);
        };
        conn.query_row(
            "SELECT id FROM ai_strategies WHERE id = ?1 AND kind = ?2",
            params![id, kind],
            |r| r.get(0),
        )
        .optional()
    };
    let receipt = strategy("receipt_scheduled_strategy", "receipt")?;
    let statement = strategy("statement_scheduled_strategy", "statement")?;
    let tries: u32 = setting("schedule_max_tries")?
        .and_then(|v| v.parse().ok())
        .filter(|n| (1..=20).contains(n))
        .unwrap_or(3);
    let step = |name: &str, strategy: &Option<String>| {
        let mut settings = json!({ "triesPerDocument": tries });
        if let Some(id) = strategy {
            settings["strategy"] = json!(id);
        }
        json!({ "step": name, "settings": settings })
    };
    let triggers = json!([{
        "kind": "daily",
        "start": time("schedule_window_start", "02:00")?,
        "end": time("schedule_window_end", "06:00")?,
    }]);
    let steps = json!([step("read_receipts", &receipt), step("read_statements", &statement)]);
    let now = server_time_ms();
    conn.execute(
        "INSERT OR IGNORE INTO workflows (id, name, enabled, triggers_json, conditions_json,
                steps_json, settings_json, seeded, created_at, updated_at)
         VALUES (?1, 'Read what is left', ?2, ?3, '[]', ?4, '{}', 1, ?5, ?5)",
        params![
            READ_WHAT_IS_LEFT,
            receipt.is_some() || statement.is_some(),
            triggers.to_string(),
            steps.to_string(),
            now
        ],
    )?;

    if table_exists(conn, "scheduled_runs")? {
        let runs: Vec<(String, i64, Option<i64>, String, Option<String>)> = conn
            .prepare("SELECT id, started_at, ended_at, trigger, summary FROM scheduled_runs")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, started, ended, trigger, summary) in runs {
            let summary: Value = summary
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or(Value::Null);
            let cut_short = ended.is_none() || summary["interrupted"] == json!(true);
            let mut steps = Vec::new();
            let mut changed = false;
            for (name, key) in [("read_receipts", "receipts"), ("read_statements", "statements")] {
                let kind = &summary[key];
                if !kind.is_object() {
                    continue;
                }
                let read = kind["read"].as_u64().unwrap_or(0);
                changed |= read > 0;
                let mut s = kind.clone();
                s["stopped"] = summary["stopped"].clone();
                // As the step says it (`scheduled_reading::Done::words`),
                // without the calls, which were counted for the whole run.
                let n = |k: &str| kind[k].as_u64().unwrap_or(0);
                let noun = if name == "read_receipts" { "receipt" } else { "statement" };
                let mut words = if n("chosen") == 0 {
                    format!("No {noun}s left to read")
                } else {
                    format!(
                        "{read} {noun}{} read: {} settled, {} to review, {} failed",
                        if read == 1 { "" } else { "s" },
                        n("settled"),
                        n("needsReview"),
                        n("failed")
                    )
                };
                if n("chosen") > 0 && n("refused") > 0 {
                    words.push_str(&format!(", {} could not start", n("refused")));
                }
                if n("chosen") > 0 && n("left") > 0 {
                    words.push_str(&format!("; {} left", n("left")));
                }
                s["words"] = json!(words);
                steps.push(json!({ "step": name, "changed": read > 0, "summary": s }));
            }
            let mut run = json!({ "changed": changed, "events": 0, "steps": steps });
            if let Some(calls) = summary["cloudCalls"].as_u64() {
                run["cloudCalls"] = json!(calls);
            }
            conn.execute(
                "INSERT OR IGNORE INTO workflow_runs (id, workflow_id, trigger, started_at,
                        ended_at, state, tries, summary_json, error)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8)",
                params![
                    id,
                    READ_WHAT_IS_LEFT,
                    if trigger == "window" { "daily" } else { "manual" },
                    started,
                    ended.unwrap_or(started),
                    if cut_short { "cancelled" } else { "done" },
                    (!cut_short).then(|| run.to_string()),
                    cut_short.then_some("a restart cut it short"),
                ],
            )?;
        }
        conn.execute_batch("DROP TABLE scheduled_runs;")?;
    }
    conn.execute(
        "DELETE FROM ai_settings WHERE key IN ('receipt_scheduled_strategy',
            'statement_scheduled_strategy', 'schedule_window_start', 'schedule_window_end',
            'schedule_max_tries')",
        [],
    )?;
    Ok(())
}

/// v45: package sizes. A product's `package_grams` becomes `package_amount`
/// with `package_unit` (`g` or `ml`) and `package_count`; its facts are
/// field `package`, valued as `Package` shows it. Each sighting gets the
/// package of its line (`text::line_package` over what it recorded, no
/// model), and a product without one takes the one its sightings agree on
/// (`catalog::fill_package`, a `receipt` fact and its event).
fn package_sizes(conn: &Connection) -> anyhow::Result<()> {
    use crate::matching::text::{Package, line_package};
    if column_exists(conn, "products", "package_grams")? {
        conn.execute_batch("ALTER TABLE products RENAME COLUMN package_grams TO package_amount;")?;
    }
    for (table, column, kind) in [
        ("products", "package_unit", "TEXT"),
        ("products", "package_count", "INTEGER"),
        ("product_sightings", "package_amount", "REAL"),
        ("product_sightings", "package_unit", "TEXT"),
        ("product_sightings", "package_count", "INTEGER"),
    ] {
        if !column_exists(conn, table, column)? {
            conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind};"))?;
        }
    }
    conn.execute(
        "UPDATE products SET package_unit = 'g', package_count = 1
          WHERE package_amount IS NOT NULL AND package_unit IS NULL",
        [],
    )?;
    let facts: Vec<(String, Option<String>)> = conn
        .prepare("SELECT id, value FROM product_facts WHERE field = 'package_grams'")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, value) in facts {
        let shown = value.and_then(|v| v.parse::<f64>().ok()).map(|g| {
            Package {
                amount: g,
                unit: "g",
                count: 1,
            }
            .to_string()
        });
        conn.execute(
            "UPDATE product_facts SET field = 'package', value = ?2 WHERE id = ?1",
            params![id, shown],
        )?;
    }

    type Line = (
        String,
        i64,
        String,
        Option<f64>,
        Option<String>,
        Option<f64>,
        f64,
    );
    let lines: Vec<Line> = conn
        .prepare(
            "SELECT receipt_id, line, printed, quantity, unit, unit_price, price FROM product_sightings
              WHERE package_unit IS NULL",
        )?
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    for (receipt, line, printed, quantity, unit, unit_price, price) in lines {
        let (package, _) =
            line_package(&printed, None, quantity, unit.as_deref(), unit_price, price);
        if let Some(p) = package {
            conn.execute(
                "UPDATE product_sightings SET package_amount = ?3, package_unit = ?4, package_count = ?5
                  WHERE receipt_id = ?1 AND line = ?2",
                params![receipt, line, p.amount, p.unit, p.count],
            )?;
        }
    }
    let now = server_time_ms();
    let products: Vec<(String, Option<String>)> = conn
        .prepare(
            "SELECT p.id, (SELECT s.receipt_id FROM product_sightings s
                            WHERE s.product_id = p.id AND s.package_unit IS NOT NULL
                            ORDER BY s.seen_at DESC LIMIT 1)
               FROM products p
              WHERE p.package_amount IS NULL AND p.deleted_at IS NULL
                AND EXISTS (SELECT 1 FROM product_sightings s
                             WHERE s.product_id = p.id AND s.package_unit IS NOT NULL)",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (product, receipt) in products {
        crate::matching::catalog::fill_package(conn, &product, receipt.as_deref(), now)?;
    }
    Ok(())
}

/// Highest version in `MIGRATIONS`.
///
/// A database newer than this means the data is newer than the binary, which is
/// what a Nix rollback looks like. `migrate` refuses rather than serving.
pub const LATEST_VERSION: i64 = 47;

/// The v1 schema, exactly as it shipped.
///
/// Kept verbatim so that databases already at v1 need no change and so the
/// fresh-database path is byte-identical to the old `create_schema`.
const V1_SCHEMA: &str = r#"

        CREATE TABLE IF NOT EXISTS ingredients (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            calories_per100g REAL NOT NULL,
            protein_per100g REAL NOT NULL,
            carbs_per100g REAL NOT NULL,
            fat_per100g REAL NOT NULL,
            sodium_per100g REAL,
            fiber_per100g REAL,
            sugar_per100g REAL,
            is_archived INTEGER NOT NULL DEFAULT 0,
            brand TEXT,
            barcode TEXT,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_ingredients_barcode ON ingredients(barcode);
        CREATE INDEX IF NOT EXISTS idx_ingredients_updated ON ingredients(updated_at);

        CREATE TABLE IF NOT EXISTS stores (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_stores_updated ON stores(updated_at);

        CREATE TABLE IF NOT EXISTS ingredient_pictures (
            id TEXT PRIMARY KEY,
            ingredient_id TEXT NOT NULL REFERENCES ingredients(id) ON DELETE CASCADE,
            image_path TEXT NOT NULL,
            sort_order INTEGER NOT NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_ingredient_pictures_ingredient ON ingredient_pictures(ingredient_id);

        CREATE TABLE IF NOT EXISTS ingredient_prices (
            id TEXT PRIMARY KEY,
            ingredient_id TEXT NOT NULL REFERENCES ingredients(id) ON DELETE CASCADE,
            store_id TEXT NOT NULL REFERENCES stores(id) ON DELETE CASCADE,
            price REAL NOT NULL,
            currency_code TEXT NOT NULL,
            package_grams REAL,
            recorded_at INTEGER NOT NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER,
            UNIQUE(ingredient_id, store_id, recorded_at)
        );
        CREATE INDEX IF NOT EXISTS idx_ingredient_prices_updated ON ingredient_prices(updated_at);

        CREATE TABLE IF NOT EXISTS meals (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            eaten_at INTEGER NOT NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );

        -- A food logged in a meal, with the amount eaten.
        --
        -- The macro columns are a **snapshot of this portion**, resolved by the
        -- client at log time through foods -> food_ingredients -> ingredients
        -- and stored verbatim. Reading a meal is therefore join-free, and
        -- editing an ingredient afterwards cannot restate a meal that was
        -- already logged.
        --
        -- The food_id reference is deliberately NO ACTION: an archived food
        -- stays referenced so the snapshot keeps rendering.
        CREATE TABLE IF NOT EXISTS meal_foods (
            id TEXT PRIMARY KEY,
            meal_id TEXT NOT NULL REFERENCES meals(id) ON DELETE CASCADE,
            food_id TEXT NOT NULL REFERENCES foods(id),
            amount REAL NOT NULL,
            calories REAL NOT NULL,
            protein REAL NOT NULL,
            carbs REAL NOT NULL,
            fat REAL NOT NULL,
            sodium REAL,
            fiber REAL,
            sugar REAL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_meal_foods_meal ON meal_foods(meal_id);

        -- A food is a recipe: a named collection of ingredients with amounts.
        -- It carries no nutrition of its own — that is always resolved through
        -- food_ingredients -> ingredients, so editing an ingredient is
        -- immediately visible in every food built from it.
        --
        -- Deliberately no per-100g macro columns here. A stored copy would go
        -- stale the moment an ingredient is edited, and the whole point of the
        -- foods layer is that composition is the single source of truth.
        CREATE TABLE IF NOT EXISTS foods (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            archived_at INTEGER,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );

        -- The composition of a food: which ingredients go in it, and how much
        -- of each. The sum of `amount` across a food is the batch weight its
        -- per-100g figures are derived from, so there is no yield column.
        --
        -- Components are presented alphabetically by ingredient name; there is
        -- no stored sort order, because the order carries no meaning.
        --
        -- Cascade rules:
        --   * food_id CASCADE — deleting the food drops its composition.
        --   * ingredient_id NO ACTION — a part is never implicitly detached,
        --     because that would silently change what a logged food means.
        CREATE TABLE IF NOT EXISTS food_ingredients (
            food_id TEXT NOT NULL REFERENCES foods(id) ON DELETE CASCADE,
            ingredient_id TEXT NOT NULL REFERENCES ingredients(id),
            amount REAL NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER,
            PRIMARY KEY (food_id, ingredient_id)
        );
        CREATE INDEX IF NOT EXISTS idx_food_ingredients_ingredient ON food_ingredients(ingredient_id);

        CREATE TABLE IF NOT EXISTS exercises (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            exercise_type TEXT NOT NULL,
            body_part TEXT,
            equipment TEXT,
            primary_muscle TEXT,
            secondary_muscle TEXT,
            instructions TEXT,
            tips TEXT,
            faqs TEXT,
            keywords TEXT,
            image_path TEXT,
            video_path TEXT,
            similar_to TEXT,
            tags TEXT,
            is_canonical INTEGER NOT NULL DEFAULT 1,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_exercises_updated ON exercises(updated_at);

        CREATE TABLE IF NOT EXISTS workouts (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            date INTEGER NOT NULL,
            started_at INTEGER,
            completed_at INTEGER,
            notes TEXT,
            routine_id TEXT,
            template_id TEXT,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_workouts_updated ON workouts(updated_at);
        CREATE INDEX IF NOT EXISTS idx_workouts_routine ON workouts(routine_id);

        CREATE TABLE IF NOT EXISTS workout_templates (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            notes TEXT,
            start_date INTEGER NOT NULL,
            recurrence TEXT,
            excluded_dates TEXT,
            source_routine_id TEXT,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            deleted_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS workout_template_exercises (
            id TEXT PRIMARY KEY,
            template_id TEXT NOT NULL REFERENCES workout_templates(id) ON DELETE CASCADE,
            exercise_id TEXT NOT NULL REFERENCES exercises(id),
            sort_order INTEGER NOT NULL,
            notes TEXT,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS workout_template_sets (
            id TEXT PRIMARY KEY,
            template_exercise_id TEXT NOT NULL REFERENCES workout_template_exercises(id) ON DELETE CASCADE,
            set_number INTEGER NOT NULL,
            reps INTEGER,
            weight_kg REAL,
            rest_seconds INTEGER,
            duration_minutes INTEGER,
            distance_meters REAL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS workout_exercises (
            id TEXT PRIMARY KEY,
            workout_id TEXT NOT NULL REFERENCES workouts(id) ON DELETE CASCADE,
            exercise_id TEXT NOT NULL REFERENCES exercises(id),
            sort_order INTEGER NOT NULL,
            notes TEXT,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS exercise_sets (
            id TEXT PRIMARY KEY,
            workout_exercise_id TEXT NOT NULL REFERENCES workout_exercises(id) ON DELETE CASCADE,
            set_number INTEGER NOT NULL,
            reps INTEGER,
            weight_kg REAL,
            rest_seconds INTEGER,
            actual_reps INTEGER,
            actual_weight_kg REAL,
            actual_rest_seconds INTEGER,
            completed_at INTEGER,
            duration_minutes INTEGER,
            distance_meters REAL,
            actual_duration_minutes INTEGER,
            actual_distance_meters REAL,
            notes TEXT,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS notes (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            body TEXT NOT NULL DEFAULT '',
            updated_at INTEGER NOT NULL,
            created_at INTEGER NOT NULL,
            deleted_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS tasks (
            id TEXT PRIMARY KEY,
            date INTEGER NOT NULL,
            title TEXT NOT NULL,
            done INTEGER NOT NULL,
            task_status INTEGER,
            carry_over INTEGER NOT NULL DEFAULT 1,
            sort_order INTEGER NOT NULL,
            due_date INTEGER,
            due_time_minutes INTEGER,
            start_time_minutes INTEGER,
            end_time_minutes INTEGER,
            notes TEXT,
            workout_id TEXT,
            workout_template_id TEXT,
            recurrence TEXT,
            series_id TEXT,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_tasks_updated ON tasks(updated_at);

        CREATE TABLE IF NOT EXISTS experiments (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            purpose TEXT,
            start_date INTEGER NOT NULL,
            end_date INTEGER,
            status TEXT NOT NULL DEFAULT 'planned',
            categories TEXT,
            reminder_enabled INTEGER NOT NULL DEFAULT 1,
            reminder_time_minutes INTEGER NOT NULL DEFAULT 1200,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS experiment_checkins (
            id TEXT PRIMARY KEY,
            experiment_id TEXT NOT NULL REFERENCES experiments(id) ON DELETE CASCADE,
            day INTEGER NOT NULL,
            rating INTEGER NOT NULL,
            note TEXT,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER,
            UNIQUE(experiment_id, day)
        );

        CREATE TABLE IF NOT EXISTS tags (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL UNIQUE,
            color INTEGER,
            sort_order INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            deleted_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS goals (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            description TEXT,
            start_date INTEGER NOT NULL,
            end_date INTEGER,
            status TEXT NOT NULL DEFAULT 'planned',
            target_type TEXT NOT NULL DEFAULT 'none',
            target_value REAL,
            baseline_value REAL,
            unit TEXT,
            reminder_enabled INTEGER NOT NULL DEFAULT 0,
            reminder_time_minutes INTEGER NOT NULL DEFAULT 1200,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            deleted_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS goal_progress_entries (
            id TEXT PRIMARY KEY,
            goal_id TEXT NOT NULL REFERENCES goals(id) ON DELETE CASCADE,
            recorded_at INTEGER NOT NULL,
            value REAL NOT NULL,
            note TEXT,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER,
            UNIQUE(goal_id, recorded_at)
        );

        CREATE TABLE IF NOT EXISTS accounts (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            type TEXT NOT NULL,
            opening_balance REAL NOT NULL DEFAULT 0.0,
            note TEXT,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS transactions (
            id TEXT PRIMARY KEY,
            type TEXT NOT NULL,
            amount REAL NOT NULL,
            currency_code TEXT NOT NULL,
            amount_base REAL NOT NULL,
            rate_used REAL NOT NULL,
            account_id TEXT REFERENCES accounts(id) ON DELETE SET NULL,
            to_account_id TEXT REFERENCES accounts(id) ON DELETE SET NULL,
            category TEXT,
            date INTEGER NOT NULL,
            note TEXT,
            receipt_id TEXT,
            is_draft INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS receipts (
            id TEXT PRIMARY KEY,
            local_path TEXT NOT NULL,
            remote_path TEXT,
            upload_status INTEGER NOT NULL DEFAULT 0,
            parsed INTEGER NOT NULL DEFAULT 0,
            parsed_json TEXT,
            parse_error TEXT,
            transaction_id TEXT,
            archived_path TEXT,
            archived_at INTEGER,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS fx_rates (
            code TEXT NOT NULL,
            base_code TEXT NOT NULL,
            rate_date TEXT NOT NULL DEFAULT '0001-01-01',
            rate_to_base REAL NOT NULL,
            updated_at INTEGER NOT NULL,
            manual INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER,
            PRIMARY KEY (code, base_code, rate_date)
        );
        CREATE INDEX IF NOT EXISTS idx_fx_rates_updated ON fx_rates(updated_at);

        CREATE TABLE IF NOT EXISTS body_metrics (
            id TEXT PRIMARY KEY,
            date INTEGER NOT NULL,
            weight_kg REAL,
            height_cm REAL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS task_tags (
            tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
            task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
            PRIMARY KEY (tag_id, task_id)
        );
        CREATE TABLE IF NOT EXISTS experiment_tags (
            tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
            experiment_id TEXT NOT NULL REFERENCES experiments(id) ON DELETE CASCADE,
            PRIMARY KEY (tag_id, experiment_id)
        );
        CREATE TABLE IF NOT EXISTS goal_tags (
            tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
            goal_id TEXT NOT NULL REFERENCES goals(id) ON DELETE CASCADE,
            PRIMARY KEY (tag_id, goal_id)
        );
        CREATE TABLE IF NOT EXISTS note_tags (
            tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
            note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
            PRIMARY KEY (tag_id, note_id)
        );
        CREATE TABLE IF NOT EXISTS task_experiments (
            task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
            experiment_id TEXT NOT NULL REFERENCES experiments(id) ON DELETE CASCADE,
            label TEXT,
            PRIMARY KEY (task_id, experiment_id)
        );
        CREATE TABLE IF NOT EXISTS task_goals (
            task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
            goal_id TEXT NOT NULL REFERENCES goals(id) ON DELETE CASCADE,
            label TEXT,
            PRIMARY KEY (task_id, goal_id)
        );
        CREATE TABLE IF NOT EXISTS experiment_goals (
            experiment_id TEXT NOT NULL REFERENCES experiments(id) ON DELETE CASCADE,
            goal_id TEXT NOT NULL REFERENCES goals(id) ON DELETE CASCADE,
            label TEXT,
            PRIMARY KEY (experiment_id, goal_id)
        );
        CREATE TABLE IF NOT EXISTS task_notes (
            task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
            note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
            label TEXT,
            PRIMARY KEY (task_id, note_id)
        );
        CREATE TABLE IF NOT EXISTS experiment_notes (
            experiment_id TEXT NOT NULL REFERENCES experiments(id) ON DELETE CASCADE,
            note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
            label TEXT,
            PRIMARY KEY (experiment_id, note_id)
        );
        CREATE TABLE IF NOT EXISTS goal_notes (
            goal_id TEXT NOT NULL REFERENCES goals(id) ON DELETE CASCADE,
            note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
            label TEXT,
            PRIMARY KEY (goal_id, note_id)
        );
        CREATE TABLE IF NOT EXISTS goal_workouts (
            goal_id TEXT NOT NULL REFERENCES goals(id) ON DELETE CASCADE,
            workout_id TEXT NOT NULL REFERENCES workouts(id) ON DELETE CASCADE,
            label TEXT,
            PRIMARY KEY (goal_id, workout_id)
        );
        CREATE TABLE IF NOT EXISTS note_workouts (
            note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
            workout_id TEXT NOT NULL REFERENCES workouts(id) ON DELETE CASCADE,
            label TEXT,
            PRIMARY KEY (note_id, workout_id)
        );
        CREATE TABLE IF NOT EXISTS note_audio (
            id TEXT PRIMARY KEY,
            note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
            audio_path TEXT NOT NULL,
            duration_ms INTEGER NOT NULL DEFAULT 0,
            position INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS urls (
            id TEXT PRIMARY KEY,
            title TEXT,
            url TEXT NOT NULL,
            source TEXT,
            tags TEXT,
            is_new INTEGER NOT NULL DEFAULT 1,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_urls_url ON urls(url);
        CREATE INDEX IF NOT EXISTS idx_urls_is_new ON urls(is_new);

"#;

/// Brings `conn` up to [`LATEST_VERSION`].
///
/// Safe to call on every boot and from several processes at once: each step
/// takes `BEGIN IMMEDIATE`, so SQLite serialises concurrent runners and the
/// loser waits on `busy_timeout` instead of failing. Steps at or below the
/// current version are skipped, so repeated calls are no-ops.
/// Serialises migrations across processes.
///
/// The service and the desktop app both migrate this database, and the snapshot
/// step has to sit *outside* the transaction that holds SQLite's write lock,
/// because `VACUUM INTO` is rejected inside one. That leaves a window where two
/// runners step the schema at once: one can snapshot a database the other is
/// midway through altering -- which fails with a misleading error like "table
/// ingredients already exists" -- or collide writing the same snapshot file and
/// abort startup with "output file already exists".
///
/// Both are symptoms of the same gap, so this closes it at the source: one runner
/// migrates at a time, and the others wait and then find nothing to do.
///
/// A separate database file carries the lock so taking it cannot interfere with
/// the write lock the migration itself needs. SQLite drops it when the connection
/// closes, including on panic or `SIGKILL`, so a runner that dies mid-migration
/// cannot wedge the next start.
struct MigrationLock {
    /// Held only for its `Drop`: closing the connection rolls back the open
    /// transaction, which is what releases the lock.
    _conn: Connection,
}

impl MigrationLock {
    fn acquire(db_path: &Path) -> anyhow::Result<Self> {
        let lock_path = db_path.with_extension("migrate.lock");
        let conn = Connection::open(&lock_path)
            .with_context(|| format!("opening migration lock {}", lock_path.display()))?;
        // Long enough to outlast a big VACUUM on the main database.
        conn.execute_batch("PRAGMA busy_timeout = 120000;")?;
        // EXCLUSIVE is taken at BEGIN rather than at first write so the lock is
        // held from here to the end of the migration with no gaps.
        conn.execute_batch("BEGIN EXCLUSIVE;")
            .with_context(|| format!("waiting for the migration lock {}", lock_path.display()))?;
        tracing::debug!(path = %lock_path.display(), "held migration lock");
        Ok(Self { _conn: conn })
    }
}

pub fn migrate(conn: &Connection) -> anyhow::Result<()> {
    let db_path = PathBuf::from(conn.path().context("connection has no database path")?);
    let _lock = MigrationLock::acquire(&db_path)?;

    let current = user_version(conn)?;
    if current > LATEST_VERSION {
        bail!(
            "database is at v{current} but this binary only knows v{LATEST_VERSION}.\n\
             The data is newer than the server binary, which is what a Nix rollback \
             looks like: an older `maia` binary cannot know how to read schema \
             v{current}.\n\
             Rebuild forward (`nixos-rebuild switch`) or restore a snapshot:\n    \
             sqlite3 <db> \".restore snapshots/maia.v{LATEST_VERSION}.db\""
        );
    }

    let pending: Vec<(i64, &Step)> = MIGRATIONS
        .iter()
        .filter(|(v, _)| *v > current)
        .map(|(v, step)| (*v, step))
        .collect();

    // Tracks the version the database is at right now, so each snapshot is named
    // for the state it preserves rather than repeating the starting version.
    let mut from = current;
    for (version, step) in pending {
        tracing::info!(version, "applying schema migration");
        // Rollback path first. `VACUUM INTO` cannot run inside a transaction.
        if let Some(path) = snapshot(conn, from)? {
            tracing::info!(path = %path.display(), "wrote pre-migration snapshot");
        }
        from = version;

        conn.execute_batch("BEGIN IMMEDIATE;")?;
        let applied: anyhow::Result<()> = match step {
            Step::Sql(sql) => conn.execute_batch(sql).map_err(Into::into),
            Step::Guarded(f) => f(conn),
        };
        match applied {
            Ok(()) => {
                set_user_version(conn, version)?;
                conn.execute_batch("COMMIT;")?;
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(e).with_context(|| format!("migration v{version} failed"));
            }
        }
    }
    Ok(())
}

/// The last applied migration, i.e. `PRAGMA user_version`.
pub fn user_version(conn: &Connection) -> anyhow::Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

fn set_user_version(conn: &Connection, version: i64) -> anyhow::Result<()> {
    conn.pragma_update(None, "user_version", version)?;
    Ok(())
}

/// True when a table with this name exists in `main`. Callers pass literals.
fn table_exists(conn: &Connection, table: &str) -> anyhow::Result<bool> {
    // `table` is always a literal from the caller, never from a request.
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

/// Columns added to `receipts` after the v1 DDL was frozen, applied by v2.
const RECEIPT_COLUMNS: &[(&str, &str)] = &[
    // Set when a background OCR job fails, so the phone can report why.
    ("parse_error", "TEXT"),
    // Desktop-side archive location and time; see `handlers::receipt_confirm`.
    ("archived_path", "TEXT"),
    ("archived_at", "INTEGER"),
];

/// v2: the `receipts` columns added after the v1 DDL was frozen.
fn add_receipt_columns(conn: &Connection) -> anyhow::Result<()> {
    for (name, ty) in RECEIPT_COLUMNS {
        if column_exists(conn, "receipts", name)? {
            continue;
        }
        // `name`/`ty` come from the const table above, never from user input.
        conn.execute_batch(&format!("ALTER TABLE receipts ADD COLUMN {name} {ty}"))?;
    }
    Ok(())
}

/// v6: `foods.cooked_weight`, the recipe's final weight after cooking.
///
/// Guarded rather than plain SQL because the `CREATE TABLE IF NOT EXISTS foods`
/// in v1 leaves an existing table untouched, and SQLite has no
/// `ADD COLUMN IF NOT EXISTS`.
fn add_food_cooked_weight(conn: &Connection) -> anyhow::Result<()> {
    if column_exists(conn, "foods", "cooked_weight")? {
        return Ok(());
    }
    conn.execute_batch("ALTER TABLE foods ADD COLUMN cooked_weight REAL")?;
    Ok(())
}

/// v7: statement staging plus the provider identity on `accounts`.
///
/// The account columns are guarded because SQLite has no
/// `ADD COLUMN IF NOT EXISTS`. They are server-only: `pull_accounts` selects an
/// explicit column list and `push_budget_accounts` updates an explicit column
/// list, so a phone never sees them and cannot clear them by editing the
/// account.
fn add_statement_schema(conn: &Connection) -> anyhow::Result<()> {
    if !column_exists(conn, "accounts", "source")? {
        conn.execute_batch("ALTER TABLE accounts ADD COLUMN source TEXT")?;
    }
    if !column_exists(conn, "accounts", "external_id")? {
        conn.execute_batch("ALTER TABLE accounts ADD COLUMN external_id TEXT")?;
    }
    // Partial so ordinary hand-created accounts (both columns NULL) do not
    // collide with each other. A tombstoned account keeps its identity, which is
    // what makes a re-import refuse to resurrect it.
    conn.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_accounts_external
             ON accounts(source, external_id)
             WHERE source IS NOT NULL AND external_id IS NOT NULL;",
    )?;

    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS bank_statements (
            id TEXT PRIMARY KEY,
            source TEXT NOT NULL,
            institution TEXT NOT NULL,
            account_name TEXT NOT NULL,
            account_number TEXT,
            account_id TEXT REFERENCES accounts(id) ON DELETE SET NULL,
            currency_code TEXT NOT NULL,
            period_start TEXT,
            period_end TEXT,
            opening_balance REAL,
            closing_balance REAL,
            source_path TEXT,
            stored_path TEXT,
            source_hash TEXT NOT NULL,
            source_key TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'staged',
            parsed_json TEXT,
            parse_error TEXT,
            warnings TEXT,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            deleted_at INTEGER,
            UNIQUE(source, source_key)
        );
        CREATE INDEX IF NOT EXISTS idx_bank_statements_status
            ON bank_statements(status, updated_at);
        CREATE INDEX IF NOT EXISTS idx_bank_statements_account
            ON bank_statements(account_id);

        CREATE TABLE IF NOT EXISTS bank_statement_lines (
            id TEXT PRIMARY KEY,
            statement_id TEXT NOT NULL REFERENCES bank_statements(id) ON DELETE CASCADE,
            source_ref TEXT,
            posted_at INTEGER NOT NULL,
            description TEXT NOT NULL,
            amount REAL NOT NULL,
            currency_code TEXT NOT NULL,
            balance_after REAL,
            category_hint TEXT,
            line_kind TEXT NOT NULL,
            suggested_type TEXT,
            suggested_category TEXT,
            metadata_json TEXT,
            fingerprint TEXT NOT NULL,
            dedupe_key TEXT NOT NULL,
            duplicate_of TEXT REFERENCES bank_statement_lines(id) ON DELETE SET NULL,
            transaction_id TEXT REFERENCES transactions(id) ON DELETE SET NULL,
            status TEXT NOT NULL DEFAULT 'pending',
            import_error TEXT,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            UNIQUE(statement_id, fingerprint)
        );
        CREATE INDEX IF NOT EXISTS idx_bank_statement_lines_statement
            ON bank_statement_lines(statement_id, status);
        CREATE INDEX IF NOT EXISTS idx_bank_statement_lines_dedupe
            ON bank_statement_lines(dedupe_key);
        CREATE INDEX IF NOT EXISTS idx_bank_statement_lines_txn
            ON bank_statement_lines(transaction_id);

        CREATE TABLE IF NOT EXISTS transfer_matches (
            id TEXT PRIMARY KEY,
            debit_line_id TEXT NOT NULL REFERENCES bank_statement_lines(id) ON DELETE CASCADE,
            credit_line_id TEXT NOT NULL REFERENCES bank_statement_lines(id) ON DELETE CASCADE,
            transaction_id TEXT REFERENCES transactions(id) ON DELETE SET NULL,
            confidence REAL NOT NULL,
            reason TEXT,
            status TEXT NOT NULL DEFAULT 'suggested',
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL DEFAULT 0,
            UNIQUE(debit_line_id, credit_line_id)
        );
        CREATE INDEX IF NOT EXISTS idx_transfer_matches_status
            ON transfer_matches(status);

        CREATE TABLE IF NOT EXISTS statement_feeds (
            provider TEXT PRIMARY KEY,
            status TEXT NOT NULL DEFAULT 'idle',
            last_synced_at INTEGER,
            last_attempt_at INTEGER,
            last_error TEXT,
            cursor TEXT,
            updated_at INTEGER NOT NULL DEFAULT 0
        );
        "#,
    )?;
    Ok(())
}

/// v8: `urls.content_path`, where a captured page's HTML lives on disk.
///
/// Guarded because the `CREATE TABLE IF NOT EXISTS urls` in v1 leaves an
/// existing table untouched and SQLite has no `ADD COLUMN IF NOT EXISTS`.
fn add_url_content_path(conn: &Connection) -> anyhow::Result<()> {
    if column_exists(conn, "urls", "content_path")? {
        return Ok(());
    }
    conn.execute_batch("ALTER TABLE urls ADD COLUMN content_path TEXT")?;
    Ok(())
}

/// v9: `tasks.notified_at`, when the due-task notifier last fired
/// `notify-send` for this task's current due time.
///
/// NULL means "not yet notified for the due time it currently carries".
/// `notifier::select_and_mark_due_tasks` sets it the moment it hands a task
/// to `notify-send`, which is what keeps a restart from replaying every
/// already-overdue task as a fresh notification.
fn add_task_notified_at(conn: &Connection) -> anyhow::Result<()> {
    if column_exists(conn, "tasks", "notified_at")? {
        return Ok(());
    }
    conn.execute_batch("ALTER TABLE tasks ADD COLUMN notified_at INTEGER")?;
    Ok(())
}

/// v10: `ingredient_prices.source_url`, an optional link to where a price was
/// observed (e.g. an online catalogue page). Manual entry/paste only; nothing
/// ever fetches or follows it automatically.
fn add_ingredient_price_source_url(conn: &Connection) -> anyhow::Result<()> {
    if column_exists(conn, "ingredient_prices", "source_url")? {
        return Ok(());
    }
    conn.execute_batch("ALTER TABLE ingredient_prices ADD COLUMN source_url TEXT")?;
    Ok(())
}

/// v13: the account tree.
///
/// A root is the institution a set of accounts belongs to; its leaves are the
/// accounts. The existing accounts are re-parented under a root for their
/// source, and their `type` is brought into the new vocabulary: `cash`,
/// `savings` or `securities` — what the account *holds*, rather than what kind
/// of institution it is at.
fn add_account_roots(conn: &Connection) -> anyhow::Result<()> {
    if !table_exists(conn, "account_roots")? {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS account_roots (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                source TEXT,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL DEFAULT 0,
                deleted_at INTEGER
            );",
        )?;
    }
    // Partial, like `idx_accounts_external`: a root the user made has no
    // source, and two of those must not collide with each other.
    conn.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_account_roots_source
             ON account_roots(source) WHERE source IS NOT NULL;",
    )?;
    if !column_exists(conn, "accounts", "root_id")? {
        conn.execute_batch(
            "ALTER TABLE accounts ADD COLUMN root_id TEXT REFERENCES account_roots(id) ON DELETE CASCADE",
        )?;
    }

    // The old vocabulary mixed the institution kind with the product kind:
    // `bank`, `savings`, `investment` and `other` all described a product, and
    // two of them described the same one. `credit` is left alone — it is a
    // card, not a product, and the new vocabulary has no word for it.
    //
    // `updated_at` moves because the pull sends `type`: the phone has to learn
    // the new value or it keeps showing the old one.
    conn.execute(
        "UPDATE accounts SET type='cash', updated_at=?1 WHERE type IN ('bank','investment','other')",
        params![server_time_ms()],
    )?;

    // One root per source the accounts actually use.
    let sources: Vec<String> = {
        let mut stmt = conn.prepare(
            "SELECT DISTINCT source FROM accounts
             WHERE source IS NOT NULL AND source <> ''",
        )?;
        let rows = stmt
            .query_map([], |r| r.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    let now = server_time_ms();
    for source in sources {
        let existing: Option<String> = conn
            .query_row(
                "SELECT id FROM account_roots WHERE source=?1",
                params![source],
                |r| r.get(0),
            )
            .optional()?;
        let root_id = match existing {
            Some(id) => id,
            None => {
                let (name, kind) = crate::statements::root_for_source(&source);
                let id = uuid::Uuid::now_v7().to_string();
                conn.execute(
                    "INSERT INTO account_roots (id, name, kind, source, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                    params![id, name, kind, source, now],
                )?;
                id
            }
        };
        // Every account of the source, live or deleted: a deleted leaf still
        // belongs to its root, and the root's balance counts only the live
        // ones.
        conn.execute(
            "UPDATE accounts SET root_id=?1 WHERE source=?2",
            params![root_id, source],
        )?;
    }
    Ok(())
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> anyhow::Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        if row.get::<_, String>(1)? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Consistent pre-migration copy of the database, named for the version it was
/// taken at. Returns `None` for in-memory databases.
///
/// `VACUUM INTO` rather than `cp` because the database is live in WAL mode: a
/// copy of the main file can miss committed rows still sitting in the `-wal`
/// sidecar. It also compacts, and cannot run inside a transaction, so it runs
/// before the step's `BEGIN IMMEDIATE`.
fn snapshot(conn: &Connection, from_version: i64) -> anyhow::Result<Option<PathBuf>> {
    let Some(path) = db_path(conn)? else {
        return Ok(None);
    };
    let dir = path.parent().unwrap_or(Path::new(".")).join("snapshots");
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let target = dir.join(format!("maia.v{from_version}.db"));

    // Only one runner reaches here at a time (see [MigrationLock]), so checking the
    // target first is no longer a race.
    //
    // A snapshot for version N exists to hold the state from *before* N. Re-taking
    // one that is already good would capture a later state under an earlier name,
    // so it is kept. One that is unreadable is what an interrupted VACUUM leaves
    // behind, and it must be replaced rather than trusted.
    match fs::metadata(&target) {
        Ok(_) if is_readable_database(&target) => {
            tracing::debug!(path = %target.display(), "snapshot already captured");
            rotate_snapshots(&dir, SNAPSHOT_KEEP)?;
            return Ok(Some(target));
        }
        Ok(_) => {
            tracing::warn!(path = %target.display(), "replacing unreadable snapshot");
            fs::remove_file(&target)
                .with_context(|| format!("removing stale snapshot {}", target.display()))?;
        }
        Err(_) => {}
    }

    // `VACUUM INTO` takes a literal, not a bound parameter. This path is derived
    // from our own database file, never from a request.
    let escaped = target.to_string_lossy().replace('\'', "''");
    conn.execute_batch(&format!("VACUUM INTO '{escaped}'"))
        .with_context(|| format!("snapshotting database to {}", target.display()))?;
    rotate_snapshots(&dir, SNAPSHOT_KEEP)?;
    Ok(Some(target))
}

/// True when [path] looks like a SQLite database.
///
/// Checks the 16-byte file header rather than just opening the file, because a
/// zero-length file and a `VACUUM INTO` interrupted part way through both open
/// without error -- and trusting either as a rollback target would leave something
/// that cannot be restored.
fn is_readable_database(path: &Path) -> bool {
    const HEADER: &[u8; 16] = b"SQLite format 3\0";
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 16];
    file.read_exact(&mut header).is_ok() && &header == HEADER
}

/// Filesystem path of the database, or `None` for in-memory databases.
fn db_path(conn: &Connection) -> anyhow::Result<Option<PathBuf>> {
    let file: String = conn.query_row("PRAGMA database_list", [], |r| r.get(2))?;
    if file.is_empty() {
        return Ok(None);
    }
    Ok(Some(PathBuf::from(file)))
}

/// Keeps the `keep` most recent `maia.v<N>.db` snapshots and prunes the rest.
fn rotate_snapshots(dir: &Path, keep: usize) -> anyhow::Result<()> {
    let mut snapshots: Vec<(i64, PathBuf)> = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Some(version) = name
            .strip_prefix("maia.v")
            .and_then(|rest| rest.strip_suffix(".db"))
            .and_then(|digits| digits.parse::<i64>().ok())
        else {
            continue;
        };
        snapshots.push((version, entry.path()));
    }
    // Highest version first, so the tail we skip holds the oldest.
    snapshots.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    for (_, stale) in snapshots.into_iter().skip(keep) {
        tracing::info!(path = %stale.display(), "pruning old snapshot");
        let _ = fs::remove_file(stale);
    }
    Ok(())
}

pub fn server_time_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;
    use std::sync::Arc;

    /// Applies the migrations after the database's version up to [version],
    /// as `migrate` does: for a test of a migration later ones undo.
    fn migrate_through(conn: &Connection, version: i64) {
        let current = user_version(conn).unwrap();
        for (v, step) in MIGRATIONS.iter().filter(|(v, _)| *v > current && *v <= version) {
            match step {
                Step::Sql(sql) => conn.execute_batch(sql).unwrap(),
                Step::Guarded(f) => f(conn).unwrap(),
            }
            set_user_version(conn, *v).unwrap();
        }
    }

    /// A scratch directory, removed when the test ends.
    fn temp_dir(tag: &str) -> crate::Scratch {
        crate::Scratch::new(tag)
    }

    /// A connection with no schema and no version stamp — the state of a
    /// database from before versioning existed.
    fn legacy_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")
            .unwrap();
        conn
    }

    /// The version just below the latest, whose snapshot always survives.
    ///
    /// A migration from scratch takes the snapshots `v0`..`v(LATEST-1)`, and
    /// the rotation keeps the newest ones, so the snapshot of this version is
    /// there whatever the version number grows to. A test that hard-codes `v1`
    /// stops working the moment there are more versions than snapshots kept.
    fn latest_below() -> i64 {
        super::LATEST_VERSION - 1
    }

    /// v6 adds the recipe's final weight after cooking, nullable so legacy
    /// recipes keep resolving against their raw component sum.
    #[test]
    fn foods_gain_cooked_weight_column() {
        let pool = init_memory().unwrap();
        let conn = pool.get().unwrap();
        assert!(column_exists(&conn, "foods", "cooked_weight").unwrap());
        conn.execute(
            "INSERT INTO foods (id, name, created_at, updated_at) VALUES ('f1','Granola',1,1)",
            [],
        )
        .unwrap();
        let value: Option<f64> = conn
            .query_row("SELECT cooked_weight FROM foods WHERE id='f1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(value, None);
    }

    /// Fresh databases go straight to the current version.
    #[test]
    fn fresh_db_reaches_latest_version() {
        let pool = init_memory().unwrap();
        let conn = pool.get().unwrap();
        assert_eq!(super::user_version(&conn).unwrap(), super::LATEST_VERSION);
        let count: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(
            count >= 30,
            "expected the v1 schema to be created, saw {count} tables"
        );
    }

    /// v24: an account's mail goes with it, the same message cannot be stored
    /// twice, and an account whose events are still tasks cannot be removed.
    #[test]
    fn removing_a_mail_account_takes_its_mail_but_waits_for_its_events() {
        let pool = init_memory().unwrap();
        let conn = pool.get().unwrap();
        conn.execute_batch(
            "INSERT INTO mail_accounts (id, provider, address, created_at, updated_at)
                VALUES ('a', 'google', 'me@example.com', 1, 1);
             INSERT INTO mail_cursors VALUES ('a', 'mailbox', '42');
             INSERT INTO mail_messages (id, account_id, external_id, folder, received_at, created_at, updated_at)
                VALUES ('m', 'a', 'x', 'inbox', 1, 1, 1);
             INSERT INTO mail_labels (id, account_id, external_id, name) VALUES ('l', 'a', 'L', 'Work');
             INSERT INTO mail_message_labels VALUES ('m', 'l');
             INSERT INTO tasks (id, date, title, done, carry_over, sort_order, created_at, updated_at)
                VALUES ('t', 1, 'Standup', 0, 0, 0, 1, 1);
             INSERT INTO task_events VALUES ('t', 'a', 'e', 1);",
        )
        .unwrap();
        assert!(
            conn.execute(
                "INSERT INTO mail_messages (id, account_id, external_id, folder, received_at, created_at, updated_at)
                 VALUES ('again', 'a', 'x', 'inbox', 1, 1, 1)",
                [],
            )
            .is_err()
        );

        let remove = || conn.execute("DELETE FROM mail_accounts WHERE id = 'a'", []);
        assert!(remove().is_err(), "its event is still a task");
        conn.execute("DELETE FROM task_events WHERE account_id = 'a'", [])
            .unwrap();
        remove().unwrap();
        for table in [
            "mail_cursors",
            "mail_messages",
            "mail_labels",
            "mail_message_labels",
        ] {
            let left: i64 = conn
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(left, 0, "{table}");
        }
    }

    /// v19 fills `met` for catalogue rows and bumps them so phones pull the
    /// value; user-created rows (no body part) and rows that already have a
    /// value are left alone.
    #[test]
    fn migration_v19_fills_exercise_met_for_catalogue_rows() {
        let conn = legacy_db();
        super::migrate(&conn).unwrap();
        for (id, body_part, equipment, met) in [
            ("walking", Some("Cardio"), Some("Body weight"), None),
            ("bench", Some("Chest"), Some("Barbell"), None),
            ("custom", None, None, None),
            ("rated", Some("Chest"), Some("Barbell"), Some(5.5)),
        ] {
            conn.execute(
                "INSERT INTO exercises (id, name, exercise_type, body_part, equipment, created_at, updated_at, met)
                 VALUES (?1, ?1, 'cardio', ?2, ?3, 1, 1000, ?4)",
                params![id, body_part, equipment, met],
            )
            .unwrap();
        }

        super::set_user_version(&conn, 18).unwrap();
        super::migrate(&conn).unwrap();

        let read = |id: &str| -> (Option<f64>, i64) {
            conn.query_row(
                "SELECT met, updated_at FROM exercises WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        let (met, updated) = read("walking");
        assert_eq!(met, Some(3.5));
        assert!(updated > 1000, "a filled row must be re-pulled");
        assert_eq!(read("bench").0, Some(3.5));
        assert_eq!(read("custom"), (None, 1000));
        assert_eq!(read("rated"), (Some(5.5), 1000));
    }

    /// v29 turns each learned name into a product linked to its ingredient (its
    /// code joining it), sees every product line of a read receipt, food or not,
    /// and drops `product_aliases`.
    #[test]
    fn migration_v29_moves_learned_names_into_products_and_sees_every_line() {
        let conn = legacy_db();
        super::migrate(&conn).unwrap();
        conn.execute_batch(
            r#"CREATE TABLE product_aliases (
                store_id TEXT NOT NULL, printed TEXT NOT NULL, ingredient_id TEXT NOT NULL, package_grams REAL,
                source TEXT NOT NULL, receipt_id TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
                PRIMARY KEY (store_id, printed));
            INSERT INTO stores (id, name, created_at, updated_at) VALUES ('lidl', 'Lidl', 1, 1);
            INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at)
                VALUES ('milk', 'Milk', 1, 1, 1, 1, 1, 1);
            INSERT INTO receipts (id, local_path, parsed, parsed_json, store_id, created_at, updated_at) VALUES ('r1', '', 1,
                '{"merchant":"Lidl","date":"2026-09-01","total":3,"currency":"EUR","items":[
                  {"name":"MLIJEKO SVJEZE","price":1,"currency":"EUR","code":"12345"},
                  {"name":"DOMESTOS","price":2,"currency":"EUR"},
                  {"name":"POVRATNA","price":0.1,"currency":"EUR","kind":"deposit"}]}', 'lidl', 1, 1);
            INSERT INTO product_aliases VALUES ('lidl', 'mlijeko svjeze', 'milk', 1000, 'manual', 'r1', 1, 1),
                ('lidl', 'code:12345', 'milk', 1000, 'manual', 'r1', 1, 1);
            INSERT INTO receipt_effects (id, receipt_id, kind, target_table, target_id, line, before_json, after_json, source, created_at)
                VALUES ('e1', 'r1', 'product_alias_learned', 'product_aliases', 'lidl|mlijeko svjeze', 0, '{}',
                '{"printed":"MLIJEKO SVJEZE","key":"mlijeko svjeze","storeId":"lidl","ingredientId":"milk"}', 'manual', 1);"#,
        )
        .unwrap();
        super::set_user_version(&conn, 28).unwrap();
        super::migrate(&conn).unwrap();

        let one = |sql: &str| -> String {
            conn.query_row(sql, [], |r| r.get::<_, rusqlite::types::Value>(0))
                .map(|v| format!("{v:?}"))
                .unwrap()
        };
        assert_eq!(
            one("SELECT count(*) FROM products"),
            "Integer(1)",
            "milk; the cleaner, which nobody named, has none (since the products of lines are chosen)"
        );
        assert_eq!(
            one("SELECT name FROM products WHERE ingredient_id = 'milk'"),
            r#"Text("MLIJEKO SVJEZE")"#
        );
        assert_eq!(
            one(
                "SELECT count(DISTINCT product_id) FROM product_keys WHERE key IN ('mlijeko svjeze', 'code:12345')"
            ),
            "Integer(1)"
        );
        assert_eq!(
            one("SELECT count(*) FROM product_sightings WHERE receipt_id = 'r1'"),
            "Integer(1)"
        );
        assert_eq!(
            one(
                "SELECT count(*) FROM product_sightings s JOIN products p ON p.id = s.product_id WHERE s.line = 0 AND p.ingredient_id = 'milk'"
            ),
            "Integer(1)"
        );
        assert_eq!(
            one("SELECT target_table FROM receipt_effects WHERE id = 'e1'"),
            r#"Text("product_keys")"#
        );
        assert!(!super::table_exists(&conn, "product_aliases").unwrap());
    }

    /// v5 repairs legacy body-part exercise types without making phones
    /// re-pull the catalogue.
    #[test]
    fn migration_v5_normalizes_exercise_types_without_bumping_updated_at() {
        let conn = legacy_db();
        super::migrate(&conn).unwrap();

        let rows = [
            ("e1", "Chest", "Chest", 1000i64),
            ("e2", "Cardio", "Cardio", 2000),
            ("e3", "Weightlifting", "Chest", 3000),
            ("e4", "Yoga", "Hips", 4000),
            ("e5", "Cardio", "Cardio", 5000),
        ];
        for (id, exercise_type, body_part, updated_at) in rows {
            conn.execute(
                "INSERT INTO exercises (id, name, exercise_type, body_part, created_at, updated_at)
                 VALUES (?1, ?1, ?2, ?3, ?4, ?4)",
                params![id, exercise_type, body_part, updated_at],
            )
            .unwrap();
        }

        // Re-run from v5 against the already-created schema. A set `met` keeps
        // v19 (which fills it and bumps `updated_at` on purpose) out of this
        // test of v5.
        conn.execute("UPDATE exercises SET met = 1.0", []).unwrap();
        super::set_user_version(&conn, 4).unwrap();
        super::migrate(&conn).unwrap();

        let expected = [
            ("e1", "weightlifting", 1000i64),
            ("e2", "cardio", 2000),
            ("e3", "weightlifting", 3000),
            ("e4", "weightlifting", 4000),
            ("e5", "cardio", 5000),
        ];
        for (id, exercise_type, updated_at) in expected {
            let (actual_type, actual_updated): (String, i64) = conn
                .query_row(
                    "SELECT exercise_type, updated_at FROM exercises WHERE id = ?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(actual_type, exercise_type, "wrong type for {id}");
            assert_eq!(
                actual_updated, updated_at,
                "v5 must not bump updated_at for {id}"
            );
        }
    }

    /// Running the runner again on an up-to-date database does nothing.
    #[test]
    fn migrate_is_idempotent() {
        let pool = init_memory().unwrap();
        let conn = pool.get().unwrap();
        super::migrate(&conn).unwrap();
        super::migrate(&conn).unwrap();
        assert_eq!(super::user_version(&conn).unwrap(), super::LATEST_VERSION);
    }

    /// v12 releases the entries a dead statement was holding.
    ///
    /// A `duplicate` means another statement holds the same content, and only
    /// a live statement may hold it: a discarded or ignored one claims
    /// nothing. The entries marked that way kept the verdict they were given,
    /// so an entry whose claimer had since been discarded stayed unimportable
    /// for good.
    #[test]
    fn migration_v12_releases_the_entries_a_dead_statement_was_holding() {
        let pool = init_memory().unwrap();
        let conn = pool.get().unwrap();
        super::migrate(&conn).unwrap();

        for (id, deleted_at, status) in [
            ("gone", Some(99i64), "staged"),
            ("ignored", None, "ignored"),
            ("other", None, "staged"),
            ("live", None, "imported"),
        ] {
            conn.execute(
                "INSERT INTO bank_statements
                    (id, source, institution, account_name, currency_code, source_hash,
                     source_key, status, created_at, updated_at, deleted_at)
                 VALUES (?1, 'credit_agricole', 'CA', 'Account', 'EUR', ?1, ?1, ?2, 1, 1, ?3)",
                params![id, status, deleted_at],
            )
            .unwrap();
        }
        // The lines the other statements hold, and the copies of them that
        // were marked as duplicates of those.
        for (id, statement, status, duplicate_of) in [
            ("l1", "gone", "pending", None),
            ("l2", "ignored", "pending", None),
            ("l3", "other", "pending", None),
            ("l4", "live", "imported", None),
            ("l5", "live", "duplicate", Some("l1")),
            ("l6", "live", "duplicate", Some("l2")),
            ("l7", "live", "duplicate", Some("l3")),
        ] {
            conn.execute(
                "INSERT INTO bank_statement_lines
                    (id, statement_id, posted_at, description, amount, currency_code,
                     line_kind, fingerprint, dedupe_key, duplicate_of, status,
                     created_at, updated_at)
                 VALUES (?1, ?2, 1, 'x', -1.0, 'EUR', 'debit', ?1, ?1, ?3, ?4, 1, 1)",
                params![id, statement, duplicate_of, status],
            )
            .unwrap();
        }

        // Run v12 against the already-created schema. The version is the one
        // v12 leaves behind, written out rather than derived: the point of
        // this test is v12, and a later version must not shift it.
        super::set_user_version(&conn, 11).unwrap();
        super::migrate(&conn).unwrap();

        let state = |id: &str| -> (String, Option<String>) {
            conn.query_row(
                "SELECT status, duplicate_of FROM bank_statement_lines WHERE id=?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!(
            state("l5"),
            ("pending".to_string(), None),
            "the claim of a discarded statement is released"
        );
        assert_eq!(
            state("l6"),
            ("pending".to_string(), None),
            "the claim of an ignored statement is released"
        );
        assert_eq!(
            state("l7"),
            ("duplicate".to_string(), Some("l3".to_string())),
            "a live statement still holds its claim"
        );

        // The statement that held them stops saying "imported" once it has
        // entries waiting again.
        let status: String = conn
            .query_row(
                "SELECT status FROM bank_statements WHERE id='live'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "partial");
    }

    /// v13 gives the accounts a tree: a root for the institution, the accounts
    /// as its leaves, and a `type` that says what the account holds.
    /// v35 turns the reading pipelines into strategies: the usual and the
    /// better models, every usual model, and, when a reading escalated, the
    /// usual then the better models until complete, which reads new receipts.
    /// Field trust and the error log of the better task join the usual one,
    /// and a read that was escalating is queued again.
    #[test]
    fn migration_v35_turns_the_reading_pipelines_into_strategies() {
        let pool = init_memory().unwrap();
        let conn = pool.get().unwrap();
        super::migrate(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO ai_models (id, provider, model, vision, created_at, updated_at) VALUES
               ('a', 'openai', 'a', 1, 1, 1), ('b', 'openai', 'b', 1, 1, 1),
               ('g', 'gemini', 'g', 1, 1, 1), ('t', 'openai', 't', 0, 1, 1);
             INSERT INTO ai_routes (task, position, model_id) VALUES
               ('receipt_ocr', 0, 'a'), ('receipt_ocr', 1, 'b'),
               ('receipt_ocr_better', 0, 'g'),
               ('statement_extraction', 0, 't'),
               ('receipt_matching', 0, 't');
             INSERT INTO ai_field_trust (task, field_group, position, model_id) VALUES
               ('receipt_ocr', 'date', 0, 'a'),
               ('receipt_ocr_better', 'date', 0, 'a'), ('receipt_ocr_better', 'date', 1, 'g');
             INSERT INTO ai_settings (key, value) VALUES ('receipt_escalate', 'auto');
             INSERT INTO model_errors (id, created_at, task, model_id, kind, detail)
               VALUES ('e', 1, 'receipt_ocr_better', 'g', 'timeout', 'slow');
             INSERT INTO document_reads (kind, key, state, updated_at)
               VALUES ('receipt', 'r', 'escalating', 1);",
        )
        .unwrap();
        super::set_user_version(&conn, 34).unwrap();
        super::migrate(&conn).unwrap();

        let setup = maia_read::ai_setup::load(&conn).unwrap();
        let named = |kind, name: &str| {
            setup
                .strategies
                .iter()
                .find(|s| s.kind == kind && s.name == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        use maia_read::ai_setup::{Logic, ReadKind};
        let steps = |s: &maia_read::ai_setup::Strategy| -> Vec<String> {
            s.steps.iter().map(|r| r.model_id.clone()).collect()
        };
        let both = named(ReadKind::Receipt, "Usual, then better models");
        assert_eq!(
            (both.logic, steps(both)),
            (
                Logic::UntilComplete,
                vec!["a".into(), "b".into(), "g".into()]
            )
        );
        assert_eq!(setup.automatic(ReadKind::Receipt), Some(both));
        assert_eq!(steps(named(ReadKind::Receipt, "Better models")), ["g"]);
        assert_eq!(
            named(ReadKind::Receipt, "Every usual model").logic,
            Logic::Every
        );
        let statements = named(ReadKind::Statement, "Usual models");
        assert_eq!(setup.automatic(ReadKind::Statement), Some(statements));
        assert_eq!(
            setup.routes.keys().copied().collect::<Vec<_>>(),
            ["receipt_matching"],
            "only matching keeps a pipeline"
        );
        let trust = maia_read::ai_setup::trust(&conn, maia_read::config::Task::ReceiptOcr).unwrap();
        assert_eq!(trust["date"], ["a", "g"]);
        let (task, state): (String, String) = conn
            .query_row(
                "SELECT (SELECT task FROM model_errors), (SELECT state FROM document_reads)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((task.as_str(), state.as_str()), ("receipt_ocr", "queued"));
    }

    /// v37 adds the scheduled reading's tables and 3 tries, keeping tries
    /// already set.
    #[test]
    fn migration_v37_adds_scheduled_reading() {
        let pool = init_memory().unwrap();
        let conn = pool.get().unwrap();
        let setting = |key: &str| -> Option<String> {
            conn.query_row("SELECT value FROM ai_settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()
            .unwrap()
        };
        let again = |sql: &str| {
            conn.execute_batch(&format!(
                "DROP TABLE ai_call_counts; DROP TABLE scheduled_attempts;
                 DROP TABLE IF EXISTS scheduled_runs; {sql}"
            ))
            .unwrap();
            super::set_user_version(&conn, 36).unwrap();
            migrate_through(&conn, 37);
        };
        again("");
        assert_eq!(setting("schedule_max_tries").as_deref(), Some("3"));

        again("UPDATE ai_settings SET value = '5' WHERE key = 'schedule_max_tries';");
        assert_eq!(setting("schedule_max_tries").as_deref(), Some("5"));
        for table in ["ai_call_counts", "scheduled_attempts", "scheduled_runs"] {
            let n: i64 = conn
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 0, "{table}");
        }
    }

    /// v38 counts calls by service and lets a service and a model have their
    /// own daily limits; the one global limit is gone.
    #[test]
    fn migration_v38_limits_cloud_calls_per_service_and_model() {
        let pool = init_memory().unwrap();
        let conn = pool.get().unwrap();
        super::migrate(&conn).unwrap();
        for (table, column) in [
            ("ai_call_counts", "service"),
            ("ai_models", "calls_per_day"),
            ("ai_service_limits", "calls_per_day"),
        ] {
            assert!(
                super::column_exists(&conn, table, column).unwrap(),
                "{table}.{column}"
            );
        }
        conn.execute_batch(
            "INSERT INTO ai_settings (key, value) VALUES ('cloud_calls_per_day', '20');",
        )
        .unwrap();
        super::set_user_version(&conn, 37).unwrap();
        super::migrate(&conn).unwrap();
        let left: i64 = conn
            .query_row(
                "SELECT count(*) FROM ai_settings WHERE key = 'cloud_calls_per_day'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0, "run twice, and the global limit is gone");
    }

    /// v39 turns the text of a failed read into a structured failure, with each
    /// model's recorded outcome, and running it again changes nothing.
    #[test]
    fn migration_v39_structures_read_failures() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        super::migrate(&conn).unwrap();
        conn.execute_batch(
            "ALTER TABLE document_reads ADD COLUMN last_error TEXT;
             ALTER TABLE document_reads DROP COLUMN last_failure;
             ALTER TABLE receipts DROP COLUMN match_error;
             INSERT INTO receipts (id, local_path, parse_error, created_at, updated_at) VALUES ('r', '', 'long', 1, 1);
             INSERT INTO document_reads (kind, key, state, last_error, updated_at) VALUES
               ('receipt', 'r', 'needs_review', 'every model failed: gemma (g/m:free): 429: busy', 1);
             INSERT INTO receipt_readings (id, receipt_id, run_id, position, cause, provider, model_id, model, outcome, duration_ms, prompt_hash, schema_hash, image_bytes, image_mime, created_at) VALUES
               ('a', 'r', 'u', 0, 'upload', 'openai', 'gemma', 'g/m:free', 'rate_limited', 1, '', '', 1, '', 1);",
        )
        .unwrap();
        for _ in 0..2 {
            super::set_user_version(&conn, 38).unwrap();
            super::migrate(&conn).unwrap();
            let summary: String = conn
                .query_row("SELECT parse_error FROM receipts", [], |r| r.get(0))
                .unwrap();
            assert_eq!(summary, "gemma: rate limited");
            let failure = crate::reads::load(&conn, crate::reads::Kind::Receipt, "r")
                .unwrap()
                .unwrap()
                .last_failure
                .unwrap();
            assert_eq!(failure.attempts[0].error, "429: busy");
        }
        assert!(super::column_exists(&conn, "receipts", "match_error").unwrap());
        assert!(!super::column_exists(&conn, "document_reads", "last_error").unwrap());
    }

    /// v40 adds the event log and its cursors, empty, and running it again
    /// changes nothing.
    #[test]
    fn migration_v40_adds_events() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        migrate_through(&conn, 40);
        for _ in 0..2 {
            super::set_user_version(&conn, 39).unwrap();
            migrate_through(&conn, 40);
            for table in ["events", "event_cursors"] {
                assert!(super::table_exists(&conn, table).unwrap(), "{table}");
                let n: i64 = conn
                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                    .unwrap();
                assert_eq!(n, 0, "{table}");
            }
        }
        let bad = conn.execute(
            "INSERT INTO events (id, at, kind, class, actor_kind)
             VALUES ('x', 1, 'nodot', 'signal', 'system')",
            [],
        );
        assert!(bad.is_err(), "a kind is <subject>.<verb>");
    }

    /// v45: a product's grams become an amount in g, its facts field
    /// `package`; each sighting gets its line's package from what it
    /// recorded (a 1 kg package read as a weighed kilo too, a weighed line
    /// none); a product without one takes the one its sightings agree on,
    /// as a `receipt` fact and its event, and none when they disagree.
    #[test]
    fn migration_v45_gives_sightings_and_products_their_package() {
        let conn = Connection::open_in_memory().unwrap();
        migrate_through(&conn, 44);
        conn.execute_batch(
            "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('lidl', 'Lidl', 1, 1);
             INSERT INTO receipts (id, local_path, created_at) VALUES ('r1', '', 1), ('r2', '', 2);
             INSERT INTO products (id, store_id, name, package_grams, created_at, updated_at) VALUES
                ('set', 'lidl', 'SIR', 500, 1, 1),
                ('chips', 'lidl', 'DORITOS PAPRIKA 160G', NULL, 1, 1),
                ('meat', 'lidl', 'CARSKA MJE.S-BUDGET 1 kg', NULL, 1, 1),
                ('chicken', 'lidl', 'PRSA PILEĆA K PLU', NULL, 1, 1),
                ('beer', 'lidl', 'PIVO', NULL, 1, 1);
             INSERT INTO product_facts (id, product_id, field, value, source, created_at) VALUES
                ('f1', 'set', 'package_grams', '500', 'manual', 1);
             INSERT INTO product_sightings (receipt_id, line, product_id, printed, quantity, unit, unit_price, price, currency, seen_at, created_at) VALUES
                ('r1', 0, 'chips', 'DORITOS PAPRIKA 160G', 1, 'pcs', 1.99, 1.99, 'EUR', 10, 1),
                ('r2', 0, 'chips', 'DORITOS PAPRIKA 160G', 2, 'pcs', 1.99, 3.98, 'EUR', 20, 1),
                ('r1', 1, 'meat', 'CARSKA MJE.S-BUDGET 1 kg', 1, 'kg', 2.99, 2.99, 'EUR', 10, 1),
                ('r1', 2, 'chicken', 'PRSA PILEĆA K PLU', 0.709, 'kg', 7.39, 5.24, 'EUR', 10, 1),
                ('r1', 3, 'beer', 'PIVO 0,5L', 1, 'pcs', NULL, 1, 'EUR', 10, 1),
                ('r2', 1, 'beer', 'PIVO 6x0,33L', 1, 'pcs', NULL, 6, 'EUR', 20, 1);",
        )
        .unwrap();
        migrate_through(&conn, 45);
        let package = |id: &str| {
            crate::matching::catalog::package_of(&conn, id)
                .unwrap()
                .map(|p| p.to_string())
        };
        assert_eq!(package("set").as_deref(), Some("500 g"));
        assert_eq!(package("chips").as_deref(), Some("160 g"));
        assert_eq!(package("meat").as_deref(), Some("1 kg"));
        assert_eq!(package("chicken"), None, "weighed");
        assert_eq!(package("beer"), None, "its sightings disagree");
        let sighted: Vec<(String, Option<f64>, Option<String>, Option<u32>)> = conn
            .prepare(
                "SELECT product_id, package_amount, package_unit, package_count FROM product_sightings
                  WHERE product_id = 'beer' ORDER BY seen_at",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            sighted,
            [
                ("beer".into(), Some(500.0), Some("ml".into()), Some(1)),
                ("beer".into(), Some(1980.0), Some("ml".into()), Some(6)),
            ]
        );
        let facts: Vec<(String, String, Option<String>, String, Option<String>)> = conn
            .prepare(
                "SELECT product_id, field, value, source, reference FROM product_facts
                  WHERE field LIKE 'package%' ORDER BY product_id",
            )
            .unwrap()
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            facts,
            [
                (
                    "chips".into(),
                    "package".into(),
                    Some("160 g".into()),
                    "receipt".into(),
                    Some("r2".into())
                ),
                (
                    "meat".into(),
                    "package".into(),
                    Some("1 kg".into()),
                    "receipt".into(),
                    Some("r1".into())
                ),
                (
                    "set".into(),
                    "package".into(),
                    Some("500 g".into()),
                    "manual".into(),
                    None
                ),
            ]
        );
        let changed: i64 = conn
            .query_row(
                "SELECT count(*) FROM events WHERE kind = 'product.changed' AND actor_kind = 'rule'
                   AND json_extract(after_json, '$.package') IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(changed, 2);

        // Again, as on a database already at v45: nothing changes.
        conn.pragma_update(None, "user_version", 44).unwrap();
        migrate_through(&conn, 45);
        assert_eq!(
            conn.query_row(
                "SELECT count(*) FROM product_facts WHERE field = 'package'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            3
        );
    }

    /// v43 makes the scheduled reading the workflow "Read what is left": its
    /// window, its strategies (one that is gone reads none), its tries per
    /// document; every run is copied, a window run as a daily one, one a
    /// restart cut short as cancelled; `scheduled_runs` and the keys go.
    /// v44 seeds "Read new receipts", on, read on `receipt.uploaded`, with
    /// its cursor at the last event so no upload before the engine is missed.
    #[test]
    fn migration_v44_seeds_read_new_receipts() {
        let conn = Connection::open_in_memory().unwrap();
        migrate_through(&conn, 43);
        conn.execute(
            "INSERT INTO events (id, at, kind, class, actor_kind) VALUES ('e', 1, 'receipt.read', 'signal', 'system')",
            [],
        )
        .unwrap();
        migrate_through(&conn, 44);
        let w = crate::workflows::get(&conn, READ_NEW_RECEIPTS).unwrap().unwrap();
        assert!(w.enabled && w.seeded);
        assert_eq!(w.name, "Read new receipts");
        assert_eq!(w.kinds(), ["receipt.uploaded"]);
        assert_eq!(w.steps[0].step, "read_receipt");
        assert_eq!(crate::events::cursor(&conn, &w.consumer()).unwrap(), Some(1));
        crate::workflows::check::workflow(&crate::workflows::Registry::builtin(), &conn, &w).unwrap();
    }

    #[test]
    fn migration_v43_makes_the_scheduled_reading_a_workflow() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        migrate_through(&conn, 42);
        conn.execute_batch(
            r#"INSERT INTO ai_strategies (id, kind, name, logic, position, created_at, updated_at)
                 VALUES ('night', 'receipt', 'Night', 'first', 0, 1, 1);
               INSERT OR REPLACE INTO ai_settings (key, value) VALUES
                 ('receipt_scheduled_strategy', 'night'), ('statement_scheduled_strategy', 'gone'),
                 ('schedule_window_start', '23:30'), ('schedule_window_end', '01:00'),
                 ('schedule_max_tries', '5');
               INSERT INTO scheduled_runs (id, started_at, ended_at, trigger, summary) VALUES
                 ('a', 10, 20, 'window', '{"receipts":{"strategy":"Night","chosen":2,"read":2,"settled":2,"needsReview":0,"failed":0,"refused":0,"left":0},"statements":null,"cloudCalls":4,"stopped":null}'),
                 ('b', 30, 30, 'manual', '{"interrupted":true}'),
                 ('c', 40, NULL, 'manual', NULL);"#,
        )
        .unwrap();
        migrate_through(&conn, 43);

        let (enabled, triggers, steps, seeded): (bool, String, String, bool) = conn
            .query_row(
                "SELECT enabled, triggers_json, steps_json, seeded FROM workflows WHERE id = ?1",
                [READ_WHAT_IS_LEFT],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        let json = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
        assert!(enabled && seeded);
        assert_eq!(
            json(&triggers),
            serde_json::json!([{"kind": "daily", "start": "23:30", "end": "01:00"}])
        );
        assert_eq!(
            json(&steps),
            serde_json::json!([
                {"step": "read_receipts", "settings": {"strategy": "night", "triesPerDocument": 5}},
                {"step": "read_statements", "settings": {"triesPerDocument": 5}},
            ])
        );
        let runs: Vec<(String, String, String, i64, Option<String>)> = conn
            .prepare(
                "SELECT id, trigger, state, ended_at, summary_json FROM workflow_runs ORDER BY id",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let states: Vec<_> = runs
            .iter()
            .map(|(id, t, s, ended, _)| (id.as_str(), t.as_str(), s.as_str(), *ended))
            .collect();
        assert_eq!(
            states,
            [
                ("a", "daily", "done", 20),
                ("b", "manual", "cancelled", 30),
                ("c", "manual", "cancelled", 40)
            ]
        );
        let a = json(runs[0].4.as_deref().unwrap());
        assert_eq!((a["changed"].clone(), a["cloudCalls"].clone()), (serde_json::json!(true), serde_json::json!(4)));
        assert_eq!(a["steps"][0]["step"], "read_receipts");
        assert_eq!(a["steps"][0]["summary"]["read"], 2);
        assert_eq!(
            a["steps"][0]["summary"]["words"],
            "2 receipts read: 2 settled, 0 to review, 0 failed"
        );
        assert_eq!(a["steps"].as_array().unwrap().len(), 1);
        assert!(!table_exists(&conn, "scheduled_runs").unwrap());
        let keys: i64 = conn
            .query_row("SELECT count(*) FROM ai_settings WHERE key LIKE 'schedule%'
                           OR key LIKE '%scheduled_strategy'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(keys, 0);

        // Again, as on a database already at v43: nothing changes.
        set_user_version(&conn, 42).unwrap();
        migrate_through(&conn, 43);
        let n: i64 = conn
            .query_row("SELECT count(*) FROM workflow_runs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 3);
    }

    /// v42 adds the workflows and their runs, empty, and running it again
    /// changes nothing.
    #[test]
    fn migration_v42_adds_workflows() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        migrate_through(&conn, 42);
        for _ in 0..2 {
            super::set_user_version(&conn, 41).unwrap();
            migrate_through(&conn, 42);
            for table in ["workflows", "workflow_runs"] {
                assert!(super::table_exists(&conn, table).unwrap(), "{table}");
                let n: i64 = conn
                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                    .unwrap();
                assert_eq!(n, 0, "{table}");
            }
        }
        conn.execute_batch(
            "INSERT INTO workflows (id, name, created_at, updated_at) VALUES ('w', 'W', 1, 1)",
        )
        .unwrap();
        let bad = conn.execute(
            "INSERT INTO workflow_runs (id, workflow_id, trigger, started_at, state)
             VALUES ('r', 'w', 'manual', 1, 'queued')",
            [],
        );
        assert!(bad.is_err(), "a run is running, done, failed or cancelled");
    }

    /// v41 writes one change event per receipt effect and product fact, with
    /// its id and time, and running it again adds none.
    #[test]
    fn migration_v41_backfills_effects_and_facts_as_events() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        super::migrate(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('s', 'Lidl', 1, 1);
             INSERT INTO receipts (id, local_path, created_at, updated_at) VALUES ('r', '', 1, 1);
             INSERT INTO products (id, store_id, name, created_at, updated_at) VALUES ('p', 's', 'MLIJEKO', 5, 5);
             INSERT INTO receipt_effects (id, receipt_id, kind, target_table, target_id, before_json, after_json, source, model, created_at, undone_at) VALUES
               ('e1', 'r', 'store_resolved', 'stores', 's', '{}', '{\"storeId\":\"s\"}', 'ai', 'gemma', 3, 4),
               ('e2', 'r', 'transaction_linked', 'transactions', 't', '{}', '{}', 'auto', NULL, 6, NULL);
             INSERT INTO product_facts (id, product_id, field, value, source, reference, created_at) VALUES
               ('f1', 'p', 'name', 'MLIJEKO', 'receipt', 'r', 5),
               ('f2', 'p', 'category', 'food', 'manual', NULL, 7),
               ('f3', 'p', 'merged', 'q', 'manual', NULL, 8);
             DELETE FROM events;",
        )
        .unwrap();
        for _ in 0..2 {
            super::set_user_version(&conn, 40).unwrap();
            super::migrate(&conn).unwrap();
            let events: Vec<(String, i64, String, String, Option<String>, Option<i64>)> = conn
                .prepare(
                    "SELECT id, at, kind, actor_kind, actor, undone_at FROM events ORDER BY seq",
                )
                .unwrap()
                .query_map([], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                })
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            let row = |id: &str, at, kind: &str, actor_kind: &str, actor: Option<&str>, undone| {
                (
                    id.to_string(),
                    at,
                    kind.to_string(),
                    actor_kind.to_string(),
                    actor.map(Into::into),
                    undone,
                )
            };
            assert_eq!(
                events,
                [
                    row("e1", 3, "receipt.effect", "model", Some("gemma"), Some(4)),
                    row("f1", 5, "product.created", "rule", None, None),
                    row("e2", 6, "receipt.effect", "rule", None, None),
                    row("f2", 7, "product.changed", "user", None, None),
                    row("f3", 8, "product.merged", "user", None, None),
                ]
            );
        }
    }

    /// v36 adds instruments beside the trades: a trade and an opening position
    /// from before it are resolved to one each and keep working, and an ISIN or
    /// CUSIP names one instrument only.
    #[test]
    fn migration_v36_adds_instruments_and_keeps_existing_trades() {
        let pool = init_memory().unwrap();
        let conn = pool.get().unwrap();
        super::migrate(&conn).unwrap();
        conn.execute_batch(
            "DROP TABLE transaction_instruments; DROP TABLE instrument_aliases;
             DROP INDEX idx_trades_instrument; DROP INDEX idx_opening_positions_instrument;
             ALTER TABLE trades DROP COLUMN instrument_id;
             ALTER TABLE opening_positions DROP COLUMN instrument_id;
             DROP TABLE instruments;
             INSERT INTO accounts (id, name, type, opening_balance, created_at, updated_at)
               VALUES ('sec', 'Securities', 'securities', 0, 1, 1);
             INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used,
               account_id, to_account_id, date, created_at)
               VALUES ('t1', 'transfer', 10, 'USD', 10, 1, 'sec', 'sec', 1, 1);
             INSERT INTO trades (transaction_id, side, symbol, quantity, created_at)
               VALUES ('t1', 'buy', 'VOO', 1, 1);
             INSERT INTO opening_positions (account_id, symbol, quantity, cost_basis, as_of, created_at)
               VALUES ('sec', 'INTC', 5, 100, 1, 1);",
        )
        .unwrap();
        super::set_user_version(&conn, 35).unwrap();
        super::migrate(&conn).unwrap();

        let unresolved: (Option<String>, Option<String>) = conn
            .query_row(
                "SELECT (SELECT instrument_id FROM trades), (SELECT instrument_id FROM opening_positions)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(
            matches!(&unresolved, (Some(a), Some(b)) if a != b),
            "the backfill resolves what was booked: {unresolved:?}"
        );
        assert_eq!(maia_read::trades::positions(&conn).unwrap().len(), 2);

        let add = |id: &str, isin: &str| {
            conn.execute(
                "INSERT INTO instruments (id, isin, created_at, updated_at) VALUES (?1, ?2, 1, 1)",
                params![id, isin],
            )
        };
        add("a", "US9229083632").unwrap();
        assert!(
            add("b", "US9229083632").is_err(),
            "one ISIN, one instrument"
        );
        conn.execute(
            "INSERT INTO instruments (id, created_at, updated_at) VALUES ('c', 1, 1), ('d', 1, 1)",
            [],
        )
        .unwrap();
        assert!(
            conn.execute(
                "INSERT INTO instruments (id, kind, created_at, updated_at) VALUES ('e', 'crypto', 1, 1)",
                [],
            )
            .is_err()
        );
    }

    #[test]
    fn migration_v13_builds_the_account_tree_and_remaps_the_types() {
        let pool = init_memory().unwrap();
        let conn = pool.get().unwrap();
        super::migrate(&conn).unwrap();

        for (id, name, type_, source) in [
            ("a1", "Eko by CA", "bank", Some("credit_agricole")),
            ("a2", "Livret A", "savings", Some("credit_agricole")),
            ("a3", "LDD Solidaire", "savings", Some("credit_agricole")),
            (
                "a4",
                "Eko by CA (external)",
                "other",
                Some("credit_agricole"),
            ),
            ("a5", "Broker cash", "investment", Some("firstrade")),
            ("a6", "Groceries", "bank", None),
        ] {
            conn.execute(
                "INSERT INTO accounts
                    (id, name, type, opening_balance, note, created_at, updated_at,
                     source, external_id)
                 VALUES (?1, ?2, ?3, 0.0, NULL, 1, 1, ?4, ?5)",
                params![id, name, type_, source, source.map(|s| format!("{s}-{id}"))],
            )
            .unwrap();
        }

        // Run v13 against the already-created schema.
        super::set_user_version(&conn, 12).unwrap();
        super::migrate(&conn).unwrap();

        // One root per source in use, named and typed after the institution.
        let mut stmt = conn
            .prepare("SELECT name, kind, source FROM account_roots ORDER BY source")
            .unwrap();
        let roots: Vec<(String, String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(roots.len(), 2, "one root per source in use: {roots:?}");
        assert_eq!(
            roots[0],
            (
                "Crédit Agricole".to_string(),
                "bank".to_string(),
                "credit_agricole".to_string()
            )
        );
        assert_eq!(
            roots[1],
            (
                "Firstrade".to_string(),
                "broker".to_string(),
                "firstrade".to_string()
            )
        );

        // Every account of a source is a leaf of that source's root, and a
        // hand-made account has no root until the user gives it one.
        let mut stmt = conn
            .prepare(
                "SELECT a.id, r.source FROM accounts a
                 LEFT JOIN account_roots r ON r.id = a.root_id
                 ORDER BY a.id",
            )
            .unwrap();
        let leaves: Vec<(String, Option<String>)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(
            leaves,
            vec![
                ("a1".to_string(), Some("credit_agricole".to_string())),
                ("a2".to_string(), Some("credit_agricole".to_string())),
                ("a3".to_string(), Some("credit_agricole".to_string())),
                ("a4".to_string(), Some("credit_agricole".to_string())),
                ("a5".to_string(), Some("firstrade".to_string())),
                ("a6".to_string(), None),
            ]
        );

        // The type says what the account holds: cash, savings or securities.
        let mut stmt = conn
            .prepare("SELECT id, type FROM accounts ORDER BY id")
            .unwrap();
        let types: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(
            types,
            vec![
                ("a1".to_string(), "cash".to_string()),
                ("a2".to_string(), "savings".to_string()),
                ("a3".to_string(), "savings".to_string()),
                ("a4".to_string(), "cash".to_string()),
                ("a5".to_string(), "cash".to_string()),
                ("a6".to_string(), "cash".to_string()),
            ]
        );

        // The phone reads `type`, so a remapped account has to look changed.
        let updated_at: i64 = conn
            .query_row("SELECT updated_at FROM accounts WHERE id='a1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(updated_at > 1, "the phone must learn the new type");
    }

    /// A pre-versioning database (`user_version` 0, older table set) is brought
    /// all the way forward.
    ///
    /// Replaying v1 is safe precisely because every statement in it is
    /// `IF NOT EXISTS`, and it is necessary: a database created before a table was
    /// added only gets that table by running v1.
    #[test]
    fn legacy_database_is_stamped_and_brought_forward() {
        let conn = legacy_db();
        // A v1-era database: the original DDL minus the tables added since, plus the
        // `meal_ingredients` table the foods layer superseded.
        conn.execute_batch(super::V1_SCHEMA).unwrap();
        conn.execute_batch(
            "DROP TABLE foods;
             DROP TABLE food_ingredients;
             DROP TABLE meal_foods;
             CREATE TABLE meal_ingredients (
                 meal_id TEXT NOT NULL,
                 ingredient_id TEXT NOT NULL,
                 amount REAL NOT NULL
             );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO urls (id, url, created_at) VALUES ('u1', 'https://example.com', 1000)",
            [],
        )
        .unwrap();
        assert_eq!(super::user_version(&conn).unwrap(), 0);

        super::migrate(&conn).unwrap();

        assert_eq!(super::user_version(&conn).unwrap(), super::LATEST_VERSION);
        let n: i64 = conn
            .query_row("SELECT count(*) FROM urls WHERE id='u1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "migration must not lose rows");
        // v1 has to actually run, otherwise tables added after this database was
        // created are never created at all.
        for table in ["foods", "food_ingredients", "meal_foods"] {
            assert!(
                super::table_exists(&conn, table).unwrap(),
                "v1 did not create {table}"
            );
        }
        assert!(!super::table_exists(&conn, "meal_ingredients").unwrap());
    }

    /// `CREATE TABLE IF NOT EXISTS` cannot widen a table that already exists, so
    /// v2 repairs a `receipts` table from before those columns shipped.
    #[test]
    fn receipt_columns_added_to_pre_existing_table() {
        let conn = legacy_db();
        conn.execute_batch(super::V1_SCHEMA).unwrap();
        conn.execute_batch(
            "DROP TABLE receipts;
             CREATE TABLE receipts (
                 id TEXT PRIMARY KEY,
                 local_path TEXT NOT NULL,
                 remote_path TEXT,
                 upload_status INTEGER NOT NULL DEFAULT 0,
                 parsed INTEGER NOT NULL DEFAULT 0,
                 parsed_json TEXT,
                 transaction_id TEXT,
                 created_at INTEGER NOT NULL,
                 updated_at INTEGER NOT NULL DEFAULT 0,
                 deleted_at INTEGER
             );",
        )
        .unwrap();
        assert!(!super::column_exists(&conn, "receipts", "parse_error").unwrap());

        super::migrate(&conn).unwrap();

        for (name, _) in super::RECEIPT_COLUMNS {
            assert!(
                super::column_exists(&conn, "receipts", name).unwrap(),
                "missing column {name}"
            );
        }
        // The new columns are usable.
        conn.execute(
            "INSERT INTO receipts (id, local_path, created_at, parse_error, archived_path, archived_at)
             VALUES ('r1', '/tmp/x.jpg', 1000, 'boom', 'receipts_archive/r1', 2000)",
            [],
        )
        .unwrap();
        let (err, arch): (Option<String>, Option<String>) = conn
            .query_row(
                "SELECT parse_error, archived_path FROM receipts WHERE id = 'r1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(err.as_deref(), Some("boom"));
        assert_eq!(arch.as_deref(), Some("receipts_archive/r1"));
    }

    /// The v3 step removes the superseded table.
    #[test]
    fn orphan_meal_ingredients_table_dropped() {
        let conn = legacy_db();
        conn.execute_batch(super::V1_SCHEMA).unwrap();
        conn.execute_batch(
            "CREATE TABLE meal_ingredients (
                 meal_id TEXT NOT NULL,
                 ingredient_id TEXT NOT NULL,
                 amount REAL NOT NULL
             );",
        )
        .unwrap();
        assert!(super::table_exists(&conn, "meal_ingredients").unwrap());

        super::migrate(&conn).unwrap();

        assert!(!super::table_exists(&conn, "meal_ingredients").unwrap());
        assert!(super::table_exists(&conn, "foods").unwrap());
        assert!(super::table_exists(&conn, "food_ingredients").unwrap());
    }

    /// A database newer than the binary is a Nix rollback. Serving it would fail
    /// later, at query time, with confusing "no such column" errors.
    #[test]
    fn database_newer_than_binary_is_refused() {
        let pool = init_memory().unwrap();
        let conn = pool.get().unwrap();
        super::migrate(&conn).unwrap();
        super::set_user_version(&conn, super::LATEST_VERSION + 5).unwrap();

        let err = super::migrate(&conn).unwrap_err().to_string();
        assert!(err.contains("newer"), "unhelpful error: {err}");
        assert!(
            err.contains("rollback"),
            "should name the rollback case: {err}"
        );
    }

    /// A snapshot is a faithful copy of the database at the moment it is taken.
    ///
    /// Rows are committed and the version stamped back one step so the
    /// migration has real work to do, and the earlier snapshots are cleared so
    /// this is a genuine first capture rather than the reuse path. Stamped to
    /// `LATEST_VERSION - 1` rather than 0: replaying every step from scratch
    /// takes more snapshots than `SNAPSHOT_KEEP` retains once the schema has
    /// more than 10 versions, which would prune the very snapshot (`v0`) this
    /// test used to check for.
    #[test]
    fn snapshot_captures_committed_rows() {
        let dir = temp_dir("snapshot");
        let conn = Connection::open(dir.join("maia.db")).unwrap();
        super::migrate(&conn).unwrap();
        for (id, path, at) in [("r1", "/tmp/x.jpg", 1000i64), ("r2", "/tmp/y.jpg", 2000)] {
            conn.execute(
                "INSERT INTO receipts (id, local_path, created_at) VALUES (?1, ?2, ?3)",
                params![id, path, at],
            )
            .unwrap();
        }
        fs::remove_dir_all(dir.join("snapshots")).unwrap();
        let from_version = super::LATEST_VERSION - 1;
        super::set_user_version(&conn, from_version).unwrap();

        super::migrate(&conn).unwrap();

        let taken = dir
            .join("snapshots")
            .join(format!("maia.v{from_version}.db"));
        assert!(taken.exists(), "expected {} to exist", taken.display());
        let snap = Connection::open(&taken).unwrap();
        let n: i64 = snap
            .query_row("SELECT count(*) FROM receipts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2, "snapshot must capture rows committed before it");
        assert_eq!(super::user_version(&conn).unwrap(), super::LATEST_VERSION);
    }

    /// Each version change leaves a snapshot named for the version it came
    /// from. Checks the most recent couple of versions rather than `v0`/`v1`:
    /// a from-scratch migration takes one snapshot per step, and once the
    /// schema has more versions than `SNAPSHOT_KEEP` retains, the oldest ones
    /// (low version numbers) are the first to be pruned — the most recent
    /// ones are what's guaranteed to survive regardless of how long the
    /// migration history gets.
    #[test]
    fn snapshot_named_for_the_version_it_precedes() {
        let dir = temp_dir("snapshot-names");
        let conn = Connection::open(dir.join("maia.db")).unwrap();
        super::migrate(&conn).unwrap();
        let snapshots = dir.join("snapshots");
        for v in [super::LATEST_VERSION - 1, super::LATEST_VERSION - 2] {
            let expected = format!("maia.v{v}.db");
            let path = snapshots.join(&expected);
            assert!(path.exists(), "expected {}", path.display());
            assert!(
                super::is_readable_database(&path),
                "{} is not a database",
                expected
            );
        }
    }

    /// A second migration over the same version must not fail on the snapshot it
    /// already took. This is what two processes racing produced: each deleted the
    /// target and the loser hit "output file already exists".
    #[test]
    fn existing_snapshot_is_reused_not_deleted() {
        let dir = temp_dir("snapshot-reuse");
        let db_path = dir.join("maia.db");
        let conn = Connection::open(&db_path).unwrap();
        super::migrate(&conn).unwrap();
        conn.execute(
            "INSERT INTO receipts (id, local_path, created_at) VALUES ('r1', '/tmp/x.jpg', 1000)",
            [],
        )
        .unwrap();
        let from = latest_below();
        super::set_user_version(&conn, from).unwrap();

        super::migrate(&conn).unwrap();

        let taken = dir.join("snapshots").join(format!("maia.v{from}.db"));
        let first = fs::read(&taken).unwrap();
        let modified_at = fs::metadata(&taken).unwrap().modified().unwrap();

        // Run the same migration again against a stale version stamp. Used to fail
        // with SQLITE_ERROR "output file already exists".
        super::set_user_version(&conn, from).unwrap();
        super::migrate(&conn).expect("re-migrating must not fail");

        assert_eq!(
            fs::read(&taken).unwrap(),
            first,
            "the captured snapshot must be left alone"
        );
        assert_eq!(
            fs::metadata(&taken).unwrap().modified().unwrap(),
            modified_at,
            "the snapshot file must not be rewritten"
        );
        assert_eq!(super::user_version(&conn).unwrap(), super::LATEST_VERSION);
    }

    /// An interrupted `VACUUM INTO` leaves a file that is not a database. It must
    /// be replaced, not trusted, or the rollback target cannot be restored.
    #[test]
    fn unreadable_snapshot_is_replaced() {
        let dir = temp_dir("snapshot-corrupt");
        let db_path = dir.join("maia.db");
        let conn = Connection::open(&db_path).unwrap();
        super::migrate(&conn).unwrap();
        conn.execute(
            "INSERT INTO receipts (id, local_path, created_at) VALUES ('r1', '/tmp/x.jpg', 1000)",
            [],
        )
        .unwrap();
        let from = latest_below();
        super::set_user_version(&conn, from).unwrap();

        let snapshots = dir.join("snapshots");
        fs::create_dir_all(&snapshots).unwrap();
        let taken = snapshots.join(format!("maia.v{from}.db"));
        // Not a database: garbage rather than a truncated SQLite header.
        fs::write(&taken, b"SQLite format 3 truncated mid-write").unwrap();
        assert!(!super::is_readable_database(&taken));

        super::migrate(&conn).unwrap();

        assert!(
            super::is_readable_database(&taken),
            "corrupt snapshot must be replaced"
        );
        let snap = Connection::open(&taken).unwrap();
        let n: i64 = snap
            .query_row("SELECT count(*) FROM receipts WHERE id='r1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(n, 1, "the replacement must hold the pre-migration row");
    }

    /// A zero-length file opens fine but is not a database, so it must not pass
    /// the readability check either.
    #[test]
    fn empty_file_is_not_a_usable_snapshot() {
        let dir = temp_dir("snapshot-empty");
        let path = dir.join("maia.v0.db");
        fs::write(&path, b"").unwrap();
        assert!(!super::is_readable_database(&path));
    }

    /// Several runners migrating one database at once must all succeed.
    ///
    /// This is the service and the desktop app starting together: both migrate,
    /// and `VACUUM INTO` sits outside the transaction that serialises migration
    /// steps. Used to fail with "output file already exists" and take down the
    /// service's startup. The barrier makes them collide on purpose rather than
    /// hoping the timing lines up.
    #[test]
    fn concurrent_runners_do_not_collide_on_a_snapshot() {
        use std::sync::Barrier;

        let dir = temp_dir("snapshot-concurrent");
        let db_path = dir.join("maia.db");
        let conn = Connection::open(&db_path).unwrap();
        super::migrate(&conn).unwrap();
        // Leave one version pending and its snapshot absent, so every runner
        // tries to take the same one.
        let from = latest_below();
        super::set_user_version(&conn, from).unwrap();
        fs::remove_file(dir.join("snapshots").join(format!("maia.v{from}.db"))).unwrap();

        const RUNNERS: usize = 6;
        let barrier = Arc::new(Barrier::new(RUNNERS));
        let handles: Vec<_> = (0..RUNNERS)
            .map(|_| {
                let path = db_path.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    let conn = Connection::open(&path).unwrap();
                    conn.execute_batch("PRAGMA busy_timeout = 10000;").unwrap();
                    barrier.wait();
                    super::migrate(&conn)
                })
            })
            .collect();

        for handle in handles {
            handle
                .join()
                .expect("runner thread panicked")
                .unwrap_or_else(|e| panic!("a concurrent runner failed: {e:#}"));
        }

        let taken = dir.join("snapshots").join(format!("maia.v{from}.db"));
        assert!(
            super::is_readable_database(&taken),
            "no usable snapshot was installed"
        );
        assert_eq!(super::user_version(&conn).unwrap(), super::LATEST_VERSION);
    }

    /// The pool must hand out more than one connection at a time.
    ///
    /// The point of the pool is that a slow read no longer holds every other
    /// request behind it. Holding two connections simultaneously is only
    /// possible if they really are distinct, so this fails if someone reverts
    /// to a single connection behind a mutex.
    #[test]
    fn pool_hands_out_independent_connections() {
        let dir = temp_dir("pool");
        let pool = init_db(&dir.join("maia.db")).unwrap();

        let first = pool.get().unwrap();
        let second = pool.get().unwrap();

        // Both are live at once, so the first has not been blocked or recycled.
        first.execute_batch("SELECT 1;").unwrap();
        second.execute_batch("SELECT 1;").unwrap();

        // And a write through one is visible through the other, proving they
        // address the same file rather than separate databases.
        first
            .execute(
                "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('s1','S1',1,1)",
                [],
            )
            .unwrap();
        let found: i64 = second
            .query_row("SELECT count(*) FROM stores WHERE id = 's1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(found, 1, "pooled connections must share one database file");
    }

    /// The pragmas must reach *every* connection the pool opens, not just the
    /// one that ran the migration at startup.
    #[test]
    fn every_pooled_connection_is_configured() {
        let dir = temp_dir("pool-config");
        let pool = init_db(&dir.join("maia.db")).unwrap();
        // Ask for more connections than the migration used, so any connection
        // opened afterwards is checked too.
        let conns: Vec<_> = (0..3).map(|_| pool.get().unwrap()).collect();
        for (i, conn) in conns.iter().enumerate() {
            let busy: i64 = conn
                .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
                .unwrap();
            let journal: String = conn
                .query_row("PRAGMA journal_mode", [], |r| r.get(0))
                .unwrap();
            let fk: i64 = conn
                .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
                .unwrap();
            assert_eq!(busy, 10_000, "connection {i} is missing busy_timeout");
            assert_eq!(
                journal.to_lowercase(),
                "wal",
                "connection {i} is not in WAL mode"
            );
            assert_eq!(fk, 1, "connection {i} is not enforcing foreign keys");
        }
    }

    /// Two writers racing for the same database both land.
    ///
    /// The channels make the collision certain rather than hoping two threads
    /// overlap: the holder reports that it has the write lock before the waiter
    /// is started, and only commits once the waiter has had time to try.
    ///
    /// This uses the same DEFERRED transaction the push handlers use, so it
    /// checks the pattern the code actually runs. It guards against the pool
    /// handing out connections that cannot see each other's committed work.
    #[test]
    fn concurrent_writers_both_land() {
        use std::sync::mpsc::channel;
        use std::time::Duration;

        let dir = temp_dir("pool-write");
        let db_path = dir.join("maia.db");
        let pool = init_db(&db_path).unwrap();

        let (held_tx, held_rx) = channel::<()>();
        let (release_tx, release_rx) = channel::<()>();

        let holder_db = db_path.clone();
        let holder = std::thread::spawn(move || {
            let conn = r2d2::Pool::builder()
                .max_size(1)
                .build(SqliteConnectionManager::file(holder_db))
                .unwrap()
                .get()
                .unwrap();
            let tx = conn.unchecked_transaction().unwrap();
            tx.execute(
                "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('held','Held',1,1)",
                [],
            )
            .unwrap();
            // Announce the lock is taken, then hold it until told to let go.
            held_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            tx.commit().unwrap();
        });

        // Only proceed once the write lock is genuinely held.
        held_rx.recv().unwrap();

        let waiter_db = db_path.clone();
        let waiter = std::thread::spawn(move || {
            let conn = r2d2::Pool::builder()
                .max_size(1)
                .build(SqliteConnectionManager::file(waiter_db))
                .unwrap()
                .get()
                .unwrap();
            let tx = conn.unchecked_transaction().unwrap();
            tx.execute(
                "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('waited','Waited',1,1)",
                [],
            )?;
            tx.commit()
        });

        // Give the waiter time to attempt -- and therefore block on -- the lock.
        std::thread::sleep(Duration::from_millis(300));
        release_tx.send(()).unwrap();

        holder.join().expect("holder thread panicked");
        waiter
            .join()
            .expect("waiter thread panicked")
            .expect("waiter write should succeed once the holder commits");

        let conn = pool.get().unwrap();
        let count: i64 = conn
            .query_row(
                "SELECT count(*) FROM stores WHERE id IN ('held','waited')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 2, "both writes should have landed");
    }

    /// Rotation prunes the oldest snapshots once the retention count is exceeded.
    #[test]
    fn snapshot_rotation_keeps_the_newest() {
        let dir = temp_dir("rotate");
        for v in 1..=(super::SNAPSHOT_KEEP as i64 + 3) {
            fs::write(dir.join(format!("maia.v{v}.db")), b"x").unwrap();
        }
        fs::write(dir.join("unrelated.txt"), b"x").unwrap();

        super::rotate_snapshots(&dir, super::SNAPSHOT_KEEP).unwrap();

        let kept: Vec<i64> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| {
                let n = e.unwrap().file_name().into_string().ok()?;
                n.strip_prefix("maia.v")?.strip_suffix(".db")?.parse().ok()
            })
            .collect();
        assert_eq!(kept.len(), super::SNAPSHOT_KEEP);
        assert!(!dir.join("maia.v1.db").exists(), "oldest should be pruned");
        assert!(
            dir.join("unrelated.txt").exists(),
            "unrelated files untouched"
        );
    }
    #[test]
    fn unique_constraints_hold() {
        let pool = init_memory().unwrap();
        let conn = pool.get().unwrap();
        conn.execute(
            "INSERT INTO stores (id, name, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
            params!["s1", "Carrefour", 1000, 1000],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at) VALUES (?1, ?2, 100, 10, 20, 5, ?3, ?4)",
            params!["i1", "Oats", 1000, 1000],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO ingredient_prices (id, ingredient_id, store_id, price, currency_code, recorded_at, created_at, updated_at) VALUES (?1, ?2, ?3, 2.4, 'EUR', 1000, 1000, 1000)",
            params!["p1", "i1", "s1"],
        )
        .unwrap();
        let err = conn
            .execute(
                "INSERT INTO ingredient_prices (id, ingredient_id, store_id, price, currency_code, recorded_at, created_at, updated_at) VALUES (?1, ?2, ?3, 3.0, 'EUR', 1000, 1000, 1000)",
                params!["p2", "i1", "s1"],
            )
            .unwrap_err();
        assert!(err.to_string().contains("UNIQUE"));

        conn.execute(
            "INSERT INTO fx_rates (code, base_code, rate_date, rate_to_base, updated_at) VALUES ('EUR', 'USD', '2026-09-08', 0.92, 1000)",
            params![],
        )
        .unwrap();
        let err2 = conn
            .execute(
                "INSERT INTO fx_rates (code, base_code, rate_date, rate_to_base, updated_at) VALUES ('EUR', 'USD', '2026-09-08', 0.93, 1001)",
                params![],
            )
            .unwrap_err();
        assert!(err2.to_string().contains("UNIQUE") || err2.to_string().contains("PRIMARY"));
    }

    #[test]
    fn can_insert_aggregates() {
        let pool = init_memory().unwrap();
        let conn = pool.get().unwrap();
        conn.execute(
            "INSERT INTO workouts (id, name, date, created_at, updated_at) VALUES ('w1', 'Push', 1000, 1000, 1000)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO exercises (id, name, exercise_type, created_at, updated_at) VALUES ('e1', 'Bench', 'weightlifting', 1000, 1000)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO workout_exercises (id, workout_id, exercise_id, sort_order, updated_at) VALUES ('we1', 'w1', 'e1', 0, 1000)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO exercise_sets (id, workout_exercise_id, set_number, updated_at) VALUES ('s1', 'we1', 1, 1000)",
            [],
        )
        .unwrap();
        let c: i64 = conn
            .query_row("SELECT count(*) FROM workout_exercises", [], |r| r.get(0))
            .unwrap();
        assert_eq!(c, 1);
    }

    #[test]
    fn since_filtering() {
        let pool = init_memory().unwrap();
        let conn = pool.get().unwrap();
        conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at) VALUES ('e1','A','weightlifting',1000,1000)", []).unwrap();
        conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at) VALUES ('e2','B','weightlifting',2000,2000)", []).unwrap();
        let mut stmt = conn
            .prepare("SELECT id FROM exercises WHERE updated_at > ?1 ORDER BY updated_at")
            .unwrap();
        let ids: Vec<String> = stmt
            .query_map(params![1500], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(ids, vec!["e2"]);
    }
}
