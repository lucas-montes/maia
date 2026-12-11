//! Sending a whole folder of receipt pictures.
//!
//! The folder is picked and read here rather than in the webview: WebKitGTK's
//! file input cannot pick a directory, and the pictures need not travel
//! through it as base64. Scanning sends nothing. It says what would be sent, so
//! the user confirms first; each picture is then sent by its own call, which is
//! what lets the view count them.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use maia_read::receipts;
use serde::Serialize;
use tauri_plugin_dialog::DialogExt;

use crate::{api, database_dir, read, AppState, CommandResult};

const EXTENSIONS: [&str; 6] = ["jpg", "jpeg", "png", "webp", "heic", "heif"];

/// The server's upload ceiling (`MAX_UPLOAD_BYTES`), less room for the form.
const MAX_BYTES: u64 = 20 * 1024 * 1024 - 4096;

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderScan {
    folder: String,
    /// Pictures to send, by path.
    files: Vec<PathBuf>,
    /// How many are already a receipt, or appear twice in the folder.
    duplicates: usize,
    /// Names of pictures over the server's limit, or that cannot be read.
    unusable: Vec<String>,
}

fn is_picture(path: &Path) -> bool {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .is_some_and(|e| EXTENSIONS.contains(&e.as_str()))
}

/// Every picture under `dir`, subfolders included, in name order. Hidden
/// entries and symbolic links are left out, so a link cannot loop or lead
/// outside the folder that was picked.
fn pictures(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut entries: Vec<_> = fs::read_dir(dir)?.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            // One unreadable subfolder does not stop the rest.
            found.extend(pictures(&path).unwrap_or_default());
        } else if kind.is_file() && is_picture(&path) {
            found.push(path);
        }
    }
    Ok(found)
}

/// Sorts a folder's pictures into what to send and what not to. `known` are
/// the image files of the receipts the server already has.
fn scan(dir: &Path, known: Vec<PathBuf>) -> std::io::Result<FolderScan> {
    let mut out = FolderScan {
        folder: dir.display().to_string(),
        ..Default::default()
    };
    // Only files of the same size can be the same, so only those are read.
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for path in known {
        if let Ok(meta) = fs::metadata(&path) {
            by_size.entry(meta.len()).or_default().push(path);
        }
    }
    for path in pictures(dir)? {
        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if size == 0 || size > MAX_BYTES {
            out.unusable.push(name_of(&path));
            continue;
        }
        let same_size = by_size.entry(size).or_default();
        if !same_size.is_empty() {
            let Ok(bytes) = fs::read(&path) else {
                out.unusable.push(name_of(&path));
                continue;
            };
            if same_size
                .iter()
                .any(|other| fs::read(other).is_ok_and(|o| o == bytes))
            {
                out.duplicates += 1;
                continue;
            }
        }
        same_size.push(path.clone());
        out.files.push(path);
    }
    Ok(out)
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn failed<T: Serialize>(error: impl Into<String>) -> CommandResult<T> {
    CommandResult {
        success: false,
        data: None,
        error: Some(error.into()),
    }
}

/// Asks for a folder and says what it holds. No data when the user cancels.
#[tauri::command]
pub async fn scan_receipt_folder(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<CommandResult<FolderScan>, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Folder of receipt pictures")
            .blocking_pick_folder()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(picked) = picked else {
        return Ok(CommandResult {
            success: true,
            data: None,
            error: None,
        });
    };
    let dir = match picked.into_path() {
        Ok(dir) => dir,
        Err(e) => return Ok(failed(format!("Cannot open that folder: {e}"))),
    };
    let base = database_dir();
    let known = match read(&state, |conn| receipts::all_picture_paths(conn)) {
        CommandResult {
            data: Some(rows), ..
        } => rows
            .iter()
            .filter_map(|(remote, archived)| {
                receipts::image_file(&base, remote.as_deref(), archived.as_deref())
            })
            .collect(),
        CommandResult { error, .. } => return Ok(failed(error.unwrap_or_default())),
    };
    let scanned = tauri::async_runtime::spawn_blocking(move || scan(&dir, known))
        .await
        .map_err(|e| e.to_string())?;
    Ok(match scanned {
        Ok(found) => CommandResult {
            success: true,
            data: Some(found),
            error: None,
        },
        Err(e) => failed(format!("Cannot read that folder: {e}")),
    })
}

/// Sends one picture from a scanned folder; answers with the receipt's id.
#[tauri::command]
pub async fn upload_receipt_path(path: PathBuf) -> CommandResult<String> {
    if !is_picture(&path) {
        return failed("not a picture");
    }
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) => return failed(format!("cannot read it: {e}")),
    };
    let file = api::UploadFile {
        name: name_of(&path),
        bytes,
    };
    match api::post_multipart::<serde_json::Value>("/receipt-pictures/upload", &[], &file).await {
        Ok(response) => match response.get("id").and_then(|v| v.as_str()) {
            Some(id) => CommandResult {
                success: true,
                data: Some(id.to_string()),
                error: None,
            },
            None => failed("the server gave no receipt id"),
        },
        Err(e) => failed(e.to_message()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_sorted_into_what_to_send() {
        let root = std::env::temp_dir().join(format!("maia-folder-{}", uuid::Uuid::new_v4()));
        let dir = root.join("receipts");
        fs::create_dir_all(dir.join("2026-11")).unwrap();
        fs::create_dir_all(dir.join(".thumbs")).unwrap();
        let write = |name: &str, bytes: &[u8]| fs::write(dir.join(name), bytes).unwrap();
        write("a.jpg", b"one");
        write("a copy.jpg", b"one");
        write("b.PNG", b"two");
        write("2026-11/c.jpeg", b"three");
        write("sent.jpg", b"known");
        write("empty.jpg", b"");
        write("notes.txt", b"text");
        write(".thumbs/a.jpg", b"thumb");
        std::os::unix::fs::symlink(&dir, dir.join("loop")).unwrap();
        let stored = root.join("stored.jpeg");
        fs::write(&stored, b"known").unwrap();

        let found = scan(&dir, vec![stored, root.join("missing.jpg")]).unwrap();
        let names: Vec<String> = found.files.iter().map(|p| name_of(p)).collect();
        assert_eq!(names, ["c.jpeg", "a copy.jpg", "b.PNG"]);
        assert_eq!(found.duplicates, 2, "the copy and the one already sent");
        assert_eq!(found.unusable, ["empty.jpg"]);
        fs::remove_dir_all(&root).unwrap();
    }
}
