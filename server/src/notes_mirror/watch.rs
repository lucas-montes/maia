//! Live readback for the markdown mirror.
//!
//! Shaped like `statements/watch.rs`: inotify is the trigger, not the source
//! of truth. The watcher only publishes a `file.changed` signal
//! (`data: {folder: "notes"}`) per burst of events, debounced so an editor's
//! writes collapse into one; the seeded workflow "Mirror notes" runs the
//! exact [`super::reconcile`] pass the startup scan uses (step
//! `mirror_note`) on those events and every 15 minutes, the backstop for
//! whatever inotify misses (unavailable, a queue overflow). The startup
//! reconcile itself stays in `start_server_with_shutdown`, before the
//! listener binds.
//!
//! Running the same reconcile on every trigger is also what gets rename
//! detection and self-write suppression for free: [`super::reconcile`]
//! matches files to notes by the `id` in their frontmatter, not by path, so a
//! file that disappeared from one path and reappeared at another with the
//! same id is just "found" again rather than treated as a delete followed by
//! an unknown file. [`super::SignatureMap`] is what keeps the same pass from
//! mistaking its own last export for an edit worth reimporting.

use std::time::Duration;

use inotify::{Inotify, WatchMask};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::server::AppState;

/// The signal this watcher publishes: something in the notes folder was
/// written, moved or deleted.
pub const CHANGED: &str = "file.changed";
/// The `data.folder` of this watcher's signals.
pub const FOLDER: &str = "notes";

/// Collapses a burst of inotify events (an editor's temp-write-then-rename
/// routinely fires two or three) into a single signal.
const DEBOUNCE: Duration = Duration::from_millis(400);

/// Starts the watcher. A no-op when `notes_dir` is not configured.
pub fn spawn(state: AppState) {
    let Some(notes_dir) = state.config.notes_dir.clone() else {
        return;
    };
    if let Err(error) = std::fs::create_dir_all(&notes_dir) {
        tracing::warn!(error = %error, path = %notes_dir.display(), "cannot create notes_dir");
        return;
    }
    let Some(events) = start_inotify(&notes_dir) else {
        return;
    };
    tokio::spawn(main_loop(state, events));
}

fn start_inotify(notes_dir: &std::path::Path) -> Option<UnboundedReceiver<()>> {
    let (sender, receiver) = unbounded_channel::<()>();
    let inotify = match Inotify::init() {
        Ok(inotify) => inotify,
        Err(error) => {
            tracing::warn!(error = %error, "inotify unavailable for notes mirror; relying on the 15-minute pass");
            return None;
        }
    };
    // `CLOSE_WRITE` is a finished write; `MOVED_TO`/`MOVED_FROM` cover an
    // editor's atomic save (temp file written, then renamed over the
    // original) and a manual rename; `DELETE` is what a tombstone check
    // reacts to. The exact event kind does not matter beyond "something
    // happened" — every trigger runs the same full reconcile.
    let watch = inotify.watches().add(
        notes_dir,
        WatchMask::CLOSE_WRITE | WatchMask::MOVED_TO | WatchMask::MOVED_FROM | WatchMask::DELETE,
    );
    if let Err(error) = watch {
        tracing::warn!(path = %notes_dir.display(), error = %error, "cannot watch notes_dir");
        return None;
    }

    let thread = std::thread::Builder::new()
        .name("notes-mirror-watcher".to_string())
        .spawn(move || inotify_loop(inotify, sender));
    match thread {
        Ok(_) => Some(receiver),
        Err(error) => {
            tracing::warn!(error = %error, "cannot start the notes mirror watcher thread");
            None
        }
    }
}

fn inotify_loop(mut inotify: Inotify, sender: UnboundedSender<()>) {
    let mut buffer = [0u8; 4096];
    loop {
        let events = match inotify.read_events_blocking(&mut buffer) {
            Ok(events) => events,
            Err(error) => {
                tracing::warn!(error = %error, "notes mirror watcher stopped; relying on the 15-minute pass");
                return;
            }
        };
        // One trigger per batch is enough: the receiver side debounces and
        // the next reconcile pass sees the directory's current state
        // regardless of how many individual events got here.
        if events.count() > 0 && sender.send(()).is_err() {
            return;
        }
    }
}

/// Publishes one [CHANGED] per burst of events.
async fn main_loop(state: AppState, mut events: UnboundedReceiver<()>) {
    while events.recv().await.is_some() {
        tokio::time::sleep(DEBOUNCE).await;
        while events.try_recv().is_ok() {}
        let published = state
            .db
            .get()
            .map_err(anyhow::Error::from)
            .and_then(|conn| {
                crate::events::publish(
                    &conn,
                    &crate::events::Event::signal(CHANGED)
                        .data(serde_json::json!({ "folder": FOLDER })),
                    crate::db::server_time_ms(),
                )?;
                Ok(())
            });
        if let Err(error) = published {
            tracing::warn!(error = %format!("{error:#}"), "notes mirror watcher: could not publish a change");
        }
    }
    tracing::warn!("notes mirror watcher stream closed; relying on the 15-minute pass");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::path::PathBuf;

    /// Unique scratch directory, removed when dropped.
    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "maia-notes-watch-{}-{}-{tag}",
                std::process::id(),
                uuid::Uuid::new_v4().simple(),
            ));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn state_for(notes_dir: &std::path::Path, db: crate::db::DbPool) -> AppState {
        let mut config = Config::default();
        config.notes_dir = Some(notes_dir.to_path_buf());
        AppState::new(config, db)
    }

    /// End-to-end through the live watcher and the engine: a file dropped on
    /// disk with no id is published as a change, and "Mirror notes" adopts
    /// it, without the test calling `reconcile` itself.
    ///
    /// Each poll checks a connection out of the pool and drops it again
    /// rather than holding one for the whole loop: `init_memory`'s pool is
    /// sized to exactly one connection, and holding it here would starve
    /// the engine's own `state.db.get()` for its full r2d2 checkout timeout.
    #[tokio::test]
    async fn a_dropped_file_is_adopted_by_the_running_watcher() {
        let tmp = TempDir::new("live-adopt");
        let db = crate::db::init_memory().unwrap();
        let state = state_for(&tmp.0, db);
        crate::workflows::files::seed(&state.db.get().unwrap(), &state.config, 1).unwrap();
        let count = |sql: &str| -> i64 {
            let conn = state.db.get().unwrap();
            conn.query_row(sql, [], |r| r.get(0)).unwrap()
        };
        let mirrored = "SELECT count(*) FROM workflow_runs WHERE workflow_id = 'mirror-notes'
                         AND state = 'done'";

        crate::workflows::spawn(state.clone());
        spawn(state.clone());
        // The backstop's first run, at start, before anything is dropped.
        for _ in 0..50 {
            if count(mirrored) == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(count(mirrored), 1);
        std::fs::write(
            tmp.0.join("dropped.md"),
            "---\ntitle: \"Dropped In\"\ntags: []\n---\n\nhello from the filesystem\n",
        )
        .unwrap();

        let mut found = false;
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if count("SELECT count(*) FROM notes") == 1 {
                found = true;
                break;
            }
        }
        assert!(found, "the dropped file was not adopted in time");
        assert!(count("SELECT count(*) FROM events WHERE kind = 'file.changed'") >= 1);
        assert!(
            count(
                "SELECT count(*) FROM workflow_runs WHERE workflow_id = 'mirror-notes'
                  AND trigger = 'event'"
            ) >= 1,
            "adopted by a run the change started"
        );
        // The pass's own writes settle: they do not start pass after pass.
        let runs = "SELECT count(*) FROM workflow_runs WHERE workflow_id = 'mirror-notes'";
        tokio::time::sleep(Duration::from_millis(2000)).await;
        let settled = count(runs);
        tokio::time::sleep(Duration::from_millis(2000)).await;
        assert_eq!(count(runs), settled, "a pass started another");
        let conn = state.db.get().unwrap();
        let title: String = conn
            .query_row("SELECT title FROM notes", [], |r| r.get(0))
            .unwrap();
        assert_eq!(title, "Dropped In");
    }
}
