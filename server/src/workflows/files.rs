//! The watched folders as steps and seeded workflows: the watchers only
//! publish what they see (`file.appeared` in the statement folders,
//! `file.changed` in the notes folder), and these steps do the work, on
//! those events and every 15 minutes as a backstop.
//!
//! Seeded at start ([seed]) like the upkeep workflows: "Mirror notes" is on
//! only when `notes_dir` is set, which a migration cannot see.

use std::sync::Arc;

use rusqlite::Connection;
use serde_json::{Value, json};

use super::{Condition, Ctx, Outcome, Step, StepCall, StepFuture, Trigger, Workflow};
use crate::config::Config;
use crate::notes_mirror::watch as notes;
use crate::statements::watch as statements;

/// The seeded workflow that imports what lands in the statement folders.
pub const IMPORT_STATEMENTS: &str = "import-statements";
/// The seeded workflow that keeps the notes folder and the notes in step.
pub const MIRROR_NOTES: &str = "mirror-notes";

/// How often each runs without an event, catching what inotify missed.
pub const BACKSTOP_MINUTES: u32 = 15;

pub fn steps() -> Vec<Arc<dyn Step>> {
    vec![Arc::new(ImportStatementFile), Arc::new(MirrorNote)]
}

/// The two workflows, made when missing; one already there is left as it
/// is. Each reacts to its watcher's signals (only those of its folder) and
/// runs every [BACKSTOP_MINUTES], first when the server starts.
pub fn seed(conn: &Connection, config: &Config, now: i64) -> anyhow::Result<()> {
    let workflow = |id: &str, name: &str, enabled, kind: &str, folder: &str, step: &str| Workflow {
        id: id.into(),
        name: name.into(),
        enabled,
        triggers: vec![
            Trigger::Event {
                kinds: vec![kind.into()],
            },
            Trigger::Every {
                minutes: BACKSTOP_MINUTES,
            },
        ],
        conditions: vec![Condition::FieldEquals {
            field: "data.folder".into(),
            value: json!(folder),
        }],
        steps: vec![StepCall {
            step: step.into(),
            settings: json!({}),
        }],
        settings: json!({}),
        seeded: true,
    };
    let seeded = [
        workflow(
            IMPORT_STATEMENTS,
            "Import statements",
            true,
            statements::APPEARED,
            statements::FOLDER,
            "import_statement_file",
        ),
        workflow(
            MIRROR_NOTES,
            "Mirror notes",
            config.notes_dir.is_some(),
            notes::CHANGED,
            notes::FOLDER,
            "mirror_note",
        ),
    ];
    for w in seeded {
        if super::get(conn, &w.id)?.is_none() {
            super::save(conn, &w, now)?;
        }
    }
    Ok(())
}

fn no_settings() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

/// `import_statement_file`: one pass over the intake and the dump tree
/// (`statements::watch::scan_folder`): each file is read (a PDF by its
/// strategy), staged and moved, or parked in `failed/` with a log. A file
/// that fails is reported, not retried: it is already parked.
struct ImportStatementFile;

impl Step for ImportStatementFile {
    fn name(&self) -> &'static str {
        "import_statement_file"
    }

    fn title(&self) -> &'static str {
        "Import statement files"
    }

    fn description(&self) -> &'static str {
        "Files in the statement folders (and the intake) read, staged for review and moved; one that cannot be read goes to failed/"
    }

    fn settings_schema(&self) -> Value {
        no_settings()
    }

    fn run(&self, ctx: Ctx, _settings: Value) -> StepFuture {
        Box::pin(async move {
            let results = statements::scan_folder(&ctx.state).await;
            let mut staged = 0usize;
            let mut already = 0usize;
            let mut failed = Vec::new();
            for result in results {
                match result {
                    Ok(outcomes) => {
                        for o in outcomes {
                            if o.skipped_reason.is_some() {
                                already += 1;
                            } else {
                                staged += 1;
                            }
                        }
                    }
                    Err(e) => failed.push(format!("{e:#}")),
                }
            }
            let mut words = match (staged, already) {
                (0, 0) => "Nothing new in the statement folders".to_string(),
                (n, 0) => format!("{n} statement{} staged", if n == 1 { "" } else { "s" }),
                (0, k) => format!("{k} statement{} already in", if k == 1 { "" } else { "s" }),
                (n, k) => format!(
                    "{n} statement{} staged, {k} already in",
                    if n == 1 { "" } else { "s" }
                ),
            };
            if !failed.is_empty() {
                words.push_str(&format!("; {} could not be read", failed.len()));
            }
            Ok(Outcome {
                changed: staged > 0,
                summary: json!({
                    "staged": staged,
                    "alreadyIn": already,
                    "failed": failed,
                    "words": words,
                }),
            })
        })
    }
}

/// `mirror_note`: the notes folder and the notes made to agree
/// (`notes_mirror::reconcile`): an edited file is imported, a missing or
/// stale one written, an unknown one adopted, a deleted note's file removed.
struct MirrorNote;

impl Step for MirrorNote {
    fn name(&self) -> &'static str {
        "mirror_note"
    }

    fn title(&self) -> &'static str {
        "Mirror notes"
    }

    fn description(&self) -> &'static str {
        "The notes folder's Markdown files and the notes made to agree, both ways"
    }

    fn settings_schema(&self) -> Value {
        no_settings()
    }

    fn run(&self, ctx: Ctx, _settings: Value) -> StepFuture {
        Box::pin(async move {
            let Some(dir) = ctx.state.config.notes_dir.clone() else {
                return Ok(Outcome {
                    changed: false,
                    summary: json!({ "words": "No notes folder is set" }),
                });
            };
            let db = ctx.state.db.clone();
            let signatures = ctx.state.notes_signatures.clone();
            tokio::task::spawn_blocking(move || {
                let conn = db.get()?;
                crate::notes_mirror::reconcile(&conn, &dir, &signatures)
            })
            .await??;
            // `reconcile` does not say what it changed.
            Ok(Outcome {
                changed: false,
                summary: json!({ "words": "Notes folder and notes agree" }),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::server::AppState;
    use chrono::Local;

    struct TempDir(std::path::PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "maia-files-wf-{}-{tag}",
                uuid::Uuid::new_v4().simple()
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

    fn config(root: &std::path::Path) -> Config {
        let mut config = Config::default();
        let s = root.join("statements");
        config.statements.dump = s.join("dump");
        config.statements.staged = s.join("staged");
        config.statements.parsed = s.join("parsed");
        config.statements.discarded = s.join("discarded");
        config.statements.failed = s.join("failed");
        config.notes_dir = Some(root.join("notes"));
        config
    }

    async fn pass(state: &AppState, now: chrono::DateTime<Local>) -> usize {
        let started = super::super::engine::tick(state, now).unwrap();
        let n = started.len();
        for run in started {
            run.await.unwrap();
        }
        n
    }

    /// (trigger, words) of [id]'s runs, oldest first.
    fn runs(state: &AppState, id: &str) -> Vec<(String, String)> {
        let conn = state.db.get().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT trigger, summary_json, error FROM workflow_runs WHERE workflow_id = ?1
                  ORDER BY started_at, rowid",
            )
            .unwrap();
        stmt.query_map([id], |r| {
            let summary: Option<String> = r.get(1)?;
            let error: Option<String> = r.get(2)?;
            Ok((r.get(0)?, summary, error))
        })
        .unwrap()
        .map(|r| {
            let (trigger, summary, error) = r.unwrap();
            let summary: Value = serde_json::from_str(
                &summary.unwrap_or_else(|| panic!("the run failed: {error:?}")),
            )
            .unwrap();
            let words = summary["steps"][0]["summary"]["words"]
                .as_str()
                .unwrap()
                .to_string();
            (trigger, words)
        })
        .collect()
    }

    #[test]
    fn the_seeded_workflows_are_valid_and_mirror_notes_needs_a_folder() {
        let tmp = TempDir::new("seed");
        let state = AppState::new(config(&tmp.0), db::init_memory().unwrap());
        let conn = state.db.get().unwrap();
        seed(&conn, &state.config, 1).unwrap();
        let registry = super::super::Registry::builtin();
        for (id, kind) in [
            (IMPORT_STATEMENTS, statements::APPEARED),
            (MIRROR_NOTES, notes::CHANGED),
        ] {
            let w = super::super::get(&conn, id).unwrap().unwrap();
            assert!(w.enabled && w.seeded, "{id}");
            assert_eq!(w.kinds(), [kind]);
            super::super::check::workflow(&registry, &conn, &w).unwrap();
            assert!(
                crate::events::cursor(&conn, &w.consumer())
                    .unwrap()
                    .is_some(),
                "{id} follows its events from now"
            );
        }
        drop(conn);

        let mut without = Config::default();
        without.notes_dir = None;
        let state = AppState::new(without, db::init_memory().unwrap());
        let conn = state.db.get().unwrap();
        seed(&conn, &state.config, 1).unwrap();
        assert!(
            !super::super::get(&conn, MIRROR_NOTES)
                .unwrap()
                .unwrap()
                .enabled
        );
    }

    /// A statement dropped while the server was down: the watcher says it
    /// appeared when it starts, and "Import statements" stages it; a signal
    /// of the notes folder does not start it.
    #[tokio::test]
    async fn a_statement_dropped_while_the_server_was_down_is_imported_after_a_restart() {
        let tmp = TempDir::new("restart");
        let config = config(&tmp.0);
        let ca = config.statements.dump.join("credit_agricole");
        std::fs::create_dir_all(&ca).unwrap();
        std::fs::copy(
            concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/statements/ca.csv"),
            ca.join("ca.csv"),
        )
        .unwrap();
        let state = AppState::new(config, db::init_memory().unwrap());
        seed(&state.db.get().unwrap(), &state.config, 1).unwrap();
        state
            .db
            .get()
            .unwrap()
            .execute(
                "UPDATE workflows SET enabled = 0 WHERE id = ?1",
                [MIRROR_NOTES],
            )
            .unwrap();
        // The startup half of the watcher: what lies there is published.
        statements::spawn(state.clone());
        let appeared =
            crate::events::since(&state.db.get().unwrap(), 0, &[statements::APPEARED], 10).unwrap();
        assert_eq!(appeared.len(), 1);
        assert_eq!(
            appeared[0].data.as_ref().unwrap()["path"],
            ca.join("ca.csv").display().to_string()
        );

        let now = Local::now();
        assert_eq!(pass(&state, now).await, 1);
        let staged = state
            .config
            .statements
            .staged
            .join("credit_agricole/ca.csv");
        assert!(staged.exists(), "the file is staged and moved");
        assert!(!ca.join("ca.csv").exists());
        let words = runs(&state, IMPORT_STATEMENTS);
        assert_eq!(words.len(), 1);
        assert!(words[0].1.contains("staged"), "{words:?}");
        let statements: i64 = state
            .db
            .get()
            .unwrap()
            .query_row("SELECT count(*) FROM bank_statements", [], |r| r.get(0))
            .unwrap();
        assert!(statements > 0);

        // A note's change is not for this workflow; the backstop waits 15 minutes.
        crate::events::publish(
            &state.db.get().unwrap(),
            &crate::events::Event::signal(notes::CHANGED).data(json!({ "folder": "notes" })),
            db::server_time_ms(),
        )
        .unwrap();
        assert_eq!(pass(&state, now + chrono::Duration::minutes(1)).await, 0);
        assert_eq!(pass(&state, now + chrono::Duration::minutes(15)).await, 1);
        assert_eq!(
            runs(&state, IMPORT_STATEMENTS)[1],
            (
                "every".to_string(),
                "Nothing new in the statement folders".to_string()
            )
        );
    }
}
