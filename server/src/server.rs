use std::{net::SocketAddr, sync::Arc};

use axum::extract::DefaultBodyLimit;
use axum::http::Method;
use axum::routing::post;
use axum::{
    Router, extract::ConnectInfo, http::HeaderName, middleware, response::IntoResponse,
    routing::get,
};
use tokio::{net::TcpListener, task::JoinHandle};
use tower_http::cors::{Any, CorsLayer};

use crate::{auth, config::Config, db, handlers::health, logs, openapi::ApiDoc};
use utoipa::OpenApi as _;

/// Ceiling for a single receipt upload. Comfortably above a modern phone photo
/// while still bounded, so a bad actor cannot stream indefinitely.
const MAX_UPLOAD_BYTES: usize = 20 * 1024 * 1024;

/// Ceiling for an uploaded database backup. The phone's database grows with its
/// sync state, so this is generous; it exists to bound memory, not to fit the
/// current file exactly.
const MAX_BACKUP_BYTES: usize = 256 * 1024 * 1024;

/// Ceiling for a statement upload. A PDF export with a year of history is a few
/// hundred kilobytes; this is generous while still bounded.
const MAX_STATEMENT_BYTES: usize = 32 * 1024 * 1024;

/// Ceiling for a `/urls` push carrying captured page HTML. A `document
/// .documentElement.outerHTML` snapshot is usually well under a megabyte, but
/// a heavy single-page app can run past axum's 2 MB default.
const MAX_URL_CONTENT_BYTES: usize = 16 * 1024 * 1024;

/// See [`AppState::ocr_slots`].
const OCR_AT_ONCE: usize = 16;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: db::DbPool,
    pub logs: logs::LogBuffer,
    /// The models and each task's chain, as the database holds them; replaced
    /// whole by [`AppState::reload_ai`] when Settings changes them.
    ai: Arc<std::sync::RwLock<Arc<crate::ai_setup::Ai>>>,
    /// Receipt jobs at once. Only bounds the pictures held in memory: how many
    /// calls each model takes is its own limit (`ai::ModelSet`).
    pub ocr_slots: Arc<tokio::sync::Semaphore>,
    /// Who holds those slots and who waits for one, for the desktop to show.
    pub ocr_queue: crate::reading_queue::ReadingQueue,
    /// Shared client for statement feeds. One pool of connections across syncs
    /// rather than a new client per request.
    pub http: reqwest::Client,
    /// What the notes markdown mirror last wrote per note id, shared between
    /// the startup reconcile scan and the live watcher so neither mistakes
    /// the other's write for an external edit.
    pub notes_signatures: crate::notes_mirror::SignatureMap,
    /// Signing in to mail accounts, and their tokens.
    pub accounts: Arc<crate::mail_accounts::Accounts>,
    /// The workflow engine: its steps and the runs going now.
    pub workflows: crate::workflows::Engine,
}

impl AppState {
    pub fn new(config: Config, db: db::DbPool) -> Self {
        let ai = Self::seeded_ai(&config, &db);
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .user_agent("maia")
            .build()
            .unwrap_or_default();
        let accounts = Arc::new(crate::mail_accounts::Accounts::new(
            config.mail.clone(),
            config.mail_tokens_file.clone(),
        ));
        Self {
            config: Arc::new(config),
            db,
            logs: logs::new_buffer(200),
            ai: Arc::new(std::sync::RwLock::new(Arc::new(ai))),
            ocr_slots: Arc::new(tokio::sync::Semaphore::new(OCR_AT_ONCE)),
            ocr_queue: Default::default(),
            http,
            notes_signatures: crate::notes_mirror::new_signature_map(),
            accounts,
            workflows: Default::default(),
        }
    }

    /// Seeds the models (and, the first time, the pipelines) from the config,
    /// then builds what the database holds. A failure leaves no model: the
    /// server still runs, and reading answers `503`.
    fn seeded_ai(config: &Config, db: &db::DbPool) -> crate::ai_setup::Ai {
        let seeded = db
            .get()
            .map_err(anyhow::Error::from)
            .and_then(|conn| crate::ai_setup::seed(&conn, config, db::server_time_ms()));
        if let Err(e) = seeded {
            tracing::warn!(error = %e, "could not seed the models from the config");
        }
        crate::ai_setup::Ai::load(db, &crate::ai_setup::keys(config), None).unwrap_or_else(|e| {
            tracing::error!(error = %e, "could not read the models; none will run");
            crate::ai_setup::Ai::build(Default::default(), &Default::default(), db, None)
        })
    }

    /// The models and chains as they are now. Hold it for one piece of work:
    /// a change in Settings does not reach work already under way.
    pub fn ai(&self) -> Arc<crate::ai_setup::Ai> {
        self.ai.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// [task]'s chain now; `None` when its pipeline has no usable model.
    pub fn chain(&self, task: maia_read::config::Task) -> Option<Arc<ai::ModelChain>> {
        self.ai().chain(task)
    }

    /// Builds the models and chains again from the database, after Settings
    /// changed them. Models whose specs did not change keep their health and
    /// call slots.
    pub fn reload_ai(&self) -> anyhow::Result<()> {
        let previous = self.ai();
        let next = crate::ai_setup::Ai::load(
            &self.db,
            &crate::ai_setup::keys(&self.config),
            Some(&previous),
        )?;
        *self.ai.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(next);
        Ok(())
    }
}

pub fn create_router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_headers([
            axum::http::header::AUTHORIZATION,
            axum::http::header::CONTENT_TYPE,
        ])
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .expose_headers([HeaderName::from_static("content-type")]);
    let openapi = ApiDoc::openapi();

    Router::new()
        .route("/health", get(health::health))
        .merge(utoipa_swagger_ui::SwaggerUi::new("/docs").url("/api-docs/openapi.json", openapi))
        .route("/protected", get(|| async { "protected ok" }))
        .route(
            "/exercises",
            get(crate::handlers::pull::pull_exercises).post(crate::handlers::push::push_exercises),
        )
        .route(
            "/exercises/catalog",
            get(crate::handlers::pull::pull_exercise_catalog),
        )
        .route(
            "/exercises/item/:id",
            get(crate::handlers::pull::get_exercise_item),
        )
        .route(
            "/ingredients",
            get(crate::handlers::pull::pull_ingredients)
                .post(crate::handlers::push::push_ingredient),
        )
        .route(
            "/urls",
            get(crate::handlers::pull::pull_urls)
                .post(crate::handlers::push::push_urls)
                .layer(DefaultBodyLimit::max(MAX_URL_CONTENT_BYTES)),
        )
        .route(
            "/urls/:id/content",
            get(crate::handlers::pull::get_url_content),
        )
        .route(
            "/stores",
            get(crate::handlers::pull::pull_stores).post(crate::handlers::push::push_stores),
        )
        .route(
            "/ingredient-prices/match",
            post(crate::handlers::push::match_receipt_item),
        )
        .route(
            "/ingredients/catalog",
            get(crate::handlers::pull::pull_ingredient_catalog),
        )
        .route(
            "/ingredients/lookup",
            get(crate::handlers::lookup::lookup_ingredient),
        )
        .route(
            "/ingredients/import-from-barcode",
            axum::routing::post(crate::handlers::lookup::import_from_barcode),
        )
        .route(
            "/ingredients/item/:id",
            get(crate::handlers::pull::get_ingredient_item),
        )
        .route(
            "/foods",
            get(crate::handlers::pull::pull_foods).post(crate::handlers::push::push_foods),
        )
        .route("/fx-rates", get(crate::handlers::pull::pull_fx_rates))
        // The server is the only writer of rates (see `crate::fx`); the phone
        // only pulls them. Refresh runs one pull now instead of waiting a tick.
        .route("/fx-rates/refresh", post(crate::fx::refresh))
        .route("/models/health", get(crate::model_health::list))
        .route("/models/:id/health/reset", post(crate::model_health::reset))
        .route(
            "/workouts",
            get(crate::handlers::read::pull_workouts).post(crate::handlers::push::push_workouts),
        )
        .route(
            "/templates",
            get(crate::handlers::pull::pull_templates).post(crate::handlers::push::push_templates),
        )
        .route(
            "/notes",
            get(crate::handlers::pull::pull_notes).post(crate::handlers::push::push_notes),
        )
        .route(
            "/notes/audio/:id",
            get(crate::handlers::pull::get_note_audio),
        )
        .route(
            "/tasks",
            get(crate::handlers::pull::pull_tasks).post(crate::handlers::push::push_tasks),
        )
        // Desktop-only: the phone pushes its whole list to /tasks instead.
        .route(
            "/tasks/:id",
            axum::routing::put(crate::handlers::tasks::put_task)
                .delete(crate::handlers::tasks::delete_task),
        )
        .route("/agenda", get(crate::handlers::agenda::get_agenda))
        .route(
            "/goals",
            get(crate::handlers::pull::pull_goals).post(crate::handlers::push::push_goals),
        )
        .route(
            "/meals",
            get(crate::handlers::read::pull_meals).post(crate::handlers::push::push_meals),
        )
        .route(
            "/body-metrics",
            get(crate::handlers::read::pull_body_metrics)
                .post(crate::handlers::push::push_body_metrics),
        )
        .route(
            "/profile",
            get(crate::handlers::read::pull_profile).post(crate::handlers::push::push_profile),
        )
        .route(
            "/transactions",
            get(crate::handlers::pull::pull_transactions)
                .post(crate::handlers::push::push_transactions),
        )
        .route(
            "/budget-accounts",
            get(crate::handlers::pull::pull_accounts)
                .post(crate::handlers::push::push_budget_accounts),
        )
        // Desktop-only, and deliberately not part of /budget-accounts: the
        // provider identity must stay off the phone sync surface.
        .route(
            "/accounts/:id/identity",
            axum::routing::put(crate::handlers::accounts::put_account_identity),
        )
        // Desktop-only too: the roots are server-only state, and the phone
        // neither sees them nor moves leaves between them.
        .route(
            "/accounts/:id/root",
            axum::routing::put(crate::handlers::accounts::move_account_to_root),
        )
        .route(
            "/account-roots",
            axum::routing::post(crate::handlers::accounts::create_account_root),
        )
        .route(
            "/account-roots/:id",
            axum::routing::put(crate::handlers::accounts::rename_account_root),
        )
        // Desktop-only, like the roots: what a securities account held before
        // its trades is server-only state.
        .route(
            "/accounts/:id/opening-positions/:symbol",
            axum::routing::put(crate::handlers::positions::put_opening_position)
                .delete(crate::handlers::positions::delete_opening_position),
        )
        // Desktop-only: the securities held. context/statements/trades.md.
        .route("/instruments", get(crate::handlers::instruments::list))
        .route(
            "/instruments/:id",
            get(crate::handlers::instruments::get).put(crate::handlers::instruments::update),
        )
        .route(
            "/instruments/:id/merge",
            post(crate::handlers::instruments::merge),
        )
        .route(
            "/statements",
            get(crate::handlers::statements::list_statements),
        )
        .route(
            "/statements/scan",
            post(crate::handlers::statements::scan_statements),
        )
        .route(
            "/statements/retry",
            post(crate::handlers::statements::retry_statement),
        )
        .route(
            "/statements/upload",
            post(crate::handlers::statements::upload_statement)
                .layer(DefaultBodyLimit::max(MAX_STATEMENT_BYTES)),
        )
        .route(
            "/statements/import",
            post(crate::handlers::statements::import_statements),
        )
        // The same body as /statements/import, run and rolled back.
        .route(
            "/statements/preview",
            post(crate::handlers::statements::preview_statements),
        )
        .route(
            "/statements/delete",
            post(crate::handlers::statements::delete_statements),
        )
        .route(
            "/statements/file",
            get(crate::handlers::statements::get_statement_file),
        )
        .route(
            "/statements/:id",
            get(crate::handlers::statements::get_statement)
                .delete(crate::handlers::statements::delete_statement),
        )
        .route(
            "/statements/:id/readings",
            get(crate::handlers::statement_readings::list),
        )
        .route(
            "/statements/:id/read",
            post(crate::handlers::statement_readings::read_again),
        )
        .route(
            "/statements/:id/reading",
            axum::routing::put(crate::handlers::statement_readings::choose),
        )
        .route(
            "/statements/:id/import",
            post(crate::handlers::statements::import_statement),
        )
        .route(
            "/statements/:id/ignore",
            post(crate::handlers::statements::ignore_statement),
        )
        .route(
            "/finance-scenarios",
            get(crate::handlers::finance_scenarios::list_scenarios)
                .post(crate::handlers::finance_scenarios::create_scenario),
        )
        .route(
            "/finance-scenarios/:id",
            axum::routing::put(crate::handlers::finance_scenarios::update_scenario)
                .delete(crate::handlers::finance_scenarios::delete_scenario),
        )
        .route(
            "/finance-scenarios/baseline",
            get(crate::handlers::finance_scenarios::get_baseline),
        )
        .route(
            "/finance-scenarios/project",
            post(crate::handlers::finance_scenarios::project_scenario),
        )
        .route(
            "/statement-feeds",
            get(crate::handlers::statements::list_feeds),
        )
        .route(
            "/statement-feeds/settings",
            // Read-only: feed behaviour comes from the Nix settings and the
            // credentials are in the secrets file.
            get(crate::handlers::statements::get_feed_settings),
        )
        .route(
            "/statement-feeds/:provider/sync",
            post(crate::handlers::statements::sync_feed),
        )
        .route(
            "/receipt-pictures",
            get(crate::handlers::pull::pull_receipts)
                .post(crate::handlers::receipts::push_receipt_pictures),
        )
        .route(
            "/receipt-pictures/upload",
            post(crate::handlers::receipt_ocr::upload_receipt_picture)
                // axum defaults to a 2 MB body cap, which is below what a phone
                // camera produces. Raise it for the upload route only.
                .layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
        .route(
            "/receipt-pictures/:id/parse",
            get(crate::handlers::receipt_ocr::get_receipt_parse)
                .post(crate::handlers::receipt_ocr::reparse_receipt_picture),
        )
        .route(
            "/receipt-pictures/:id/picture",
            get(crate::handlers::receipt_ocr::get_receipt_picture),
        )
        .route(
            "/receipt-pictures/:id/readings",
            get(crate::handlers::receipt_ocr::get_receipt_readings),
        )
        .route(
            "/receipt-pictures/read",
            post(crate::handlers::receipt_ocr::read_receipts),
        )
        .route(
            "/receipt-pictures/:id/reading",
            axum::routing::put(crate::handlers::matching::put_reading),
        )
        .route(
            "/receipt-pictures/:id/confirm",
            post(crate::handlers::receipt_confirm::confirm_receipt),
        )
        .route(
            "/receipt-pictures/:id/delete",
            post(crate::handlers::receipt_delete::delete_receipt),
        )
        .route(
            "/receipt-pictures/:id/reopen",
            post(crate::handlers::receipt_confirm::reopen_receipt),
        )
        .route(
            "/receipt-pictures/progress",
            get(crate::handlers::matching::get_progress),
        )
        .route(
            "/receipt-pictures/match",
            post(crate::handlers::matching::match_all),
        )
        .route(
            "/receipt-pictures/:id/match",
            post(crate::handlers::matching::match_one),
        )
        .route(
            "/receipt-pictures/:id/matching",
            get(crate::handlers::matching::get_matching),
        )
        .route(
            "/receipt-pictures/:id/store",
            axum::routing::put(crate::handlers::matching::put_store)
                .post(crate::handlers::matching::post_store),
        )
        .route(
            "/receipt-pictures/:id/lines/:line",
            axum::routing::put(crate::handlers::matching::put_line)
                .delete(crate::handlers::matching::delete_line),
        )
        .route(
            "/receipt-pictures/:id/lines/:line/product",
            axum::routing::put(crate::handlers::matching::put_line_product)
                .post(crate::handlers::matching::post_line_product)
                .delete(crate::handlers::matching::delete_line_product),
        )
        .route(
            "/receipt-pictures/:id/effects/:effect/undo",
            post(crate::handlers::matching::undo_effect),
        )
        .route(
            "/receipt-pictures/:id/assist",
            post(crate::handlers::matching::assist),
        )
        .route(
            "/receipt-effects",
            get(crate::handlers::matching::get_target_effects),
        )
        .route(
            "/stores/:id/name",
            axum::routing::put(crate::handlers::matching::put_store_name),
        )
        .route(
            "/stores/:id/details",
            axum::routing::put(crate::handlers::matching::put_store_details),
        )
        .route("/history", get(crate::handlers::history::list))
        .route(
            "/history/:table/:id",
            get(crate::handlers::history::of_item),
        )
        .route(
            "/workflows",
            get(crate::handlers::workflows::list).post(crate::handlers::workflows::create),
        )
        .route(
            "/workflows/:id",
            get(crate::handlers::workflows::get)
                .put(crate::handlers::workflows::update)
                .delete(crate::handlers::workflows::delete),
        )
        .route(
            "/workflows/:id/run",
            post(crate::handlers::workflows::run_now),
        )
        .route("/workflows/:id/runs", get(crate::handlers::workflows::runs))
        .route("/workflow-steps", get(crate::handlers::workflows::steps))
        .route("/suggestions", get(crate::handlers::suggestions::list))
        .route(
            "/suggestions/settings",
            get(crate::handlers::suggestions::settings)
                .put(crate::handlers::suggestions::set_settings),
        )
        .route(
            "/suggestions/decide",
            post(crate::handlers::suggestions::decide_many),
        )
        .route(
            "/suggestions/:id/accept",
            post(crate::handlers::suggestions::accept),
        )
        .route(
            "/suggestions/:id/reject",
            post(crate::handlers::suggestions::reject),
        )
        .route("/products", get(crate::handlers::products::list_products))
        .route(
            "/products/:id",
            get(crate::handlers::products::get_product).put(crate::handlers::products::put_product),
        )
        .route(
            "/products/:id/lookup",
            post(crate::handlers::products::lookup_product),
        )
        .route(
            "/products/:id/ingredient",
            axum::routing::put(crate::handlers::products::put_product_ingredient)
                .delete(crate::handlers::products::delete_product_ingredient),
        )
        .route(
            "/products/:id/ignore",
            post(crate::handlers::products::ignore_product),
        )
        .route(
            "/products/:id/unignore",
            post(crate::handlers::products::unignore_product),
        )
        .route(
            "/products/:id/merge",
            post(crate::handlers::products::merge_product),
        )
        .route(
            "/receipt-pictures/:id/transaction",
            axum::routing::put(crate::handlers::receipts::put_receipt_transaction)
                .delete(crate::handlers::receipts::delete_receipt_transaction),
        )
        .route(
            "/tags",
            get(crate::handlers::pull::pull_tags).post(crate::handlers::push::push_tags),
        )
        .route("/phone-logs", post(phone_logs))
        .route(
            "/backup",
            post(crate::handlers::backup::post_backup)
                // A compressed JSON backup of the whole dataset can exceed axum's
                // 2 MB default. This is the upload ceiling rather than an exact
                // fit: rejecting a large but legitimate backup is worse than
                // accepting a slightly larger one, and the request is bounded by
                // the auth token in front of it.
                .layer(DefaultBodyLimit::max(MAX_BACKUP_BYTES)),
        )
        .route("/backup/latest", get(crate::handlers::backup::get_backup))
        .route(
            "/backup/keep",
            get(crate::handlers::backup::get_keep).put(crate::handlers::backup::put_keep),
        )
        .merge(crate::handlers::mail_accounts::routes())
        .merge(crate::handlers::ai_setup::routes())
        .route("/media/:id", get(crate::handlers::media::get_media))
        .route("/exercises/:id", get(crate::handlers::media::get_media))
        .layer(middleware::from_fn_with_state(state.clone(), log_requests))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::bearer_auth,
        ))
        .layer(cors)
        .with_state(state)
}

async fn log_requests(
    axum::extract::State(state): axum::extract::State<AppState>,
    connect_info: Option<ConnectInfo<SocketAddr>>,
    req: axum::http::Request<axum::body::Body>,
    next: middleware::Next,
) -> axum::response::Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let peer = connect_info
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string());
    let is_local = peer == "127.0.0.1" || peer == "::1";
    let peer_label = if is_local {
        format!("{} (local)", peer)
    } else {
        peer.clone()
    };
    let auth_present = req
        .headers()
        .contains_key(axum::http::header::AUTHORIZATION);
    let auth_hint = req
        .headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(|s| {
            if s.len() > 12 {
                format!("{}...", &s[..12])
            } else {
                "present".to_string()
            }
        })
        .unwrap_or_else(|| "none".to_string());
    let start = std::time::Instant::now();
    let res = next.run(req).await;
    let elapsed = start.elapsed().as_millis();
    let status = res.status().as_u16();
    let line = format!(
        "{} {} from {} {}ms auth={} -> {} [{}]",
        method,
        path,
        peer_label,
        elapsed,
        auth_hint,
        if auth_present { "present" } else { "none" },
        status
    );
    tracing::info!("{}", line);
    logs::push_log(&state.logs, line);
    res
}

/// Imports the exercise catalogue when the `exercises` table is still empty.
///
/// Looks at [`Config::seed_dir`] first, then at the locations a `cargo tauri
/// dev` working directory implies. A deployment that sets `seed_dir` to a
/// checkout gets its catalogue without relying on the process working directory,
/// and one that has already synced keeps skipping this entirely.
fn seed_exercises_if_empty(conn: &rusqlite::Connection, config: &Config) {
    let count: i64 = conn
        .query_row("SELECT count(*) FROM exercises", [], |r| r.get(0))
        .unwrap_or(0);
    if count != 0 {
        return;
    }
    let mut candidates: Vec<std::path::PathBuf> = config.seed_dir.iter().cloned().collect();
    candidates.extend(
        ["data", "../data", "../../data"]
            .into_iter()
            .map(std::path::PathBuf::from),
    );
    for dir in candidates {
        if !dir.join("parsed").exists() {
            continue;
        }
        // This runs before the listener binds and copies the media files, so it
        // can take a while on a first boot. Say so, or a service that is merely
        // slow to start is indistinguishable from one that failed to.
        tracing::info!(seed = %dir.display(), "seeding exercise catalogue");
        let media = &config.media_dir;
        let _ = crate::seed::seed_exercises_to(
            conn,
            &dir.join("parsed"),
            &dir.join("images"),
            &dir.join("videos"),
            &media,
        );
        break;
    }
}

/// Resolves when the process is asked to stop.
///
/// `SIGTERM` is what systemd sends on `stop` and on a Nix rebuild that changes
/// the unit. Without draining, the process dies mid-write and SQLite is left to
/// recover the WAL on next open; draining lets in-flight requests finish and
/// `Connection`'s `Drop` checkpoint cleanly.
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            tracing::warn!(error = %e, "failed to listen for ctrl-c");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(e) => tracing::warn!(error = %e, "failed to listen for SIGTERM"),
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => tracing::info!("received ctrl-c, shutting down"),
        _ = terminate => tracing::info!("received SIGTERM, shutting down"),
    }
}

pub async fn start_server(config: Config) -> anyhow::Result<(u16, JoinHandle<()>)> {
    start_server_with_shutdown(config, shutdown_signal()).await
}

/// Serves until [shutdown] resolves.
///
/// The desktop app passes a signal it never fires, so the embedded server keeps
/// running for the life of the window.
pub async fn start_server_with_shutdown<S>(
    config: Config,
    shutdown: S,
) -> anyhow::Result<(u16, JoinHandle<()>)>
where
    S: std::future::Future<Output = ()> + Send + 'static,
{
    let _ = tracing_subscriber::fmt::try_init();
    let db = db::init_db(&config.db_path)?;
    let state = AppState::new(config, db);
    {
        let conn = state.db.get().unwrap();
        seed_exercises_if_empty(&conn, &state.config);
        // The seeded workflows that need the config (FX rates, Housekeeping,
        // Due tasks, Import statements, Mirror notes), made once; before the
        // watchers start, so their cursors see what the watchers publish.
        if let Err(e) = crate::workflows::seed(&conn, &state.config, db::server_time_ms()) {
            tracing::warn!(error = %format!("{e:#}"), "could not seed the workflows");
        }
        // The single backup kept before there was a history joins it.
        if let Err(e) = crate::phone_backups::adopt_legacy(&conn, &state.config.db_path) {
            tracing::warn!(error = %e, "moving the old phone backup into the history failed");
        }
        if let Some(notes_dir) = &state.config.notes_dir {
            // Runs before the listener binds: a note pushed while the mirror
            // was never consulted (or a file edited while the service was
            // down) must be reconciled before any client can observe a stale
            // half of it.
            if let Err(e) =
                crate::notes_mirror::reconcile(&conn, notes_dir, &state.notes_signatures)
            {
                tracing::warn!(error = %e, "notes mirror reconcile failed");
            }
        }
    }
    let listener = TcpListener::bind(&state.config.bind_addr).await?;
    let port = listener.local_addr()?.port();
    // Start the watchers before the listener: a file dropped in while the
    // service was down is published at start and read by its workflow, and
    // spawning here keeps each watcher's lifetime tied to the server process.
    crate::statements::watch::spawn(state.clone());
    crate::notes_mirror::watch::spawn(state.clone());
    // The engine: the watchers' work, FX rates, pruning and due tasks.
    crate::workflows::spawn(state.clone());
    // Before the listener serves, so a new upload cannot be taken for an old one.
    crate::handlers::receipt_ocr::resume_unfinished(&state);
    crate::handlers::statement_readings::resume_unfinished(&state);
    let router = create_router(state);
    let handle = tokio::spawn(async move {
        // Logged rather than unwrapped: a bind failure surfaces here after the
        // caller already got a port back, and panicking in a task is how a
        // service ends up silently gone.
        if let Err(e) = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(shutdown)
        .await
        {
            tracing::error!(error = %e, "server stopped");
        }
    });
    Ok((port, handle))
}

/// Phone diagnostics: the mobile app ships its recent log lines here on every
/// sync/push, and each line is traced to the server's stdout (tagged
/// `phone`), so debugging a device no longer needs `adb logcat` attached.
async fn phone_logs(axum::Json(payload): axum::Json<serde_json::Value>) -> impl IntoResponse {
    if let Some(lines) = payload.get("lines").and_then(|l| l.as_array()) {
        for line in lines {
            tracing::info!(target: "phone", "{}", line.as_str().unwrap_or(""));
        }
    }
    axum::Json(serde_json::json!({"ok": true}))
}

#[cfg(test)]
pub async fn start_test_server() -> (u16, JoinHandle<()>) {
    start_test_server_with_db(db::init_memory().unwrap()).await
}

#[cfg(test)]
pub async fn start_test_server_with_db(db: db::DbPool) -> (u16, JoinHandle<()>) {
    start_test_server_with_config(Config::default(), db).await
}

/// Starts a server with an explicit [config], for tests that need a specific
/// binding or a configured model key.
#[cfg(test)]
pub async fn start_test_server_with_config(
    config: Config,
    db: db::DbPool,
) -> (u16, JoinHandle<()>) {
    let listener = TcpListener::bind(&config.bind_addr).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let state = AppState::new(config, db);
    // Uploads are read by "Read new receipts", as in the real server.
    crate::workflows::spawn(state.clone());
    let router = create_router(state);
    let handle = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    (port, handle)
}
