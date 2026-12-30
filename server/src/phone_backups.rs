//! The phone's backups, kept as a history: each `POST /backup` is its own
//! file under `<data dir>/backup/phone/` with a `phone_backups` row saying
//! when it came, how big it is and how many rows each table holds. The newest
//! `phone_backup_keep` (Settings › Sync, default 30) are kept; older ones lose
//! their row and their file. A backup that cannot be read is still kept,
//! with why, since the phone is what restores it. context/overview.md.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};

/// `app_settings` key of how many backups are kept.
pub const KEEP_KEY: &str = "phone_backup_keep";
pub const DEFAULT_KEEP: i64 = 30;
pub const MAX_KEEP: i64 = 365;

/// Where the single backup was kept before there was a history.
const LEGACY_FILE: &str = "fitfat-backup.json.gz";
/// The archive key the phone's preferences travel under.
const SETTINGS_KEY: &str = "_settings";

/// `<data dir>/backup`, beside the database.
pub fn backup_dir(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .unwrap_or_else(|| Path::new("/tmp"))
        .join("backup")
}

fn phone_dir(db_path: &Path) -> PathBuf {
    backup_dir(db_path).join("phone")
}

/// What a backup holds.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Rows per table.
    pub tables: BTreeMap<String, u64>,
    /// How many preferences, when it carries them.
    pub settings: Option<u64>,
    /// Why it could not be read; then `tables` is empty.
    pub error: Option<String>,
}

/// Reads a backup the way the phone does: gzip-compressed or plain JSON, an
/// object of tables (arrays of rows) and `_settings`.
pub fn summarize(bytes: &[u8]) -> Summary {
    let failed = |e: String| Summary {
        error: Some(e),
        ..Summary::default()
    };
    let json = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        if let Err(e) = flate2::read::GzDecoder::new(bytes).read_to_end(&mut out) {
            return failed(format!("Not a gzip file the phone wrote: {e}"));
        }
        out
    } else {
        bytes.to_vec()
    };
    let value: serde_json::Value = match serde_json::from_slice(&json) {
        Ok(v) => v,
        Err(e) => return failed(format!("Not JSON: {e}")),
    };
    let Some(object) = value.as_object() else {
        return failed("Not a backup: the JSON is not an object".into());
    };
    let mut summary = Summary::default();
    for (key, value) in object {
        if key == SETTINGS_KEY {
            summary.settings = value.as_object().map(|o| o.len() as u64);
        } else if let Some(rows) = value.as_array() {
            summary.tables.insert(key.clone(), rows.len() as u64);
        }
    }
    summary
}

/// How many backups are kept.
pub fn keep(conn: &Connection) -> rusqlite::Result<i64> {
    Ok(conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            [KEEP_KEY],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|v| v.parse().ok())
        .filter(|n| (1..=MAX_KEEP).contains(n))
        .unwrap_or(DEFAULT_KEEP))
}

/// Sets how many are kept; `false` when [count] is out of 1..=365.
pub fn set_keep(conn: &Connection, count: i64) -> rusqlite::Result<bool> {
    if !(1..=MAX_KEEP).contains(&count) {
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![KEEP_KEY, count.to_string()],
    )?;
    Ok(true)
}

/// A backup just stored.
#[derive(Debug)]
pub struct Stored {
    pub id: String,
    pub file: PathBuf,
    pub summary: Summary,
}

fn record(
    conn: &Connection,
    id: &str,
    received_at: i64,
    file: &Path,
    bytes: u64,
    summary: &Summary,
) -> rusqlite::Result<()> {
    let tables = summary
        .error
        .is_none()
        .then(|| serde_json::to_string(&summary.tables).expect("a map of counts serialises"));
    conn.execute(
        "INSERT INTO phone_backups (id, received_at, file, bytes, tables, settings, error)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            received_at,
            file.to_string_lossy(),
            bytes as i64,
            tables,
            summary.settings.map(|n| n as i64),
            summary.error,
        ],
    )?;
    Ok(())
}

/// Writes [bytes] as a new backup (atomically: a partial file would be served
/// as a whole one), records it and prunes past the keep count.
pub fn store(
    conn: &Connection,
    db_path: &Path,
    bytes: &[u8],
    received_at: i64,
) -> anyhow::Result<Stored> {
    let dir = phone_dir(db_path);
    std::fs::create_dir_all(&dir)?;
    let id = uuid::Uuid::now_v7().to_string();
    let file = dir.join(format!("{id}.json.gz"));
    // Same directory as the target, so the rename is atomic.
    let tmp = dir.join(format!("{id}.tmp"));
    std::fs::write(&tmp, bytes)?;
    if let Err(e) = std::fs::rename(&tmp, &file) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    let summary = summarize(bytes);
    if let Err(e) = record(conn, &id, received_at, &file, bytes.len() as u64, &summary) {
        let _ = std::fs::remove_file(&file);
        return Err(e.into());
    }
    prune(conn)?;
    Ok(Stored { id, file, summary })
}

/// Deletes the backups past the keep count, oldest first: row and file.
/// Returns how many went.
pub fn prune(conn: &Connection) -> rusqlite::Result<usize> {
    let mut stmt = conn.prepare(
        "SELECT id, file FROM phone_backups ORDER BY received_at DESC, id DESC LIMIT -1 OFFSET ?1",
    )?;
    let old: Vec<(String, String)> = stmt
        .query_map([keep(conn)?], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, file) in &old {
        conn.execute("DELETE FROM phone_backups WHERE id = ?1", [id])?;
        match std::fs::remove_file(file) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!(file, error = %e, "removing an old phone backup"),
        }
    }
    Ok(old.len())
}

/// The newest backup's file, if any is kept.
pub fn latest_file(conn: &Connection) -> rusqlite::Result<Option<PathBuf>> {
    conn.query_row(
        "SELECT file FROM phone_backups ORDER BY received_at DESC, id DESC LIMIT 1",
        [],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .map(|f| f.map(PathBuf::from))
}

/// Takes the single backup kept before there was a history into it, dated by
/// the file's time. Run at start; nothing to do once it has moved.
pub fn adopt_legacy(conn: &Connection, db_path: &Path) -> anyhow::Result<()> {
    let legacy = backup_dir(db_path).join(LEGACY_FILE);
    let bytes = match std::fs::read(&legacy) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let received_at = std::fs::metadata(&legacy)?
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as i64;
    store(conn, db_path, &bytes, received_at)?;
    std::fs::remove_file(&legacy)?;
    tracing::info!(file = %legacy.display(), "moved the phone's last backup into the history");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn gzip(json: &str) -> Vec<u8> {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(json.as_bytes()).unwrap();
        e.finish().unwrap()
    }

    /// A database and a scratch folder beside it, removed when the test ends.
    fn setup() -> (Connection, PathBuf, crate::Scratch) {
        let dir = crate::Scratch::new("phone-backups");
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&conn).unwrap();
        (conn, dir.join("maia.db"), dir)
    }

    #[test]
    fn summarizes_gzip_and_plain_json() {
        let json = r#"{"tasks":[{"id":1},{"id":2}],"tags":[],"_settings":{"a":{"bool":true}}}"#;
        let want = Summary {
            tables: BTreeMap::from([("tags".into(), 0), ("tasks".into(), 2)]),
            settings: Some(1),
            error: None,
        };
        assert_eq!(summarize(&gzip(json)), want);
        assert_eq!(summarize(json.as_bytes()), want);
        assert!(summarize(b"\x1f\x8bxx").error.is_some());
        assert!(summarize(b"[1]").error.is_some());
    }

    #[test]
    fn keeps_the_newest_and_prunes_files() {
        let (conn, db_path, _dir) = setup();
        assert!(set_keep(&conn, 2).unwrap());
        assert!(!set_keep(&conn, 0).unwrap());
        assert!(!set_keep(&conn, 366).unwrap());
        let stored: Vec<Stored> = (1..=3)
            .map(|t| store(&conn, &db_path, &gzip(r#"{"notes":[]}"#), t).unwrap())
            .collect();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM phone_backups", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 2);
        assert!(
            !stored[0].file.exists(),
            "the oldest file goes with its row"
        );
        assert!(stored[1].file.exists() && stored[2].file.exists());
        assert_eq!(latest_file(&conn).unwrap(), Some(stored[2].file.clone()));
        let leftovers = std::fs::read_dir(phone_dir(&db_path)).unwrap().count();
        assert_eq!(leftovers, 2, "no temporary file is left");
    }

    #[test]
    fn adopts_the_old_single_backup() {
        let (conn, db_path, _dir) = setup();
        std::fs::create_dir_all(backup_dir(&db_path)).unwrap();
        let legacy = backup_dir(&db_path).join(LEGACY_FILE);
        std::fs::write(&legacy, gzip(r#"{"meals":[{}]}"#)).unwrap();
        adopt_legacy(&conn, &db_path).unwrap();
        assert!(!legacy.exists());
        let (tables, at): (String, i64) = conn
            .query_row("SELECT tables, received_at FROM phone_backups", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(tables, r#"{"meals":1}"#);
        assert!(at > 0);
        adopt_legacy(&conn, &db_path).unwrap();
    }
}
