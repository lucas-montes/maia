pub mod api;
mod appearance;
mod receipt_folder;
mod settings;
use std::fs;
use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use maia_read::Config as SyncConfig;
use maia_read::notes::{self, Note};
use maia_read::receipts::{self, Receipt};
use maia_read::{dashboard, exercises, finance, insights, nutrition, overview, tasks, urls, workouts};

/// Shared application state managed by Tauri.
struct AppState {
    db: Mutex<Connection>,
}

// ---- Data types ----

#[derive(Serialize, Deserialize, Clone)]
struct SavedUrl {
    /// A TEXT primary key. This was typed as an integer to go with the
    /// `last_insert_rowid()` insert that has now been replaced by a server push,
    /// which sends a client-generated uuid.
    id: String,
    title: Option<String>,
    url: String,
    source: Option<String>,
    tags: String,
    is_new: bool,
    created_at: String,
}

#[derive(Serialize)]
struct CommandResult<T: Serialize> {
    success: bool,
    data: Option<T>,
    error: Option<String>,
}

impl<T: Serialize> CommandResult<T> {
    fn ok(data: T) -> Self {
        Self { success: true, data: Some(data), error: None }
    }

    fn fail(error: impl std::fmt::Display) -> Self {
        Self { success: false, data: None, error: Some(error.to_string()) }
    }
}

/// Runs a read on the app's connection, in the command envelope.
///
/// The queries themselves live in `maia_read`; this is only the lock and the
/// envelope around them.
fn read<T: Serialize>(state: &AppState, query: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> CommandResult<T> {
    match state.db.lock() {
        Ok(conn) => match query(&conn) {
            Ok(data) => CommandResult::ok(data),
            Err(e) => CommandResult::fail(e),
        },
        Err(e) => CommandResult::fail(format!("Database lock error: {e}")),
    }
}

/// [`read`] for one row: a missing row answers "`what` not found".
fn read_one<T: Serialize>(
    state: &AppState,
    what: &str,
    query: impl FnOnce(&Connection) -> rusqlite::Result<Option<T>>,
) -> CommandResult<T> {
    match read(state, query) {
        CommandResult { data: Some(Some(data)), .. } => CommandResult::ok(data),
        CommandResult { success: true, .. } => CommandResult::fail(format!("{what} not found")),
        CommandResult { error, .. } => CommandResult { success: false, data: None, error },
    }
}

/// A row read back to build a push payload. Any failure is `None`, which the
/// callers report as the row not being found.
fn lookup<T>(state: &AppState, query: impl FnOnce(&Connection) -> rusqlite::Result<Option<T>>) -> Option<T> {
    let conn = state.db.lock().ok()?;
    query(&conn).ok().flatten()
}

// ---- Database initialization ----

/// Opens the database read-only.
///
/// The desktop app does not write here. Everything it used to write goes
/// through the sync server, which makes the server the only writer and leaves
/// this process unable to migrate the schema even by accident -- two runners
/// stepping the same database at once was a real source of corruption.
///
/// Opening with SQLITE_OPEN_READ_ONLY means SQLite refuses writes at the engine
/// level, rather than relying on every caller remembering not to write.
fn init_database(db_path: &str) -> Result<Connection, String> {
    maia_read::open_read_only(Path::new(db_path))
        .map_err(|e| format!("Failed to open database read-only: {e}"))
}

/// Where the database lives, from the shared configuration.
///
/// Used to probe `maia.json` and then walk up the tree looking for `maia.db`,
/// which meant a launch from anywhere but the checkout opened a different
/// database than the service was using.
fn get_database_path() -> String {
    sync_config().db_path.display().to_string()
}

/// The API key, from the shared configuration rather than the checkout's
/// `maia.json`, so the app and the service cannot disagree about it.
fn get_sync_api_key_value() -> String {
    sync_config().api_key.clone()
}

/// Fallback used when the configuration cannot be read, so a broken file
/// degrades the sync half of the app instead of preventing it from starting.
/// The service's own `ExecStartPre` reports the real problem with the same file.
static FALLBACK_SYNC_CONFIG: OnceLock<SyncConfig> = OnceLock::new();

/// The API's address, taken from configuration.
///
/// The server runs as its own process now, so this describes where it was told to
/// listen rather than a socket this app owns. Reporting it unconditionally is the
/// point: it used to be read back from a bind that silently failed whenever the
/// service already held the port, which left the pairing QR showing port 0.
fn sync_config() -> &'static SyncConfig {
    match SyncConfig::shared(None) {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("failed to load sync config: {e}");
            FALLBACK_SYNC_CONFIG.get_or_init(SyncConfig::default)
        }
    }
}

#[tauri::command]
fn get_sync_port() -> u16 {
    sync_config().port()
}

#[tauri::command]
fn get_sync_url() -> String {
    format!("http://0.0.0.0:{}", sync_config().port())
}

#[tauri::command]
fn get_sync_api_key() -> String {
    get_sync_api_key_value()
}

fn get_lan_ip_value() -> String {
    if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = socket.local_addr() {
                let ip = addr.ip();
                if !ip.is_loopback() && ip.is_ipv4() {
                    return ip.to_string();
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

#[tauri::command]
fn get_lan_ip() -> String {
    get_lan_ip_value()
}

#[tauri::command]
fn get_sync_lan_url() -> String {
    format!("http://{}:{}", get_lan_ip_value(), sync_config().port())
}

#[tauri::command]
fn get_server_diagnostics() -> serde_json::Value {
    let cfg = sync_config();
    let port = cfg.port();
    let lan_ip = get_lan_ip_value();
    let lan_url = format!("http://{}:{}", lan_ip, port);
    let is_listening = std::net::TcpStream::connect(format!("127.0.0.1:{}", port)).is_ok();
    let api_key = cfg.api_key.clone();
    let masked = mask_secret(&api_key);
    serde_json::json!({
        "port": port,
        "lanUrl": lan_url,
        "bindAddr": cfg.bind_addr,
        "isListening": is_listening,
        "lanIp": lan_ip,
        "apiKeyMasked": masked,
        "hasApiKey": !api_key.is_empty(),
        // Receipt OCR needs a vision model assigned; without one the sync
        // server answers the parse endpoints with 503.
        "ocrEnabled": cfg.ocr_enabled()
    })
}

/// Everything the phone needs to pair, as one object.
///
/// The URL and key are read here rather than in the webview so the pairing
/// details never depend on the webview being able to reach the server.
#[tauri::command]
async fn sync_info(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    // From the database, so they are there while the server is not.
    let times = read(&state, maia_read::sync::times).data;
    let cfg = sync_config();
    let port = cfg.port();
    let lan_ip = get_lan_ip_value();
    Ok(serde_json::json!({
        "port": port,
        // Always loopback for this machine. The configured address is a *bind*
        // address, and a bind address is not somewhere to connect to -- the
        // earlier version handed the webview "0.0.0.0:3030" to fetch from.
        "localUrl": format!("http://127.0.0.1:{port}"),
        "lanUrl": format!("http://{}:{}", lan_ip, port),
        "lanIp": lan_ip,
        "apiKey": cfg.api_key,
        "isListening": api::is_reachable().await,
        "trading212On": cfg.t212.enabled,
        "times": times,
    }))
}

/// Shows only the first and last few characters of a secret, mirroring how the
/// sync API key is displayed.
fn mask_secret(secret: &str) -> String {
    if secret.is_empty() {
        return String::new();
    }
    if secret.len() <= 8 {
        return "***".to_string();
    }
    format!("{}...{}", &secret[..4], &secret[secret.len() - 4..])
}

// ---- Tauri commands ----

#[tauri::command]
fn list_notes(state: tauri::State<AppState>) -> CommandResult<Vec<Note>> {
    read(&state, notes::list)
}

#[tauri::command]
fn read_note(state: tauri::State<AppState>, id: String) -> CommandResult<Note> {
    read_one(&state, "Note", |conn| notes::get(conn, &id))
}

/// A tag as a note's page sends it: an existing one by id, or a new name.
#[derive(Deserialize)]
struct TagChoice {
    id: Option<String>,
    name: String,
}

/// The note's push: the row and the whole set of its tags. Voice clips are
/// left out, so the server keeps the ones it has.
fn note_push(id: &str, title: &str, body: &str, created_at: i64, updated_at: i64, tags: &[TagChoice]) -> serde_json::Value {
    let note_tags: Vec<_> = tags
        .iter()
        .map(|t| {
            let tag_id = t.id.clone().unwrap_or_else(|| uuid::Uuid::now_v7().to_string());
            serde_json::json!({ "tagId": tag_id, "noteId": id, "tagName": t.name })
        })
        .collect();
    serde_json::json!({
        "notes": [{ "id": id, "title": title, "body": body, "createdAt": created_at, "updatedAt": updated_at }],
        "noteTags": note_tags,
        "deleted": [],
    })
}

/// Saves a note through the server, which also rewrites its Markdown file.
/// Returns the note's id, new when `id` is None.
#[tauri::command]
async fn save_note(
    state: tauri::State<'_, AppState>,
    id: Option<String>,
    title: String,
    body: String,
    tags: Vec<TagChoice>,
) -> Result<CommandResult<String>, String> {
    let now = now_ms();
    let (id, created_at) = match id {
        Some(id) => match lookup(&state, |conn| notes::get(conn, &id)) {
            Some(note) => (id, note.created_at),
            None => return Ok(CommandResult::fail("This note no longer exists")),
        },
        None => (uuid::Uuid::now_v7().to_string(), now),
    };
    let result = push_ok("/notes", &note_push(&id, &title, &body, created_at, now, &tags), serde_json::json!({})).await;
    Ok(match result.success {
        true => CommandResult::ok(id),
        false => CommandResult::fail(result.error.unwrap_or_default()),
    })
}

/// Deletes a note by tombstone; the server removes its file.
#[tauri::command]
async fn delete_note(id: String) -> CommandResult<serde_json::Value> {
    push_ok("/notes", &serde_json::json!({ "notes": [], "deleted": [id] }), serde_json::json!({})).await
}

/// A voice clip's sound as a `data:` address the page can play.
#[tauri::command]
async fn note_clip(id: String) -> CommandResult<String> {
    use base64::Engine;
    match api::get_bytes(&format!("/notes/audio/{}", urlencoding_path(&id))).await {
        Ok((bytes, kind)) => CommandResult::ok(format!(
            "data:{};base64,{}",
            kind.unwrap_or_else(|| "audio/mpeg".into()),
            base64::engine::general_purpose::STANDARD.encode(bytes)
        )),
        Err(e) => CommandResult::fail(e.to_message()),
    }
}

/// Keeps an id from reaching another route.
fn urlencoding_path(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect()
}

/// The note's Markdown file in the notes folder, found by the id's first eight
/// characters that end its name; None when there is no folder or no file yet.
fn find_note_file(id: &str) -> Option<PathBuf> {
    let dir = maia_read::Config::shared(None).ok()?.notes_dir.clone()?;
    let end = format!("-{}.md", id.chars().take(8).collect::<String>());
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(&end)))
}

#[tauri::command]
fn note_file(id: String) -> Option<String> {
    find_note_file(&id).map(|p| p.to_string_lossy().into_owned())
}

/// Opens the note's file in the program the system uses for Markdown.
#[tauri::command]
fn open_note_file(app: tauri::AppHandle, id: String) -> CommandResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let Some(path) = find_note_file(&id) else {
        return CommandResult::fail("The server has not written this note's file yet");
    };
    match app.opener().open_path(path.to_string_lossy(), None::<&str>) {
        Ok(()) => CommandResult::ok(()),
        Err(e) => CommandResult::fail(e),
    }
}

/// Creates a tag (`id` None) or renames and recolors one. Tags are not deleted
/// from the desktop.
#[tauri::command]
async fn save_tag(
    state: tauri::State<'_, AppState>,
    id: Option<String>,
    name: String,
    color: Option<i64>,
) -> Result<CommandResult<String>, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Ok(CommandResult::fail("A tag needs a name"));
    }
    let Some(all) = lookup(&state, |conn| tasks::tags(conn).map(Some)) else {
        return Ok(CommandResult::fail("Could not read the tags"));
    };
    let field = |t: &serde_json::Value, k: &str| t.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    if all.iter().any(|t| field(t, "name").to_lowercase() == name.to_lowercase() && Some(field(t, "id")) != id) {
        return Ok(CommandResult::fail(format!("There is already a tag called {name}")));
    }
    let now = now_ms();
    let (id, order, created_at) = match id {
        Some(id) => match all.iter().find(|t| field(t, "id") == id) {
            Some(t) => (id, t["sortOrder"].as_i64().unwrap_or(0), t["createdAt"].as_i64().unwrap_or(now)),
            None => return Ok(CommandResult::fail("This tag no longer exists")),
        },
        None => {
            let next = all.iter().filter_map(|t| t["sortOrder"].as_i64()).max().map_or(0, |m| m + 1);
            (uuid::Uuid::now_v7().to_string(), next, now)
        }
    };
    let body = serde_json::json!({
        "tags": [{ "id": id, "name": name, "color": color, "sortOrder": order, "createdAt": created_at, "updatedAt": now }],
        "deleted": [],
    });
    let result = push_ok("/tags", &body, serde_json::json!({})).await;
    Ok(match result.success {
        true => CommandResult::ok(id),
        false => CommandResult::fail(result.error.unwrap_or_default()),
    })
}

// ---- Receipt commands ----

/// The database's directory, which stored receipt paths are relative to.
fn database_dir() -> PathBuf {
    PathBuf::from(get_database_path())
        .parent()
        .map(|p| p.to_path_buf())
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."))
}

#[tauri::command]
fn list_receipts(state: tauri::State<AppState>) -> CommandResult<Vec<Receipt>> {
    read(&state, receipts::list)
}

/// One receipt; also what the confirm/reopen commands re-read after a push.
fn load_receipt(state: &AppState, id: &str) -> CommandResult<Receipt> {
    read_one(state, "Receipt", |conn| receipts::get(conn, id))
}

#[tauri::command]
fn read_receipt(state: tauri::State<AppState>, id: String) -> CommandResult<Receipt> {
    load_receipt(&state, &id)
}

/// Raw bytes for a receipt image, for the detail view's `<img>`: that
/// endpoint sits behind Bearer auth, which a plain image tag cannot send.
#[tauri::command]
fn read_receipt_picture(
    state: tauri::State<AppState>,
    id: String,
) -> CommandResult<serde_json::Value> {
    let (remote_path, archived_path) =
        match read_one(&state, "Receipt", |conn| receipts::picture_paths(conn, &id)) {
            CommandResult { data: Some(paths), .. } => paths,
            CommandResult { error, .. } => return CommandResult { success: false, data: None, error },
        };

    let Some(path) =
        receipts::image_file(&database_dir(), remote_path.as_deref(), archived_path.as_deref())
    else {
        return CommandResult {
            success: false,
            data: None,
            error: Some("Receipt image not found".to_string()),
        };
    };
    match fs::read(&path) {
        Ok(bytes) => CommandResult {
            success: true,
            data: Some(serde_json::json!({
                "base64": base64_encode(&bytes),
                "contentType": content_type_for_receipt(&path),
            })),
            error: None,
        },
        Err(e) => CommandResult {
            success: false,
            data: None,
            error: Some(format!("Cannot read receipt image {}: {e}", path.display())),
        },
    }
}

/// Content type for a stored receipt image, from its extension.
fn content_type_for_receipt(path: &Path) -> &'static str {
    match path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .as_deref()
        .unwrap_or("")
    {
        "png" => "image/png",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "heif" => "image/heif",
        _ => "image/jpeg",
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Confirms a receipt: the server locks it and files its picture away.
#[tauri::command]
async fn confirm_receipt(
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<CommandResult<Receipt>, String> {
    let result = push_ok(
        &format!("/receipt-pictures/{id}/confirm"),
        &serde_json::json!({}),
        serde_json::json!({}),
    )
    .await;
    Ok(reload_receipt(&state, &id, result))
}

/// The inverse of [`confirm_receipt`].
#[tauri::command]
async fn reopen_receipt(
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<CommandResult<Receipt>, String> {
    let result = push_ok(
        &format!("/receipt-pictures/{id}/reopen"),
        &serde_json::json!({}),
        serde_json::json!({}),
    )
    .await;
    Ok(reload_receipt(&state, &id, result))
}

/// Re-reads a receipt after a push, so the caller gets the stored row rather
/// than echoing back what it asked for.
fn reload_receipt(
    state: &tauri::State<'_, AppState>,
    id: &str,
    result: CommandResult<serde_json::Value>,
) -> CommandResult<Receipt> {
    match result.success {
        true => load_receipt(state, id),
        false => CommandResult {
            success: false,
            data: None,
            error: result.error,
        },
    }
}

/// Asks the server to read a receipt again (`POST /receipt-pictures/:id/parse`).
/// The reading lands in the database once the model answers; the view polls.
#[tauri::command]
async fn reparse_receipt(
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<CommandResult<Receipt>, String> {
    let result = push_ok(
        &format!("/receipt-pictures/{}/parse", path_segment(&id)),
        &serde_json::json!({}),
        serde_json::json!({}),
    )
    .await;
    Ok(reload_receipt(&state, &id, result))
}

/// Lists workout templates, newest first.
#[tauri::command]
fn list_templates(state: tauri::State<AppState>) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, workouts::templates)
}

/// Lists recorded workouts, newest first.
#[tauri::command]
fn list_workouts(state: tauri::State<AppState>) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, workouts::workouts)
}

/// Loads one workout with its exercises and sets (read-only detail view).
#[tauri::command]
fn get_workout(state: tauri::State<AppState>, id: String) -> CommandResult<serde_json::Value> {
    read_one(&state, "Workout", |conn| workouts::workout(conn, &id))
}

/// Lists tasks for the desktop calendar (see [`tasks::in_range`]); recurring
/// anchors are expanded client-side, in `src/lib/recurrence.ts`.
#[tauri::command]
fn list_tasks_range(
    state: tauri::State<AppState>,
    start: i64,
    end: i64,
) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, |conn| tasks::in_range(conn, start, end))
}

/// One task, with everything linked to it (see [`tasks::detail`]).
#[tauri::command]
fn get_task(state: tauri::State<AppState>, id: String) -> CommandResult<serde_json::Value> {
    read_one(&state, "Task", |conn| tasks::detail(conn, &id))
}

/// Creates a calendar event, which is a task with a day and maybe a time.
///
/// `date` is local midnight of the event's day, like every task's. The phone
/// gets it on its next sync.
#[tauri::command]
async fn create_event(
    state: tauri::State<'_, AppState>,
    title: String,
    date: i64,
    start_time_minutes: Option<i64>,
    end_time_minutes: Option<i64>,
    notes: Option<String>,
) -> Result<CommandResult<serde_json::Value>, ()> {
    let sort_order = match read(&state, |conn| tasks::next_sort_order(conn, date)) {
        CommandResult { data: Some(order), .. } => order,
        CommandResult { error, .. } => return Ok(CommandResult::fail(error.unwrap_or_default())),
    };
    let task = event_task(&title, date, start_time_minutes, end_time_minutes, notes, sort_order);
    let payload = serde_json::json!({ "tasks": [task] });
    Ok(push_ok("/tasks", &payload, serde_json::json!({ "id": task["id"] })).await)
}

/// The row `POST /tasks` takes for a new event.
///
/// `carryOver` is off: the phone moves an unfinished task to today, and an
/// event that is over must stay on its day.
fn event_task(
    title: &str,
    date: i64,
    start: Option<i64>,
    end: Option<i64>,
    notes: Option<String>,
    sort_order: i64,
) -> serde_json::Value {
    serde_json::json!({
        "id": uuid::Uuid::now_v7().to_string(),
        "date": date,
        "title": title.trim(),
        "done": 0,
        "taskStatus": 0,
        "carryOver": false,
        "sortOrder": sort_order,
        "startTimeMinutes": start,
        "endTimeMinutes": end,
        "notes": notes.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()),
        "createdAt": now_ms(),
    })
}

/// Changes a task's title, day, times and notes. The server refuses a repeating
/// one, and keeps the change when a phone that has not pulled it syncs.
#[tauri::command]
async fn update_event(
    id: String,
    title: String,
    date: i64,
    start_time_minutes: Option<i64>,
    end_time_minutes: Option<i64>,
    notes: Option<String>,
) -> CommandResult<serde_json::Value> {
    let body = serde_json::json!({
        "title": title,
        "date": date,
        "startTimeMinutes": start_time_minutes,
        "endTimeMinutes": end_time_minutes,
        "notes": notes,
    });
    json_result(api::put(&format!("/tasks/{id}"), &body).await)
}

#[tauri::command]
async fn delete_event(id: String) -> CommandResult<serde_json::Value> {
    json_result(api::delete(&format!("/tasks/{id}")).await)
}

// ---- Mail account commands ----

/// The connected accounts, and which providers can be connected to.
#[tauri::command]
async fn list_mail_accounts() -> CommandResult<serde_json::Value> {
    json_result(api::get("/mail-accounts").await)
}

/// Answers with the sign-in address to open in the browser.
#[tauri::command]
async fn connect_mail_account(provider: String) -> CommandResult<serde_json::Value> {
    json_result(api::post("/mail-accounts/connect", &serde_json::json!({ "provider": provider })).await)
}

#[tauri::command]
async fn disconnect_mail_account(id: String) -> CommandResult<serde_json::Value> {
    json_result(api::delete(&format!("/mail-accounts/{id}")).await)
}

// ---- Goal commands ----

#[tauri::command]
fn list_goals(state: tauri::State<AppState>) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, tasks::goals)
}

// ---- Dashboard commands ----

#[tauri::command]
fn get_counts(state: tauri::State<AppState>) -> CommandResult<dashboard::Counts> {
    read(&state, |conn| Ok(dashboard::counts(conn)))
}

#[tauri::command]
fn get_overview(state: tauri::State<AppState>) -> CommandResult<overview::Overview> {
    read(&state, |conn| overview::overview(conn, &chrono::Local::now()))
}

// ---- URL commands ----

#[tauri::command]
fn list_urls(state: tauri::State<AppState>) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, urls::list)
}

/// A saved url as the frontend expects it back.
#[tauri::command]
async fn create_url(
    title: Option<String>,
    url: String,
    source: Option<String>,
    tags: Option<String>,
) -> CommandResult<SavedUrl> {
    let id = uuid::Uuid::now_v7().to_string();
    let saved = SavedUrl {
        id: id.clone(),
        title: title.clone(),
        url: url.clone(),
        source: source.clone(),
        tags: tags.clone().unwrap_or_else(|| "[]".to_string()),
        is_new: true,
        created_at: now_ms().to_string(),
    };
    let payload = serde_json::json!({
        "urls": [{
            "id": id, "title": title, "url": url, "source": source,
            "tags": tags.unwrap_or_else(|| "[]".to_string()),
            "isNew": true, "createdAt": now_ms(),
        }],
        "deleted": [],
    });
    match push_ok("/urls", &payload, serde_json::json!({})).await {
        CommandResult { success: true, .. } => CommandResult {
            success: true,
            data: Some(saved),
            error: None,
        },
        CommandResult { error, .. } => CommandResult {
            success: false,
            data: None,
            error,
        },
    }
}

/// Deletes a url by tombstone.
///
/// The server has no DELETE and every pull filters on `deleted_at`, so removing
/// the row outright would leave other clients holding a bookmark nothing removes.
#[tauri::command]
async fn delete_url(id: String) -> CommandResult<()> {
    match push_ok(
        "/urls",
        &serde_json::json!({ "urls": [], "deleted": [id] }),
        serde_json::json!({}),
    )
    .await
    {
        CommandResult { success: true, .. } => CommandResult {
            success: true,
            data: None,
            error: None,
        },
        CommandResult { error, .. } => CommandResult {
            success: false,
            data: None,
            error,
        },
    }
}

/// Re-sends a saved url with some of its fields changed; the server keeps
/// the page text it saved for it.
async fn push_url_change(
    state: &tauri::State<'_, AppState>,
    id: &str,
    change: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>),
) -> CommandResult<SavedUrl> {
    let Some(mut entry) = read_url_for_push(state, id) else {
        return CommandResult::fail("This link no longer exists");
    };
    if let Some(obj) = entry.as_object_mut() {
        change(obj);
    }
    let saved = saved_url_from(&entry);
    match push_ok("/urls", &serde_json::json!({ "urls": [entry], "deleted": [] }), serde_json::json!({})).await {
        CommandResult { success: true, .. } => CommandResult::ok(saved),
        CommandResult { error, .. } => CommandResult::fail(error.unwrap_or_default()),
    }
}

/// Marks a link read or not read. Opening a link does not mark it.
#[tauri::command]
async fn set_url_read(state: tauri::State<'_, AppState>, id: String, read: bool) -> Result<CommandResult<SavedUrl>, String> {
    Ok(push_url_change(&state, &id, |o| {
        o.insert("isNew".into(), serde_json::json!(!read));
    })
    .await)
}

/// Changes a link's title, address and tags (a JSON list of words).
#[tauri::command]
async fn update_url(
    state: tauri::State<'_, AppState>,
    id: String,
    title: Option<String>,
    url: String,
    tags: String,
) -> Result<CommandResult<SavedUrl>, String> {
    Ok(push_url_change(&state, &id, |o| {
        o.insert("title".into(), serde_json::json!(title));
        o.insert("url".into(), serde_json::json!(url));
        o.insert("tags".into(), serde_json::json!(tags));
    })
    .await)
}

/// Reads a url back in the shape `POST /urls` expects.
fn read_url_for_push(state: &tauri::State<'_, AppState>, id: &str) -> Option<serde_json::Value> {
    lookup(state, |conn| urls::for_push(conn, id))
}

fn saved_url_from(entry: &serde_json::Value) -> SavedUrl {
    SavedUrl {
        id: entry
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        title: entry
            .get("title")
            .and_then(|v| v.as_str())
            .map(String::from),
        url: entry
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        source: entry
            .get("source")
            .and_then(|v| v.as_str())
            .map(String::from),
        tags: entry
            .get("tags")
            .and_then(|v| v.as_str())
            .unwrap_or("[]")
            .to_string(),
        is_new: entry
            .get("isNew")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        created_at: entry
            .get("createdAt")
            .and_then(|v| v.as_i64())
            .unwrap_or_default()
            .to_string(),
    }
}

#[tauri::command]
fn list_exercises(state: tauri::State<AppState>) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, workouts::exercises)
}

/// The catalogue without its long texts, each exercise with its completed sets.
#[tauri::command]
fn list_trained_exercises(state: tauri::State<AppState>) -> CommandResult<Vec<exercises::ExerciseRow>> {
    read(&state, exercises::list)
}

/// Null when there is no such exercise.
#[tauri::command]
fn get_exercise(state: tauri::State<AppState>, id: String) -> CommandResult<Option<exercises::ExerciseDetail>> {
    read(&state, |conn| exercises::detail(conn, &id))
}

#[tauri::command]
fn list_ingredients(state: tauri::State<AppState>) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, nutrition::ingredients)
}

#[tauri::command]
fn list_stores(state: tauri::State<AppState>) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, nutrition::stores)
}

#[tauri::command]
fn list_meals(state: tauri::State<AppState>) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, nutrition::meals)
}

#[tauri::command]
fn list_body_metrics(state: tauri::State<AppState>) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, nutrition::body_metrics)
}

#[tauri::command]
fn list_tags(state: tauri::State<AppState>) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, tasks::tags)
}

#[tauri::command]
fn list_accounts(state: tauri::State<AppState>) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, finance::accounts)
}

/// The account roots: the institutions the accounts belong under.
///
/// Roots are server-only state — the phone neither sees them nor pushes them —
/// so the desktop reads them from the database rather than over the sync API.
#[tauri::command]
fn list_account_roots(state: tauri::State<AppState>) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, finance::account_roots)
}

#[tauri::command]
fn list_transactions(state: tauri::State<AppState>) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, finance::transactions)
}

#[tauri::command]
fn list_fx_rates(
    state: tauri::State<AppState>,
    filter: Option<finance::FxRateFilter>,
) -> CommandResult<serde_json::Value> {
    let base = base_currency();
    read(&state, |conn| {
        let (items, has_more) = finance::fx_rates(conn, &base, &filter.unwrap_or_default())?;
        Ok(serde_json::json!({ "items": items, "hasMore": has_more, "base": base }))
    })
}

#[tauri::command]
fn list_fx_rate_codes(state: tauri::State<AppState>) -> CommandResult<serde_json::Value> {
    let base = base_currency();
    read(&state, |conn| Ok(serde_json::json!({ "codes": finance::fx_rate_codes(conn, &base)?, "base": base })))
}

// ---- Insights commands ----
//
// Every chart on the Insights screen reads from `maia_read::insights`.

#[tauri::command]
fn exercise_volume(state: tauri::State<AppState>, period: String) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, |conn| insights::exercise_volume(conn, &period))
}

#[tauri::command]
fn nutrition_calories(state: tauri::State<AppState>, period: String) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, |conn| insights::nutrition_calories(conn, &period))
}

#[tauri::command]
fn nutrition_macros(state: tauri::State<AppState>, period: String) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, |conn| insights::nutrition_macros(conn, &period))
}

#[tauri::command]
fn finance_category_totals(
    state: tauri::State<AppState>,
    period: String,
) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, |conn| insights::category_totals(conn, &period))
}

#[tauri::command]
fn finance_account_balance(
    state: tauri::State<AppState>,
    accountId: String,
    period: String,
) -> CommandResult<Vec<serde_json::Value>> {
    read_one(&state, "Account", |conn| insights::account_balance(conn, &accountId, &period))
}

#[tauri::command]
async fn create_store(name: String) -> CommandResult<serde_json::Value> {
    let id = uuid::Uuid::now_v7().to_string();
    push_ok(
        "/stores",
        &serde_json::json!({
            "stores": [{ "id": id, "name": name, "createdAt": now_ms() }],
            "deleted": [],
        }),
        serde_json::json!({ "id": id, "name": name }),
    )
    .await
}

#[tauri::command]
async fn create_fx_rate(
    code: String,
    baseCode: String,
    rateDate: String,
    rateToBase: f64,
) -> CommandResult<serde_json::Value> {
    // A rate entered by hand stays manual; the flag is carried explicitly so a
    // later pull cannot quietly turn it into a fetched one.
    push_ok(
        "/fx-rates",
        &serde_json::json!({
            "rates": [{
                "code": code, "baseCode": baseCode, "rateDate": rateDate,
                "rateToBase": rateToBase, "manual": true,
            }],
            "deleted": [],
        }),
        serde_json::json!({ "code": code }),
    )
    .await
}
// --- Finance scenarios ------------------------------------------------------
//
// Same story as statements: the server is the only writer, so these are thin
// HTTP wrappers over `/finance-scenarios`.

#[tauri::command]
async fn list_finance_scenarios() -> CommandResult<serde_json::Value> {
    json_result(api::get("/finance-scenarios").await)
}

#[tauri::command]
async fn create_finance_scenario(
    name: String,
    assumptions: serde_json::Value,
) -> CommandResult<serde_json::Value> {
    json_result(
        api::post(
            "/finance-scenarios",
            &serde_json::json!({ "name": name, "assumptions": assumptions }),
        )
        .await,
    )
}

#[tauri::command]
async fn update_finance_scenario(
    id: String,
    name: String,
    assumptions: serde_json::Value,
) -> CommandResult<serde_json::Value> {
    json_result(
        api::put(
            &format!("/finance-scenarios/{id}"),
            &serde_json::json!({ "name": name, "assumptions": assumptions }),
        )
        .await,
    )
}

#[tauri::command]
async fn delete_finance_scenario(id: String) -> CommandResult<serde_json::Value> {
    json_result(api::delete(&format!("/finance-scenarios/{id}")).await)
}

#[tauri::command]
async fn get_finance_baseline(windowMonths: Option<u32>) -> CommandResult<serde_json::Value> {
    let path = match windowMonths {
        Some(months) => format!("/finance-scenarios/baseline?windowMonths={months}"),
        None => "/finance-scenarios/baseline".to_string(),
    };
    json_result(api::get(&path).await)
}

#[tauri::command]
async fn project_finance_scenario(
    scenarioId: Option<String>,
    assumptions: Option<serde_json::Value>,
    windowMonths: Option<u32>,
) -> CommandResult<serde_json::Value> {
    json_result(
        api::post(
            "/finance-scenarios/project",
            &serde_json::json!({
                "scenarioId": scenarioId,
                "assumptions": assumptions,
                "windowMonths": windowMonths,
            }),
        )
        .await,
    )
}

// --- Statements -----------------------------------------------------------
//
// Staging lives on the server: it parses files and provider feeds, and it is
// the only process that may write the database. The desktop review screen is a
// thin client over those endpoints, like the phone.
//
// The one exception below is the drop form: the webview's file input cannot
// hand over absolute paths (like every web sandbox), so the picked bytes
// travel through the command and land in the server's dump folder, where the
// watcher takes over. Nothing here parses or imports anything.

fn json_result(
    result: Result<serde_json::Value, api::ApiError>,
) -> CommandResult<serde_json::Value> {
    match result {
        Ok(value) => CommandResult {
            success: true,
            data: Some(value),
            error: None,
        },
        Err(error) => CommandResult {
            success: false,
            data: None,
            error: Some(error.to_message()),
        },
    }
}

/// Whitelists the list filters, so a value from the webview cannot turn into
/// arbitrary query syntax. These are the only statuses and sources the server
/// produces.
fn statement_list_path(status: Option<&str>, source: Option<&str>) -> String {
    let mut path = String::from("/statements");
    let mut separator = '?';
    if let Some(status) = status.filter(|value| {
        matches!(
            *value,
            "staged" | "partial" | "imported" | "ignored" | "error"
        )
    }) {
        path.push(separator);
        path.push_str("status=");
        path.push_str(status);
        separator = '&';
    }
    if let Some(source) =
        source.filter(|value| matches!(*value, "credit_agricole" | "trading212" | "firstrade"))
    {
        path.push(separator);
        path.push_str("source=");
        path.push_str(source);
    }
    path
}

#[tauri::command]
async fn list_statements(
    status: Option<String>,
    source: Option<String>,
) -> CommandResult<serde_json::Value> {
    let path = statement_list_path(status.as_deref(), source.as_deref());
    json_result(api::get(&path).await)
}

#[tauri::command]
async fn get_statement(id: String) -> CommandResult<serde_json::Value> {
    json_result(api::get(&format!("/statements/{id}")).await)
}

/// Percent-encodes a query value, keeping the unreserved set literal.
///
/// A dropped file's path carries directories and possibly non-ASCII names, so
/// it cannot go into a URL raw.
fn url_query_value(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(*byte as char);
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// One dropped file's statements: every account the parser staged from it.
#[tauri::command]
async fn get_statement_file(path: String) -> CommandResult<serde_json::Value> {
    let path = format!("/statements/file?path={}", url_query_value(&path));
    json_result(api::get(&path).await)
}

/// Imports pending lines of several statements in one server transaction.
///
/// Each entry is `{ id, lines, autoLink }`, the same shape the single-statement
/// import takes; the batch form keeps a file-level selection atomic.
#[tauri::command]
async fn import_statements(statements: Vec<serde_json::Value>) -> CommandResult<serde_json::Value> {
    json_result(
        api::post(
            "/statements/import",
            &serde_json::json!({ "statements": statements }),
        )
        .await,
    )
}

/// What importing the same body would do, without doing it.
///
/// The server runs the real import in a transaction and rolls it back, so the
/// numbers this returns are the numbers the import button produces.
#[tauri::command]
async fn preview_statements(statements: Vec<serde_json::Value>) -> CommandResult<serde_json::Value> {
    json_result(
        api::post(
            "/statements/preview",
            &serde_json::json!({ "statements": statements }),
        )
        .await,
    )
}

/// Soft-deletes several statements in one server transaction.
#[tauri::command]
async fn delete_statements(ids: Vec<String>) -> CommandResult<serde_json::Value> {
    json_result(api::post("/statements/delete", &serde_json::json!({ "ids": ids })).await)
}

#[tauri::command]
async fn import_statement(
    id: String,
    lines: Vec<serde_json::Value>,
    auto_link: Option<bool>,
) -> CommandResult<serde_json::Value> {
    let body = serde_json::json!({
        "lines": lines,
        "autoLink": auto_link.unwrap_or(true),
    });
    json_result(api::post(&format!("/statements/{id}/import"), &body).await)
}

#[tauri::command]
async fn ignore_statement(id: String) -> CommandResult<serde_json::Value> {
    json_result(api::post(&format!("/statements/{id}/ignore"), &serde_json::json!({})).await)
}

#[tauri::command]
async fn delete_statement(id: String) -> CommandResult<serde_json::Value> {
    json_result(api::delete(&format!("/statements/{id}")).await)
}

#[tauri::command]
async fn scan_statements() -> CommandResult<serde_json::Value> {
    json_result(api::post("/statements/scan", &serde_json::json!({})).await)
}

#[tauri::command]
async fn list_statement_feeds() -> CommandResult<serde_json::Value> {
    json_result(api::get("/statement-feeds").await)
}

#[tauri::command]
async fn sync_statement_feed(provider: String) -> CommandResult<serde_json::Value> {
    json_result(
        api::post(
            &format!("/statement-feeds/{provider}/sync"),
            &serde_json::json!({}),
        )
        .await,
    )
}

/// One file the drop form picked, with its content (base64).
#[derive(serde::Deserialize)]
struct StatementDrop {
    name: String,
    /// Base64 of the file contents, as `FileReader.readAsDataURL` produced it.
    data: String,
}

/// `export.csv` + suffix 2 becomes `export-2.csv`, keeping the extension
/// recognizable. Mirrors the server's own rule for handled files.
fn disambiguate_dump_name(name: &str, suffix: usize) -> String {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => format!("{stem}-{suffix}.{extension}"),
        _ => format!("{name}-{suffix}"),
    }
}

/// Writes one dropped file into `<dump_dir>/<source>/<name>`.
///
/// Only the final path component of the picked name writes: a name carrying
/// directories would otherwise escape the dump tree. A name already taken
/// gets a numeric suffix rather than an overwrite -- the server may be about
/// to move that exact file out from under us.
///
/// Returns where the file landed, so the banner can show the real path.
fn place_statement_file(
    dump_root: &std::path::Path,
    source: maia_read::sources::SourceId,
    raw_name: &str,
    bytes: &[u8],
) -> Result<std::path::PathBuf, String> {
    let name = raw_name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    if name.is_empty() || name == "." || name == ".." {
        return Err(format!("{raw_name:?} has no usable file name"));
    }
    if !name.contains('.') {
        return Err(format!(
            "{name} has no extension; statement files are CSV exports"
        ));
    }

    let dir = dump_root.join(source.as_str());
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("creating {}: {error}", dir.display()))?;
    let mut target = dir.join(name);
    let mut suffix = 1;
    while target.exists() {
        suffix += 1;
        target = dir.join(disambiguate_dump_name(name, suffix));
    }
    std::fs::write(&target, bytes)
        .map_err(|error| format!("writing {}: {error}", target.display()))?;
    Ok(target)
}

/// Drops picked statement files into the dump folder for one source.
///
/// The server's watcher (inotify, with a slow sweep as backstop) picks them up
/// from here; this command deliberately stops at placing the bytes. It neither
/// triggers a scan nor touches the database.
#[tauri::command]
fn add_statement_files(source: String, files: Vec<StatementDrop>) -> CommandResult<Vec<String>> {
    let Some(source_id) = maia_read::sources::SourceId::parse(&source) else {
        return CommandResult {
            success: false,
            data: None,
            error: Some(format!("unknown statement source: {source}")),
        };
    };
    use base64::Engine as _;
    let engine = base64::engine::general_purpose::STANDARD;
    let dump_root = sync_config().statements_dump_dir();
    let mut placed = Vec::new();
    for file in files {
        let bytes = match engine.decode(file.data.as_bytes()) {
            Ok(bytes) => bytes,
            Err(error) => {
                return CommandResult {
                    success: false,
                    data: None,
                    error: Some(format!("decoding {}: {error}", file.name)),
                };
            }
        };
        match place_statement_file(&dump_root, source_id, &file.name, &bytes) {
            Ok(path) => placed.push(path.display().to_string()),
            Err(error) => {
                return CommandResult {
                    success: false,
                    data: None,
                    error: Some(error),
                };
            }
        }
    }
    CommandResult {
        success: true,
        data: Some(placed),
        error: None,
    }
}

/// One receipt file the import form picked, base64 as `FileReader` produced it.
#[derive(serde::Deserialize)]
struct ReceiptDrop {
    name: String,
    data: String,
}

/// Uploads one or many receipt pictures to the server's OCR endpoint.
///
/// One HTTP request per file — the endpoint keeps a single file part, so
/// "many receipts" cannot ride one body. Results are per-name: a failing
/// upload reports there (with the decode error, or the server's own message
/// such as "ocr not configured") instead of failing the whole batch.
#[tauri::command]
async fn upload_receipt_files(files: Vec<ReceiptDrop>) -> CommandResult<Vec<serde_json::Value>> {
    use base64::Engine as _;
    let engine = base64::engine::general_purpose::STANDARD;
    let mut results: Vec<serde_json::Value> = Vec::new();
    for file in files {
        let upload = match engine.decode(api::strip_data_url(&file.data).as_bytes()) {
            Ok(bytes) => api::UploadFile {
                name: file.name.clone(),
                bytes,
            },
            Err(e) => {
                results.push(serde_json::json!({
                    "name": file.name, "id": null,
                    "error": format!("could not decode the image: {e}"),
                }));
                continue;
            }
        };
        match api::post_multipart::<serde_json::Value>("/receipt-pictures/upload", &[], &upload)
            .await
        {
            Ok(response) => {
                let id = response
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                if id.is_some() {
                    results.push(serde_json::json!({"name": file.name, "id": id, "error": null}));
                } else {
                    results.push(serde_json::json!({
                        "name": file.name, "id": null,
                        "error": "upload succeeded but the response carried no receipt id",
                    }));
                }
            }
            Err(error) => results.push(
                serde_json::json!({"name": file.name, "id": null, "error": error.to_message()}),
            ),
        }
    }
    CommandResult {
        success: true,
        data: Some(results),
        error: None,
    }
}

/// Saves edits to one account — name, type, note, and **the current balance
/// the account holds today**, which is what a person actually knows; the
/// opening balance is not asked for anywhere.
///
/// The stored opening balance is derived: it becomes the typed current
/// balance minus the net effect of the account's live transactions, so the
/// ledger is untouched and every figure computed from opening + net — the
/// list badge, the detail page, the balance chart — lands exactly on the
/// number the user typed.
///
/// The desktop database is read-only, so the edit travels server-ward as a
/// client-wins push of the whole row (the shape `handlers::push::AccountPush`
/// expects); the server's upsert ignores `source`/`external_id` on conflict,
/// keeping statement-linked accounts wired to their provider.
#[tauri::command]
async fn save_account(
    state: tauri::State<'_, AppState>,
    id: String,
    name: String,
    account_type: String,
    current_balance: f64,
    note: String,
) -> Result<CommandResult<serde_json::Value>, String> {
    let trimmed = name.trim().to_string();
    if trimmed.is_empty() {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some("Account name cannot be empty".to_string()),
        });
    }
    if !current_balance.is_finite() {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some("Current balance must be a number".to_string()),
        });
    }

    // Short-lived read lock: row facts plus the net that re-bases the
    // opening balance; nothing held across the awaits below.
    let (old_type, created_at, deleted_at, opening_balance, net) = {
        let conn = state.db.lock().map_err(|e| format!("{e}"))?;
        let Some(facts) = finance::account_facts(&conn, &id).ok().flatten() else {
            return Ok(CommandResult::fail(format!("Account {id} not found")));
        };
        if facts.deleted_at.is_some() {
            return Ok(CommandResult::fail("Account is deleted"));
        }
        let net = finance::net_effect(&conn, &id).map_err(|e| e.to_string())?;
        (facts.account_type, facts.created_at, facts.deleted_at, current_balance - net, net)
    };

    let body = serde_json::json!({
        "accounts": [{
            "id": id,
            "name": trimmed,
            "type": if account_type.trim().is_empty() { old_type.as_str() } else { account_type.trim() },
            "openingBalance": opening_balance,
            "note": if note.trim().is_empty() { serde_json::Value::Null } else { serde_json::Value::String(note.trim().to_string()) },
            "createdAt": created_at,
            "deletedAt": deleted_at,
        }],
        "deleted": [],
    });
    let _ = api::post::<_, serde_json::Value>("/budget-accounts", &body)
        .await
        .map_err(|e| e.to_message())?;

    Ok(CommandResult {
        success: true,
        data: Some(serde_json::json!({"saved": true, "openingBalance": opening_balance, "net": net})),
        error: None,
    })
}

/// Sets (or clears) which provider account an account *is*.
///
/// Deliberately its own endpoint rather than part of `save_account`: the
/// identity columns are server-only and must stay off `/budget-accounts`, the
/// sync surface a phone pushes to. Empty strings mean "clear it".
///
/// The server's refusal text is passed through verbatim — a 409 names the
/// account that already holds the number, which is the only useful thing to
/// show here.
#[tauri::command]
async fn set_account_identity(
    id: String,
    source: String,
    external_id: String,
) -> Result<CommandResult<serde_json::Value>, String> {
    let source = source.trim();
    let external_id = external_id.trim();
    let body = serde_json::json!({
        "source": if source.is_empty() { serde_json::Value::Null } else { serde_json::Value::String(source.to_string()) },
        "externalId": if external_id.is_empty() { serde_json::Value::Null } else { serde_json::Value::String(external_id.to_string()) },
    });
    match api::put::<_, serde_json::Value>(&format!("/accounts/{id}/identity"), &body).await {
        Ok(data) => Ok(CommandResult {
            success: true,
            data: Some(data),
            error: None,
        }),
        Err(error) => Ok(CommandResult {
            success: false,
            data: None,
            error: Some(error.to_message()),
        }),
    }
}

/// Every holding of every securities account, derived by the server's own
/// code from the booked trades and the opening positions.
#[tauri::command]
fn list_positions(state: tauri::State<AppState>) -> CommandResult<Vec<maia_read::trades::Position>> {
    read(&state, finance::positions)
}

/// A path segment with everything but the unreserved characters escaped, so
/// a symbol such as `BRK/B` stays one segment.
fn path_segment(raw: &str) -> String {
    let mut out = String::new();
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// States what a securities account held of a symbol before its trades.
///
/// Server-only state, so it goes through the server's endpoint: the desktop
/// never writes `maia.db` directly.
#[tauri::command]
async fn set_opening_position(
    account_id: String,
    symbol: String,
    quantity: f64,
    cost_basis: f64,
    as_of: i64,
) -> Result<CommandResult<serde_json::Value>, String> {
    let body = serde_json::json!({
        "quantity": quantity,
        "costBasis": cost_basis,
        "asOf": as_of,
    });
    let path = format!(
        "/accounts/{}/opening-positions/{}",
        path_segment(&account_id),
        path_segment(symbol.trim())
    );
    match api::put::<_, serde_json::Value>(&path, &body).await {
        Ok(data) => Ok(CommandResult {
            success: true,
            data: Some(data),
            error: None,
        }),
        Err(error) => Ok(CommandResult {
            success: false,
            data: None,
            error: Some(error.to_message()),
        }),
    }
}

/// Forgets a stated opening position.
#[tauri::command]
async fn clear_opening_position(
    account_id: String,
    symbol: String,
) -> Result<CommandResult<serde_json::Value>, String> {
    let path = format!(
        "/accounts/{}/opening-positions/{}",
        path_segment(&account_id),
        path_segment(symbol.trim())
    );
    match api::delete::<serde_json::Value>(&path).await {
        Ok(data) => Ok(CommandResult {
            success: true,
            data: Some(data),
            error: None,
        }),
        Err(error) => Ok(CommandResult {
            success: false,
            data: None,
            error: Some(error.to_message()),
        }),
    }
}

/// Creates an account root: the institution a set of accounts belongs to.
///
/// The roots are server-only state, so this goes through the server's own
/// endpoint rather than writing the database here — the desktop never writes
/// `maia.db` directly.
#[tauri::command]
async fn create_account_root(
    name: String,
    kind: Option<String>,
) -> Result<CommandResult<serde_json::Value>, String> {
    let body = serde_json::json!({
        "name": name.trim(),
        "kind": kind.unwrap_or_else(|| "neobank".to_string()),
    });
    match api::post::<_, serde_json::Value>("/account-roots", &body).await {
        Ok(data) => Ok(CommandResult {
            success: true,
            data: Some(data),
            error: None,
        }),
        Err(error) => Ok(CommandResult {
            success: false,
            data: None,
            error: Some(error.to_message()),
        }),
    }
}

/// Renames an account root.
#[tauri::command]
async fn rename_account_root(
    id: String,
    name: String,
) -> Result<CommandResult<serde_json::Value>, String> {
    let body = serde_json::json!({ "name": name.trim() });
    match api::put::<_, serde_json::Value>(&format!("/account-roots/{id}"), &body).await {
        Ok(data) => Ok(CommandResult {
            success: true,
            data: Some(data),
            error: None,
        }),
        Err(error) => Ok(CommandResult {
            success: false,
            data: None,
            error: Some(error.to_message()),
        }),
    }
}

/// Moves an account under another root.
///
/// A leaf can only go under a root of its own source. The server's refusal is
/// passed through verbatim — it says which institution the leaf would be filed
/// under wrongly.
#[tauri::command]
async fn move_account_to_root(
    id: String,
    root_id: String,
) -> Result<CommandResult<serde_json::Value>, String> {
    let body = serde_json::json!({ "rootId": root_id });
    match api::put::<_, serde_json::Value>(&format!("/accounts/{id}/root"), &body).await {
        Ok(data) => Ok(CommandResult {
            success: true,
            data: Some(data),
            error: None,
        }),
        Err(error) => Ok(CommandResult {
            success: false,
            data: None,
            error: Some(error.to_message()),
        }),
    }
}

// A receipt is never booked: transactions come from statements, and the
// server links a receipt to one (`maia::matching`). The desktop's old
// "draft expense from a parsed receipt" command is gone with that rule.

/// The receipt's page as the server sees it: reading, store and what to do
/// about it, transaction and candidates, lines, and every effect.
#[tauri::command]
async fn get_receipt_matching(id: String) -> Result<CommandResult<serde_json::Value>, String> {
    let path = format!("/receipt-pictures/{}/matching", path_segment(&id));
    Ok(match api::get::<serde_json::Value>(&path).await {
        Ok(data) => CommandResult { success: true, data: Some(data), error: None },
        Err(e) => CommandResult { success: false, data: None, error: Some(e.to_message()) },
    })
}

/// The reading queue, and what is open on each receipt to review.
#[tauri::command]
async fn get_receipt_progress() -> Result<CommandResult<serde_json::Value>, String> {
    Ok(match api::get::<serde_json::Value>("/receipt-pictures/progress").await {
        Ok(data) => CommandResult { success: true, data: Some(data), error: None },
        Err(e) => CommandResult { success: false, data: None, error: Some(e.to_message()) },
    })
}

/// One action from the receipt's page or the Stores view, sent to the
/// server. Only the matching routes are reachable through it.
#[tauri::command]
async fn matching_request(
    method: String,
    path: String,
    body: Option<serde_json::Value>,
) -> Result<CommandResult<serde_json::Value>, String> {
    let allowed = ["/receipt-pictures/", "/stores/", "/receipt-effects"];
    if !allowed.iter().any(|p| path.starts_with(p)) || path.contains("..") {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some(format!("not a matching route: {path}")),
        });
    }
    let body = body.unwrap_or_else(|| serde_json::json!({}));
    let result = match method.as_str() {
        "GET" => api::get::<serde_json::Value>(&path).await,
        "POST" => api::post::<_, serde_json::Value>(&path, &body).await,
        "PUT" => api::put::<_, serde_json::Value>(&path, &body).await,
        "DELETE" => api::delete::<serde_json::Value>(&path).await,
        other => {
            return Ok(CommandResult {
                success: false,
                data: None,
                error: Some(format!("unknown method {other}")),
            })
        }
    };
    Ok(match result {
        Ok(data) => CommandResult { success: true, data: Some(data), error: None },
        Err(e) => CommandResult { success: false, data: None, error: Some(e.to_message()) },
    })
}

#[tauri::command]
async fn update_ingredient(
    state: tauri::State<'_, AppState>,
    id: String,
    name: String,
    caloriesPer100g: f64,
    proteinPer100g: f64,
    carbsPer100g: f64,
    fatPer100g: f64,
) -> Result<CommandResult<serde_json::Value>, String> {
    // POST /ingredients replaces the whole row, so an edit has to start from
    // what is stored rather than send only the fields that changed.
    let Some(mut ingredient) = read_ingredient_for_push(&state, &id) else {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some(format!("Ingredient {id} not found")),
        });
    };
    if let Some(obj) = ingredient.as_object_mut() {
        obj.insert("name".into(), serde_json::json!(name));
        obj.insert("caloriesPer100g".into(), serde_json::json!(caloriesPer100g));
        obj.insert("proteinPer100g".into(), serde_json::json!(proteinPer100g));
        obj.insert("carbsPer100g".into(), serde_json::json!(carbsPer100g));
        obj.insert("fatPer100g".into(), serde_json::json!(fatPer100g));
    }
    Ok(push_ok("/ingredients", &ingredient, serde_json::json!({ "id": id })).await)
}

#[tauri::command]
async fn create_ingredient(
    name: String,
    caloriesPer100g: f64,
    proteinPer100g: f64,
    carbsPer100g: f64,
    fatPer100g: f64,
    sodiumPer100g: Option<f64>,
    fiberPer100g: Option<f64>,
    sugarPer100g: Option<f64>,
    brand: Option<String>,
    barcode: Option<String>,
) -> CommandResult<serde_json::Value> {
    // Option only so an older front-end that omits these still calls in cleanly;
    // an omitted field means zero.
    let id = uuid::Uuid::now_v7().to_string();
    push_ok(
        "/ingredients",
        &serde_json::json!({
            "id": id,
            "name": name,
            "caloriesPer100g": caloriesPer100g,
            "proteinPer100g": proteinPer100g,
            "carbsPer100g": carbsPer100g,
            "fatPer100g": fatPer100g,
            "sodiumPer100g": sodiumPer100g,
            "fiberPer100g": fiberPer100g,
            "sugarPer100g": sugarPer100g,
            "isArchived": false,
            "brand": brand,
            "barcode": barcode,
            "createdAt": now_ms(),
            "pictures": [],
            "prices": [],
            "deleted": [],
        }),
        serde_json::json!({ "id": id }),
    )
    .await
}

/// An ingredient in the shape `POST /ingredients` expects, pictures and prices
/// included: the endpoint upserts all three, so sending empty lists would wipe
/// them.
fn read_ingredient_for_push(state: &tauri::State<AppState>, id: &str) -> Option<serde_json::Value> {
    lookup(state, |conn| nutrition::ingredient_for_push(conn, id))
}

/// The deployment's base currency, for the price-tracking aggregates below.
/// Defaults to EUR -- same fallback `Config::base_currency` itself uses --
/// rather than failing a read command outright when the config cannot load.
fn base_currency() -> String {
    maia_read::Config::shared(None)
        .map(|c| c.base_currency.clone())
        .unwrap_or_else(|_| "EUR".to_string())
}

/// Exposes the deployment's base currency to the finance views: a transaction
/// already in base currency must not be shown as `X base (rate 1)` noise, and
/// only converted rows earn that line.
#[tauri::command]
fn get_base_currency() -> CommandResult<String> {
    CommandResult {
        success: true,
        data: Some(base_currency()),
        error: None,
    }
}

/// Records a price observation for an existing ingredient (T03's "Add price",
/// parity with mobile's price sheet). Like `update_ingredient`, this starts
/// from the ingredient's current push payload and appends to it rather than
/// sending only the new row, because `POST /ingredients` upserts everything
/// it is given.
#[tauri::command]
async fn add_ingredient_price(
    state: tauri::State<'_, AppState>,
    ingredientId: String,
    storeId: String,
    price: f64,
    currencyCode: String,
    packageGrams: Option<f64>,
    recordedAt: i64,
    sourceUrl: Option<String>,
) -> Result<CommandResult<serde_json::Value>, String> {
    let Some(mut ingredient) = read_ingredient_for_push(&state, &ingredientId) else {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some(format!("Ingredient {ingredientId} not found")),
        });
    };
    let id = uuid::Uuid::now_v7().to_string();
    let new_price = serde_json::json!({
        "id": id,
        "ingredientId": ingredientId,
        "storeId": storeId,
        "price": price,
        "currencyCode": currencyCode,
        "packageGrams": packageGrams,
        "recordedAt": recordedAt,
        "sourceUrl": sourceUrl,
    });
    if let Some(obj) = ingredient.as_object_mut() {
        match obj.get_mut("prices").and_then(|p| p.as_array_mut()) {
            Some(prices) => prices.push(new_price),
            None => {
                obj.insert("prices".into(), serde_json::Value::Array(vec![new_price]));
            }
        }
    }
    Ok(push_ok("/ingredients", &ingredient, serde_json::json!({ "id": id })).await)
}

/// Matches one parsed receipt line item to an existing ingredient (T02),
/// recording a price observation at the receipt's own store and date. The
/// store is found-or-created by the receipt's merchant name server-side (see
/// `POST /ingredient-prices/match`); this command only forwards the inputs
/// the match dialog collects.
#[tauri::command]
async fn match_receipt_item(
    ingredientId: String,
    merchant: String,
    price: f64,
    currencyCode: String,
    packageGrams: Option<f64>,
    recordedAt: i64,
    sourceUrl: Option<String>,
) -> CommandResult<serde_json::Value> {
    json_result(
        api::post(
            "/ingredient-prices/match",
            &serde_json::json!({
                "ingredientId": ingredientId,
                "merchant": merchant,
                "price": price,
                "currencyCode": currencyCode,
                "packageGrams": packageGrams,
                "recordedAt": recordedAt,
                "sourceUrl": sourceUrl,
            }),
        )
        .await,
    )
}

/// Every ingredient's price per 100g for the given period (one of "week",
/// "month", "year") containing `atMs`, with the price per gram of `nutrient`,
/// cheapest first (see [`nutrition::nutrient_price_comparison`]).
#[tauri::command]
fn nutrient_price_comparison(
    state: tauri::State<AppState>,
    period: String,
    nutrient: String,
    atMs: i64,
) -> CommandResult<Vec<serde_json::Value>> {
    let Some(period) = parse_period(&period) else {
        return CommandResult::fail(format!("unknown period '{period}'"));
    };
    let base = base_currency();
    read(&state, |conn| nutrition::nutrient_price_comparison(conn, &base, period, &nutrient, atMs))
}

/// A logged meal's estimated cost (see `maia_read::pricing::meal_cost_estimate`):
/// `null` data when nothing in it has ever been priced, otherwise the total
/// in the deployment's base currency plus whether every ingredient
/// contributed (`complete: false` means a partial, best-effort sum).
#[tauri::command]
fn meal_cost_estimate(state: tauri::State<AppState>, mealId: String) -> CommandResult<serde_json::Value> {
    let conn = match state.db.lock() {
        Ok(c) => c,
        Err(e) => return CommandResult { success: false, data: None, error: Some(format!("lock {e}")) },
    };
    match maia_read::pricing::meal_cost_estimate(&conn, &mealId, &base_currency()) {
        Ok(Some(estimate)) => CommandResult {
            success: true,
            data: Some(serde_json::json!({
                "totalBase": estimate.total_base,
                "complete": estimate.complete,
                "currencyCode": base_currency(),
            })),
            error: None,
        },
        Ok(None) => CommandResult { success: true, data: None, error: None },
        Err(e) => CommandResult { success: false, data: None, error: Some(format!("{e}")) },
    }
}

/// The day/week/month "estimated food spend" rollup: every logged meal's cost
/// estimate, bucketed and summed. `bucket` is one of "day", "week", "month".
#[tauri::command]
fn food_spend_rollup(
    state: tauri::State<AppState>,
    bucket: String,
    sinceMs: i64,
    untilMs: i64,
) -> CommandResult<Vec<serde_json::Value>> {
    let Some(bucket) = parse_period(&bucket) else {
        return CommandResult { success: false, data: None, error: Some(format!("unknown bucket '{bucket}'")) };
    };
    let conn = match state.db.lock() {
        Ok(c) => c,
        Err(e) => return CommandResult { success: false, data: None, error: Some(format!("lock {e}")) },
    };
    match maia_read::pricing::food_spend_rollup(&conn, &base_currency(), bucket, sinceMs, untilMs) {
        Ok(buckets) => CommandResult {
            success: true,
            data: Some(
                buckets
                    .into_iter()
                    .map(|b| {
                        serde_json::json!({
                            "bucketStartMs": b.bucket_start_ms,
                            "totalBase": b.total_base,
                            "complete": b.complete,
                        })
                    })
                    .collect(),
            ),
            error: None,
        },
        Err(e) => CommandResult { success: false, data: None, error: Some(format!("{e}")) },
    }
}

fn parse_period(s: &str) -> Option<maia_read::pricing::Period> {
    match s {
        "day" => Some(maia_read::pricing::Period::Day),
        "week" => Some(maia_read::pricing::Period::Week),
        "month" => Some(maia_read::pricing::Period::Month),
        "year" => Some(maia_read::pricing::Period::Year),
        _ => None,
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// POSTs to the server and maps the result onto the app's command envelope.
///
/// Every write goes through here, so an unreachable server produces the same
/// clear message everywhere instead of a different failure per command.
async fn push_ok(
    path: &str,
    body: &serde_json::Value,
    data: serde_json::Value,
) -> CommandResult<serde_json::Value> {
    match api::post::<_, serde_json::Value>(path, body).await {
        Ok(_) => CommandResult {
            success: true,
            data: Some(data),
            error: None,
        },
        Err(e) => CommandResult {
            success: false,
            data: None,
            error: Some(e.to_message()),
        },
    }
}

// --- Foods (recipes) ------------------------------------------------------
//
// A food carries no nutrition of its own: `maia_read::nutrition` derives it
// from the composition on every read, so an ingredient edit is visible in
// every food built from it with nothing to recompute.

/// Every food with its composition and its resolved nutrition.
#[tauri::command]
fn list_foods(state: tauri::State<AppState>) -> CommandResult<Vec<serde_json::Value>> {
    read(&state, nutrition::foods)
}

/// Creates a food with its whole composition.
///
/// The composition is written wholesale rather than appended to, so a corrected
/// recipe cannot leave a stale part behind -- and `POST /foods` takes the
/// incoming list as the whole recipe for the same reason.
#[tauri::command]
async fn create_food(
    state: tauri::State<'_, AppState>,
    name: String,
    components: Vec<serde_json::Value>,
    cooked_weight: Option<f64>,
) -> Result<CommandResult<serde_json::Value>, String> {
    if let Err(e) = check_food_name(&name) {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some(e),
        });
    }
    if let Err(e) = check_components(&state, &components) {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some(e),
        });
    }
    let cooked_weight = match check_cooked_weight(cooked_weight) {
        Ok(w) => w,
        Err(e) => {
            return Ok(CommandResult {
                success: false,
                data: None,
                error: Some(e),
            });
        }
    };
    let id = uuid::Uuid::now_v7().to_string();
    let payload = serde_json::json!({
        "items": [{
            "id": id,
            "name": name.trim(),
            "createdAt": now_ms(),
            "archivedAt": serde_json::Value::Null,
            "cookedWeight": cooked_weight,
            "components": components,
        }],
        "deleted": [],
    });
    Ok(push_ok("/foods", &payload, serde_json::json!({ "id": id })).await)
}

#[tauri::command]
async fn update_food(
    state: tauri::State<'_, AppState>,
    id: String,
    name: String,
    components: Vec<serde_json::Value>,
    cooked_weight: Option<f64>,
) -> Result<CommandResult<serde_json::Value>, String> {
    if let Err(e) = check_food_name(&name) {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some(e),
        });
    }
    if let Err(e) = check_components(&state, &components) {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some(e),
        });
    }
    let cooked_weight = match check_cooked_weight(cooked_weight) {
        Ok(w) => w,
        Err(e) => {
            return Ok(CommandResult {
                success: false,
                data: None,
                error: Some(e),
            });
        }
    };
    // The push replaces the whole row, so the fields the form does not carry --
    // when it was created, whether it is archived -- have to be read back first.
    let Some(mut food) = read_food_for_push(&state, &id) else {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some("Food not found".into()),
        });
    };
    if let Some(obj) = food.as_object_mut() {
        obj.insert("name".into(), serde_json::json!(name.trim()));
        obj.insert("components".into(), serde_json::Value::Array(components));
        obj.insert("cookedWeight".into(), serde_json::json!(cooked_weight));
    }
    Ok(push_ok(
        "/foods",
        &serde_json::json!({ "items": [food], "deleted": [] }),
        serde_json::json!({ "id": id }),
    )
    .await)
}

#[tauri::command]
async fn archive_food(
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<CommandResult<serde_json::Value>, String> {
    push_food_archived(&state, id, true).await
}

#[tauri::command]
async fn restore_food(
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<CommandResult<serde_json::Value>, String> {
    push_food_archived(&state, id, false).await
}

/// Archives or restores a food by re-sending it with `archivedAt` set or null.
///
/// The server has no archive endpoint for foods; `archivedAt` rides along on the
/// ordinary push, so the rest of the row has to be read back and resent intact.
async fn push_food_archived(
    state: &tauri::State<'_, AppState>,
    id: String,
    archived: bool,
) -> Result<CommandResult<serde_json::Value>, String> {
    let Some(mut food) = read_food_for_push(state, &id) else {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some("Food not found".into()),
        });
    };
    if let Some(obj) = food.as_object_mut() {
        obj.insert(
            "archivedAt".into(),
            if archived {
                serde_json::json!(now_ms())
            } else {
                serde_json::Value::Null
            },
        );
    }
    Ok(push_ok(
        "/foods",
        &serde_json::json!({ "items": [food], "deleted": [] }),
        serde_json::json!({ "id": id }),
    )
    .await)
}

fn check_food_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Name is required".into());
    }
    Ok(())
}

/// Validates the recipe's final weight after cooking.
///
/// It is the per-100g denominator, so zero or negative would make the recipe
/// unloggable. The desktop editor defaults an empty field to the raw total, so
/// a missing value here means a caller bypassed that default.
fn check_cooked_weight(cooked_weight: Option<f64>) -> Result<f64, String> {
    match cooked_weight {
        Some(w) if w > 0.0 => Ok(w),
        _ => Err("Enter the final weight after cooking (greater than zero)".into()),
    }
}

/// Validates a composition before it is sent.
///
/// The server does none of this: `POST /foods` silently drops a part naming an
/// ingredient it has never seen, and accepts negative amounts. Validating here
/// is what turns those into a clear refusal instead of a recipe that quietly
/// loses an ingredient after it was reported as saved.
fn check_components(
    state: &tauri::State<'_, AppState>,
    components: &[serde_json::Value],
) -> Result<(), String> {
    if components.is_empty() {
        return Err("A food needs at least one ingredient".into());
    }
    let conn = state.db.lock().map_err(|e| format!("lock {e}"))?;
    let mut seen: Vec<String> = Vec::new();
    for (i, c) in components.iter().enumerate() {
        let ingredient_id = c
            .get("ingredientId")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        if ingredient_id.is_empty() {
            return Err(format!("Part {} has no ingredient", i + 1));
        }
        let amount = c.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if amount <= 0.0 {
            return Err(format!("Part {} needs an amount greater than zero", i + 1));
        }
        if seen.iter().any(|s| s == ingredient_id) {
            return Err(format!("Ingredient {ingredient_id} appears twice"));
        }
        seen.push(ingredient_id.to_string());

        if !nutrition::is_usable_ingredient(&conn, ingredient_id) {
            return Err(format!("Unknown ingredient {ingredient_id}"));
        }
    }
    Ok(())
}

/// A food in the shape `POST /foods` expects, with its composition included.
fn read_food_for_push(state: &tauri::State<'_, AppState>, id: &str) -> Option<serde_json::Value> {
    lookup(state, |conn| nutrition::food_for_push(conn, id))
}

/// A whole template tree in the shape `POST /templates` expects; every
/// template edit starts from it (see [`workouts::template_for_push`]).
fn template_payload(state: &tauri::State<'_, AppState>, template_id: &str) -> Option<serde_json::Value> {
    lookup(state, |conn| workouts::template_for_push(conn, template_id))
}

#[tauri::command]
async fn create_template(id: String, name: String) -> CommandResult<serde_json::Value> {
    let now = now_ms();
    push_ok("/templates", &serde_json::json!({
        "workoutTemplates": [{
            "id": id, "name": name, "notes": serde_json::Value::Null,
            "startDate": now, "recurrence": serde_json::Value::Null,
            "excludedDates": serde_json::Value::Null, "sourceRoutineId": serde_json::Value::Null,
            "createdAt": now, "updatedAt": now,
        }],
        "workoutTemplateExercises": [],
        "workoutTemplateSets": [],
        "deleted": [],
    }), serde_json::json!({ "id": id }))
    .await
}

#[tauri::command]
async fn update_template(
    state: tauri::State<'_, AppState>,
    id: String,
    name: String,
    notes: Option<String>,
    recurrence: Option<String>,
) -> Result<CommandResult<serde_json::Value>, String> {
    let Some(mut payload) = template_payload(&state, &id) else {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some("Template not found".into()),
        });
    };
    if let Some(list) = payload
        .get_mut("workoutTemplates")
        .and_then(|v| v.as_array_mut())
    {
        if let Some(first) = list.first_mut().and_then(|v| v.as_object_mut()) {
            first.insert("name".into(), serde_json::json!(name));
            first.insert("notes".into(), serde_json::json!(notes));
            first.insert("recurrence".into(), serde_json::json!(recurrence));
        }
    }
    Ok(push_ok("/templates", &payload, serde_json::json!({ "id": id })).await)
}

/// Deletes a template by tombstoning it.
///
/// The server has no DELETE; a tombstone is what every pull filters on, and the
/// exercises and sets have to be named too or they would be orphaned pointing at
/// a template nothing can see.
#[tauri::command]
async fn delete_template(
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<CommandResult<serde_json::Value>, String> {
    let Some(mut payload) = template_payload(&state, &id) else {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some("Template not found".into()),
        });
    };
    let mut deleted: Vec<String> = vec![id.clone()];
    if let Some(list) = payload
        .get("workoutTemplateSets")
        .and_then(|v| v.as_array())
    {
        deleted.extend(
            list.iter()
                .filter_map(|s| s.get("id").and_then(|v| v.as_str()).map(String::from)),
        );
    }
    if let Some(list) = payload
        .get("workoutTemplateExercises")
        .and_then(|v| v.as_array())
    {
        deleted.extend(
            list.iter()
                .filter_map(|e| e.get("id").and_then(|v| v.as_str()).map(String::from)),
        );
    }
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("deleted".into(), serde_json::json!(deleted));
    }
    Ok(push_ok("/templates", &payload, serde_json::json!({ "id": id })).await)
}

#[tauri::command]
async fn add_template_exercise(
    state: tauri::State<'_, AppState>,
    templateId: String,
    exerciseId: String,
) -> Result<CommandResult<serde_json::Value>, String> {
    let Some(mut payload) = template_payload(&state, &templateId) else {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some("Template not found".into()),
        });
    };
    let next_sort = payload
        .get("workoutTemplateExercises")
        .and_then(|v| v.as_array())
        .and_then(|list| {
            list.iter()
                .filter_map(|e| e.get("sortOrder").and_then(|v| v.as_i64()))
                .max()
        })
        .map(|m| m + 1)
        .unwrap_or(0);
    let id = uuid::Uuid::now_v7().to_string();
    if let Some(list) = payload
        .get_mut("workoutTemplateExercises")
        .and_then(|v| v.as_array_mut())
    {
        list.push(serde_json::json!({
            "id": id, "templateId": templateId, "exerciseId": exerciseId,
            "sortOrder": next_sort, "notes": serde_json::Value::Null,
        }));
    }
    Ok(push_ok("/templates", &payload, serde_json::json!({ "id": id })).await)
}

#[tauri::command]
async fn update_template_exercise(
    state: tauri::State<'_, AppState>,
    id: String,
    notes: Option<String>,
) -> Result<CommandResult<serde_json::Value>, String> {
    let Some((template_id, payload)) = find_template_of_exercise(&state, &id) else {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some("Template exercise not found".into()),
        });
    };
    let mut payload = payload;
    if let Some(list) = payload
        .get_mut("workoutTemplateExercises")
        .and_then(|v| v.as_array_mut())
    {
        for e in list.iter_mut() {
            if e.get("id").and_then(|v| v.as_str()) == Some(id.as_str()) {
                e.as_object_mut()
                    .map(|o| o.insert("notes".into(), serde_json::json!(notes)));
            }
        }
    }
    Ok(push_ok(
        "/templates",
        &payload,
        serde_json::json!({ "id": id, "templateId": template_id }),
    )
    .await)
}

#[tauri::command]
async fn delete_template_exercise(
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<CommandResult<serde_json::Value>, String> {
    let Some((template_id, mut payload)) = find_template_of_exercise(&state, &id) else {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some("Template exercise not found".into()),
        });
    };
    // Its sets go too, or they would be left pointing at a tombstoned exercise.
    let mut deleted = vec![id.clone()];
    if let Some(list) = payload
        .get("workoutTemplateSets")
        .and_then(|v| v.as_array())
    {
        deleted.extend(
            list.iter()
                .filter(|s| {
                    s.get("templateExerciseId").and_then(|v| v.as_str()) == Some(id.as_str())
                })
                .filter_map(|s| s.get("id").and_then(|v| v.as_str()).map(String::from)),
        );
    }
    if let Some(list) = payload
        .get_mut("workoutTemplateExercises")
        .and_then(|v| v.as_array_mut())
    {
        list.retain(|e| e.get("id").and_then(|v| v.as_str()) != Some(id.as_str()));
    }
    if let Some(list) = payload
        .get_mut("workoutTemplateSets")
        .and_then(|v| v.as_array_mut())
    {
        list.retain(|s| s.get("templateExerciseId").and_then(|v| v.as_str()) != Some(id.as_str()));
    }
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("deleted".into(), serde_json::json!(deleted));
    }
    Ok(push_ok(
        "/templates",
        &payload,
        serde_json::json!({ "id": id, "templateId": template_id }),
    )
    .await)
}

/// The template an exercise belongs to, with that template's whole payload.
fn find_template_of_exercise(
    state: &tauri::State<'_, AppState>,
    exercise_id: &str,
) -> Option<(String, serde_json::Value)> {
    let template_id = lookup(state, |conn| workouts::template_of_exercise(conn, exercise_id))?;
    template_payload(state, &template_id).map(|p| (template_id, p))
}

/// Reads an exercise image or video as a data URL.
///
/// The webview cannot be relied on to fetch `GET /media/*` from the server, so
/// the bytes come through the bridge as base64 and become a `data:` URL. A data
/// URL also avoids the `asset:` conversion a local file path would need.
#[tauri::command]
fn exercise_media(
    state: tauri::State<AppState>,
    id: String,
    video: bool,
) -> CommandResult<serde_json::Value> {
    use base64::Engine as _;

    // The id comes from the database but still reaches the filesystem, so it
    // gets the same check the server applies to its own media routes.
    if id.is_empty()
        || id.contains('/')
        || id.contains('\\')
        || id.contains("..")
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    {
        return CommandResult {
            success: false,
            data: None,
            error: Some("Invalid media id".into()),
        };
    }

    let dir = sync_config().media_dir();
    let (file, content_type) = if video {
        (dir.join(format!("{id}.mp4")), "video/mp4")
    } else {
        (dir.join(format!("{id}.jpg")), "image/jpeg")
    };
    let _ = &state;

    match std::fs::read(&file) {
        Ok(bytes) => {
            let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
            CommandResult {
                success: true,
                data: Some(serde_json::json!({
                    "contentType": content_type,
                    "dataUrl": format!("data:{content_type};base64,{encoded}"),
                })),
                error: None,
            }
        }
        // Absent media is normal -- most exercises have no image -- so the
        // caller gets a null rather than an error it has to special-case.
        Err(_) => CommandResult {
            success: true,
            data: Some(serde_json::Value::Null),
            error: None,
        },
    }
}
/// Reads a whole template with its exercises and sets, for the detail pane.
#[tauri::command]
fn get_template(state: tauri::State<AppState>, id: String) -> CommandResult<serde_json::Value> {
    read_one(&state, "Template", |conn| workouts::template(conn, &id))
}

/// The template a set belongs to, with that template's whole payload.
fn find_template_of_set(
    state: &tauri::State<'_, AppState>,
    set_id: &str,
) -> Option<(String, serde_json::Value)> {
    let exercise_id = lookup(state, |conn| workouts::exercise_of_set(conn, set_id))?;
    find_template_of_exercise(state, &exercise_id)
}

#[tauri::command]
async fn add_template_set(
    state: tauri::State<'_, AppState>,
    templateExerciseId: String,
    reps: Option<i64>,
    weightKg: Option<f64>,
    restSeconds: Option<i64>,
    durationMinutes: Option<i64>,
    distanceMeters: Option<f64>,
) -> Result<CommandResult<serde_json::Value>, String> {
    let Some((template_id, mut payload)) = find_template_of_exercise(&state, &templateExerciseId)
    else {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some("Template exercise not found".into()),
        });
    };
    let next_number = payload
        .get("workoutTemplateSets")
        .and_then(|v| v.as_array())
        .map(|list| {
            list.iter()
                .filter(|s| {
                    s.get("templateExerciseId").and_then(|v| v.as_str())
                        == Some(templateExerciseId.as_str())
                })
                .filter_map(|s| s.get("setNumber").and_then(|v| v.as_i64()))
                .max()
                .map(|m| m + 1)
                .unwrap_or(1)
        })
        .unwrap_or(1);
    let id = uuid::Uuid::now_v7().to_string();
    if let Some(list) = payload
        .get_mut("workoutTemplateSets")
        .and_then(|v| v.as_array_mut())
    {
        list.push(serde_json::json!({
            "id": id, "templateExerciseId": templateExerciseId, "setNumber": next_number,
            "reps": reps, "weightKg": weightKg, "restSeconds": restSeconds,
            "durationMinutes": durationMinutes, "distanceMeters": distanceMeters,
        }));
    }
    Ok(push_ok(
        "/templates",
        &payload,
        serde_json::json!({ "id": id, "templateId": template_id }),
    )
    .await)
}

#[tauri::command]
async fn update_template_set(
    state: tauri::State<'_, AppState>,
    id: String,
    reps: Option<i64>,
    weightKg: Option<f64>,
    restSeconds: Option<i64>,
    durationMinutes: Option<i64>,
    distanceMeters: Option<f64>,
) -> Result<CommandResult<serde_json::Value>, String> {
    let Some((template_id, mut payload)) = find_template_of_set(&state, &id) else {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some("Set not found".into()),
        });
    };
    if let Some(list) = payload
        .get_mut("workoutTemplateSets")
        .and_then(|v| v.as_array_mut())
    {
        for s in list.iter_mut() {
            if s.get("id").and_then(|v| v.as_str()) == Some(id.as_str()) {
                if let Some(obj) = s.as_object_mut() {
                    obj.insert("reps".into(), serde_json::json!(reps));
                    obj.insert("weightKg".into(), serde_json::json!(weightKg));
                    obj.insert("restSeconds".into(), serde_json::json!(restSeconds));
                    obj.insert("durationMinutes".into(), serde_json::json!(durationMinutes));
                    obj.insert("distanceMeters".into(), serde_json::json!(distanceMeters));
                }
            }
        }
    }
    Ok(push_ok(
        "/templates",
        &payload,
        serde_json::json!({ "id": id, "templateId": template_id }),
    )
    .await)
}

#[tauri::command]
async fn delete_template_set(
    state: tauri::State<'_, AppState>,
    id: String,
) -> Result<CommandResult<serde_json::Value>, String> {
    let Some((template_id, mut payload)) = find_template_of_set(&state, &id) else {
        return Ok(CommandResult {
            success: false,
            data: None,
            error: Some("Set not found".into()),
        });
    };
    if let Some(list) = payload
        .get_mut("workoutTemplateSets")
        .and_then(|v| v.as_array_mut())
    {
        list.retain(|s| s.get("id").and_then(|v| v.as_str()) != Some(id.as_str()));
    }
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("deleted".into(), serde_json::json!([id]));
    }
    Ok(push_ok(
        "/templates",
        &payload,
        serde_json::json!({ "id": id, "templateId": template_id }),
    )
    .await)
}
// Settings commands live in `settings.rs`.

// ---- App entry point ----

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let db_path = get_database_path();
    let conn = init_database(&db_path).expect("Failed to initialize database");
    let app_state = AppState {
        db: Mutex::new(conn),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(appearance::plugin())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            appearance::read_appearance,
            appearance::save_appearance,
            settings::read_settings,
            settings::save_secrets,
            settings::test_model,
            get_sync_port,
            get_sync_url,
            get_sync_api_key,
            get_lan_ip,
            get_sync_lan_url,
            get_server_diagnostics,
            sync_info,
            list_notes,
            read_note,
            save_note,
            delete_note,
            note_clip,
            note_file,
            open_note_file,
            save_tag,
            list_receipts,
            read_receipt,
            read_receipt_picture,
            confirm_receipt,
            reopen_receipt,
            reparse_receipt,
            list_tasks_range,
            get_task,
            create_event,
            update_event,
            delete_event,
            list_mail_accounts,
            connect_mail_account,
            disconnect_mail_account,
            list_templates,
            list_workouts,
            get_workout,
            list_goals,
            get_counts,
            get_overview,
            list_urls,
            create_url,
            delete_url,
            set_url_read,
            update_url,
            list_exercises,
            list_trained_exercises,
            get_exercise,
            list_ingredients,
            list_stores,
            list_meals,
            list_body_metrics,
            list_tags,
            list_accounts,
            list_account_roots,
            list_positions,
            set_opening_position,
            clear_opening_position,
            create_account_root,
            rename_account_root,
            move_account_to_root,
            list_transactions,
            get_base_currency,
            upload_receipt_files,
            receipt_folder::scan_receipt_folder,
            receipt_folder::upload_receipt_path,
            get_receipt_matching,
            get_receipt_progress,
            matching_request,
            save_account,
            set_account_identity,
            list_fx_rates,
            list_fx_rate_codes,
            exercise_volume,
            nutrition_calories,
            nutrition_macros,
            finance_category_totals,
            finance_account_balance,
            list_statements,
            get_statement,
            get_statement_file,
            import_statement,
            import_statements,
            preview_statements,
            delete_statements,
            ignore_statement,
            delete_statement,
            add_statement_files,
            scan_statements,
            list_statement_feeds,
            sync_statement_feed,
            create_store,
            create_fx_rate,
            list_finance_scenarios,
            create_finance_scenario,
            update_finance_scenario,
            delete_finance_scenario,
            get_finance_baseline,
            project_finance_scenario,
            update_ingredient,
            create_ingredient,
            add_ingredient_price,
            match_receipt_item,
            nutrient_price_comparison,
            meal_cost_estimate,
            food_spend_rollup,
            list_foods,
            create_food,
            update_food,
            archive_food,
            restore_food,
            create_template,
            update_template,
            delete_template,
            get_template,
            exercise_media,
            add_template_exercise,
            update_template_exercise,
            delete_template_exercise,
            add_template_set,
            update_template_set,
            delete_template_set,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    /// The payload has to be one the server's `/tasks` route accepts.
    #[test]
    fn a_new_event_is_a_task_the_server_takes() {
        let task = super::event_task("  Dentist ", 1000, Some(540), Some(600), Some("  ".into()), 3);
        let push: maia::handlers::push::TasksPush =
            serde_json::from_value(serde_json::json!({ "tasks": [task] })).unwrap();
        let t = &push.tasks[0];
        assert_eq!((t.title.as_str(), t.date, t.sort_order), ("Dentist", 1000, 3));
        assert_eq!((t.start_time_minutes, t.end_time_minutes), (Some(540), Some(600)));
        assert_eq!(t.notes, None);
        assert!(!t.carry_over);
    }

    /// Every command the frontend invokes must be registered.
    ///
    /// The two halves are separate files that only meet through strings, so
    /// nothing else catches a rename or a removal on one side. A missing command
    /// is silent at build time and at runtime: the webview rejects with
    /// "Command <name> not found" and the panel that wanted it just stops
    /// working.
    #[test]
    fn every_invoked_command_is_registered() {
        // Both halves of the frontend invoke commands: the shell warms two
        // directly, and everything else goes through the typed API layer.
        let frontend = concat!(
            include_str!("../../src/main.ts"),
            include_str!("../../src/lib/api.ts"),
        );
        let backend = include_str!("lib.rs");

        let handler_block = backend
            .split("invoke_handler")
            .nth(1)
            .and_then(|rest| rest.split("])").next())
            .expect("generate_handler! block should be present");

        let registered: Vec<&str> = handler_block
            .lines()
            .filter_map(|l| l.trim().strip_suffix(',').map(str::trim))
            // A command from a module is registered by path
            // (`settings::read_settings`) but invoked by its bare name.
            .map(|name| name.rsplit("::").next().unwrap_or(name))
            .filter(|name| {
                !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c == '_')
            })
            .collect();

        let mut invoked: Vec<String> = Vec::new();
        let mut rest = frontend;
        while let Some(start) = rest.find("invoke") {
            rest = &rest[start + "invoke".len()..];
            let bytes = rest.as_bytes();
            let mut idx = 0;
            while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            // Skip a generic argument, balancing nested angle brackets:
            // `invoke<Envelope<StatementDetail>>(...)` closes twice.
            if idx < bytes.len() && bytes[idx] == b'<' {
                let mut depth = 1usize;
                idx += 1;
                while idx < bytes.len() && depth > 0 {
                    match bytes[idx] {
                        b'<' => depth += 1,
                        b'>' => depth -= 1,
                        _ => {}
                    }
                    idx += 1;
                }
            }
            let candidate = rest[idx..].trim_start();
            if let Some(args) = candidate.strip_prefix('(') {
                if let Some(open) = args.find('"') {
                    let literal = &args[open + 1..];
                    if let Some(close) = literal.find('"') {
                        let name = &literal[..close];
                        if !name.is_empty()
                            && name.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                        {
                            invoked.push(name.to_string());
                        }
                    }
                }
            }
        }
        invoked.sort();
        invoked.dedup();

        let missing: Vec<&String> = invoked
            .iter()
            .filter(|c| !registered.contains(&c.as_str()))
            .collect();
        assert!(
            !invoked.is_empty(),
            "no commands parsed; the matcher has drifted"
        );
        assert!(
            missing.is_empty(),
            "the frontend invokes commands that are not registered: {missing:?}"
        );
    }

    /// The packaged app must load its embedded assets, not a dev server.
    ///
    /// `tauri::is_dev()` is `!cfg!(feature = "custom-protocol")`, and in dev mode
    /// the webview is pointed at build.devUrl -- http://localhost:1420 -- which
    /// nothing serves outside a `tauri dev` session. That failure is a blank
    /// window reading "Could not connect to localhost", with no error anywhere
    /// else, so it is worth a test that fails loudly instead.
    #[test]
    fn the_packaged_app_is_not_a_dev_build() {
        // The feature is declared in Cargo.toml and switched on by the Nix build;
        // this asserts the declaration survived, since a stray default-feature
        // change or a rewrite of that file is the way this silently regresses.
        let manifest = include_str!("../Cargo.toml");
        assert!(
            manifest.contains(r#"custom-protocol = ["tauri/custom-protocol"]"#),
            "the custom-protocol feature declaration is missing from Cargo.toml"
        );
        assert!(
            !manifest.contains("default = [\"custom-protocol\"]"),
            "custom-protocol must not be a default feature: `tauri dev` needs it off"
        );
    }

    /// The desktop app must not be able to write the database.
    ///
    /// That is the whole basis for routing every write through the server: it
    /// makes this process not just a convention away from writing but
    /// structurally unable to, and unable to migrate the schema even by
    /// accident. If the flags are ever loosened this fails.
    #[test]
    fn the_app_connection_cannot_write() {
        let dir = std::env::temp_dir().join(format!("maia-test-ro-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("maia.db");

        // Create the file through the server's migrator first, since the app
        // opens read-only and cannot create anything itself.
        let pool = maia::db::init_db(&path).unwrap();
        drop(pool);

        let conn = init_database(path.to_str().unwrap()).expect("read-only open should succeed");
        conn.query_row("SELECT count(*) FROM stores", [], |r| r.get::<_, i64>(0))
            .expect("reads should work");

        let write = conn.execute(
            "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('s1','S',1,1)",
            [],
        );
        assert!(
            write.is_err(),
            "the app's connection must refuse writes; got {:?}",
            write.ok()
        );
    }
    use super::*;

    /// Unique scratch directory, removed on drop.
    struct Scratch(std::path::PathBuf);
    impl Scratch {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "maia-drop-{tag}-{}-{}",
                std::process::id(),
                uuid::Uuid::new_v4().simple(),
            ));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Helper so the loop above reads as an assertion rather than a panic.
    trait UnwrapErrOrElse<T, E> {
        fn unwrap_err_or_else(self, f: impl FnOnce() -> E) -> E;
    }

    impl<T, E> UnwrapErrOrElse<T, E> for Result<T, E> {
        fn unwrap_err_or_else(self, f: impl FnOnce() -> E) -> E {
            match self {
                Ok(_) => f(),
                Err(e) => e,
            }
        }
    }

    use maia_read::sources::SourceId;

    #[test]
    fn a_dropped_file_lands_in_the_source_folder() {
        let scratch = Scratch::new("basic");
        let placed =
            place_statement_file(&scratch.0, SourceId::CreditAgricole, "export.csv", b"rows")
                .unwrap();
        assert_eq!(placed, scratch.0.join("credit_agricole").join("export.csv"));
        assert_eq!(std::fs::read(&placed).unwrap(), b"rows");
    }

    #[test]
    fn a_taken_name_is_suffixed_not_overwritten() {
        let scratch = Scratch::new("collision");
        let first =
            place_statement_file(&scratch.0, SourceId::Trading212, "export.csv", b"one").unwrap();
        let second =
            place_statement_file(&scratch.0, SourceId::Trading212, "export.csv", b"two").unwrap();
        assert_eq!(second, scratch.0.join("trading212").join("export-2.csv"));
        assert_eq!(std::fs::read(&first).unwrap(), b"one");
        assert_eq!(std::fs::read(&second).unwrap(), b"two");

        let third =
            place_statement_file(&scratch.0, SourceId::Trading212, "export.csv", b"three").unwrap();
        assert_eq!(third, scratch.0.join("trading212").join("export-3.csv"));
    }

    #[test]
    fn a_name_carrying_directories_cannot_escape_the_dump_tree() {
        // Only the final path component is written, so a picked name carrying
        // directories collapses into the source folder instead of escaping.
        let scratch = Scratch::new("traversal");
        let outside = scratch.0.join("outside.csv");
        std::fs::write(&outside, b"bait").unwrap();

        for raw in [
            "../outside.csv",
            "..\\outside.csv",
            "/some/where/outside.csv",
        ] {
            let placed = place_statement_file(&scratch.0, SourceId::Firstrade, raw, b"payload")
                .unwrap_or_else(|_| panic!("{raw:?} should have been placed inside"));
            let source_dir = scratch.0.join("firstrade");
            assert_eq!(
                placed.parent(),
                Some(source_dir.as_path()),
                "{raw:?} must stay inside the source folder (got {placed:?})"
            );
        }
        assert_eq!(
            std::fs::read(&outside).unwrap(),
            b"bait",
            "the bait file was untouched"
        );

        let placed = place_statement_file(
            &scratch.0,
            SourceId::Firstrade,
            "/some/where/orders.csv",
            b"orders",
        )
        .unwrap();
        assert_eq!(placed, scratch.0.join("firstrade").join("orders.csv"));
    }

    #[test]
    fn a_extensionless_or_dot_only_name_is_refused() {
        let scratch = Scratch::new("extension");
        for bad in ["no-extension", "", ".", "..", "   "] {
            let err = place_statement_file(&scratch.0, SourceId::Firstrade, bad, b"x")
                .unwrap_err_or_else(|| panic!("{bad:?} should have been refused"));
            assert!(!err.is_empty());
        }
        assert!(
            !scratch.0.join("firstrade").exists(),
            "every name was refused; nothing should have been written"
        );
    }

    #[test]
    fn a_file_the_server_parked_does_not_confuse_the_suffix_counter() {
        // The server writes `<name>.log` beside failed files; an existing log
        // must not make the next drop of the same name collide with it.
        let scratch = Scratch::new("log-beside");
        let dir = scratch.0.join("credit_agricole");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("export.csv.log"), "old failure").unwrap();

        let placed =
            place_statement_file(&scratch.0, SourceId::CreditAgricole, "export.csv", b"new")
                .unwrap();
        assert_eq!(placed, dir.join("export.csv"), "export.csv itself was free");
        assert_eq!(std::fs::read(&placed).unwrap(), b"new");
    }
}
