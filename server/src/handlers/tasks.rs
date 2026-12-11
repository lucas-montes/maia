//! Editing and deleting a task from the desktop, and keeping that change when
//! the phone syncs.
//!
//! The phone pushes every task it has, then pulls. A phone that has not pulled
//! a desktop change yet therefore pushes the old row over it. So the first
//! change made here keeps the row as the phone last saw it (`task_phone_rows`),
//! and [`merge_push`] uses it to tell what the phone changed from what it
//! merely still has. Serving the new row to the phone ends that
//! ([`phone_has_pulled`]).

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::matching::{ApiError, bad, error, internal};
use super::push::TaskPush;
use crate::{db, server::AppState};

const CANCELLED: i64 = 2;
const DAY_MINUTES: i64 = 24 * 60;

/// The parts of a task the desktop can change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct TaskRow {
    title: String,
    notes: Option<String>,
    date: i64,
    due_date: Option<i64>,
    start: Option<i64>,
    end: Option<i64>,
    done: i64,
    status: Option<i64>,
}

impl TaskRow {
    /// A live or deleted task, and whether it is deleted.
    fn load(conn: &Connection, id: &str) -> rusqlite::Result<Option<(Self, bool)>> {
        conn.query_row(
            "SELECT title, notes, date, due_date, start_time_minutes, end_time_minutes, done, task_status, \
                    deleted_at IS NOT NULL FROM tasks WHERE id = ?1",
            params![id],
            |r| {
                let row = Self {
                    title: r.get(0)?,
                    notes: r.get(1)?,
                    date: r.get(2)?,
                    due_date: r.get(3)?,
                    start: r.get(4)?,
                    end: r.get(5)?,
                    done: r.get(6)?,
                    status: r.get(7)?,
                };
                Ok((row, r.get(8)?))
            },
        )
        .optional()
    }

    fn pushed(t: &TaskPush) -> Self {
        Self {
            title: t.title.clone(),
            notes: t.notes.clone(),
            date: t.date,
            due_date: t.due_date,
            start: t.start_time_minutes,
            end: t.end_time_minutes,
            done: t.done,
            status: t.task_status,
        }
    }

    /// The day the calendar shows it on.
    fn day(&self) -> i64 {
        self.due_date.unwrap_or(self.date)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskEdit {
    title: String,
    /// Local midnight of its day.
    date: i64,
    start_time_minutes: Option<i64>,
    end_time_minutes: Option<i64>,
    notes: Option<String>,
}

/// `PUT /tasks/:id`
pub async fn put_task(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(edit): Json<TaskEdit>,
) -> Result<Json<Value>, ApiError> {
    let title = edit.title.trim();
    if title.is_empty() {
        return Err(bad("a task needs a title"));
    }
    let (start, end) = (edit.start_time_minutes, edit.end_time_minutes);
    if [start, end]
        .into_iter()
        .flatten()
        .any(|m| !(0..DAY_MINUTES).contains(&m))
    {
        return Err(bad("a time is in minutes since midnight"));
    }
    if end.is_some_and(|end| start.is_none_or(|start| end <= start)) {
        return Err(bad("an end needs a start before it"));
    }

    let conn = state.db.get().map_err(internal)?;
    let tx = Transaction::new_unchecked(&conn, TransactionBehavior::Immediate).map_err(internal)?;
    let before = changeable(&tx, &id)?;
    let moved = edit.date != before.day();
    let mut after = TaskRow {
        title: title.to_string(),
        notes: edit
            .notes
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty()),
        start,
        end,
        ..before.clone()
    };
    if moved {
        after.date = edit.date;
        after.due_date = before.due_date.map(|_| edit.date);
        // The phone cancels what is left of a past day. On a new day it is on again.
        if before.status == Some(CANCELLED) {
            after.status = Some(0);
        }
    }
    if after != before {
        remember(&tx, &id, &before).map_err(internal)?;
        tx.execute(
            "UPDATE tasks SET title = ?2, notes = ?3, date = ?4, due_date = ?5, start_time_minutes = ?6, \
                    end_time_minutes = ?7, task_status = ?8, updated_at = ?9, \
                    notified_at = CASE WHEN ?10 THEN NULL ELSE notified_at END \
             WHERE id = ?1",
            params![
                id,
                after.title,
                after.notes,
                after.date,
                after.due_date,
                after.start,
                after.end,
                after.status,
                db::server_time_ms(),
                moved
            ],
        )
        .map_err(internal)?;
        tx.commit().map_err(internal)?;
    }
    Ok(Json(json!({ "id": id })))
}

/// `DELETE /tasks/:id`: a tombstone, which the phone pulls.
pub async fn delete_task(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let tx = Transaction::new_unchecked(&conn, TransactionBehavior::Immediate).map_err(internal)?;
    let before = changeable(&tx, &id)?;
    bury(&tx, &id, &before).map_err(internal)?;
    tx.commit().map_err(internal)?;
    Ok(Json(json!({ "id": id })))
}

/// The task, if the desktop may change it.
fn changeable(conn: &Connection, id: &str) -> Result<TaskRow, ApiError> {
    let row = match TaskRow::load(conn, id).map_err(internal)? {
        Some((row, false)) => row,
        _ => return Err(error(StatusCode::NOT_FOUND, "task not found")),
    };
    let (repeats, synced): (bool, bool) = conn
        .query_row(
            "SELECT recurrence IS NOT NULL OR series_id IS NOT NULL, \
                    EXISTS (SELECT 1 FROM task_events WHERE task_id = tasks.id) \
             FROM tasks WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(internal)?;
    if repeats {
        // The phone makes the occurrences, and asks which of them a change is for.
        return Err(error(
            StatusCode::CONFLICT,
            "a repeating task is changed on the phone",
        ));
    }
    if synced {
        return Err(error(
            StatusCode::CONFLICT,
            "this event is changed in the calendar it comes from",
        ));
    }
    Ok(row)
}

/// Keeps `row` as what the phone has, unless an earlier change already did.
fn remember(conn: &Connection, id: &str, row: &TaskRow) -> anyhow::Result<()> {
    let row = serde_json::to_string(row)?;
    conn.execute(
        "INSERT OR IGNORE INTO task_phone_rows (task_id, row_json) VALUES (?1, ?2)",
        params![id, row],
    )?;
    Ok(())
}

/// Deletes a task for good, on the phone too.
fn bury(conn: &Connection, id: &str, row: &TaskRow) -> anyhow::Result<()> {
    remember(conn, id, row)?;
    conn.execute(
        "UPDATE tasks SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1",
        params![id, db::server_time_ms()],
    )?;
    conn.execute("DELETE FROM task_tags WHERE task_id = ?1", params![id])?;
    Ok(())
}

/// Deletes the tasks that are events of a mail account, and lets go of it.
pub(crate) fn delete_events_of(conn: &Connection, account: &str) -> anyhow::Result<()> {
    let ids: Vec<String> = conn
        .prepare("SELECT task_id FROM task_events WHERE account_id = ?1")?
        .query_map(params![account], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for id in ids {
        if let Some((row, false)) = TaskRow::load(conn, &id)? {
            bury(conn, &id, &row)?;
        }
    }
    conn.execute(
        "DELETE FROM task_events WHERE account_id = ?1",
        params![account],
    )?;
    Ok(())
}

/// A task as the phone pushed it, with the desktop changes the phone has not
/// pulled yet put back. `None` when it was deleted here, which is final.
///
/// Where both changed the same thing the desktop wins: its change was made by
/// hand, while the phone also moves and cancels past tasks on its own.
pub(super) fn merge_push(conn: &Connection, mut t: TaskPush) -> anyhow::Result<Option<TaskPush>> {
    let seen: Option<String> = conn
        .query_row(
            "SELECT row_json FROM task_phone_rows WHERE task_id = ?1",
            params![t.id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(seen) = seen else { return Ok(Some(t)) };
    let seen: TaskRow = serde_json::from_str(&seen)?;
    let Some((ours, deleted)) = TaskRow::load(conn, &t.id)? else {
        return Ok(Some(t));
    };
    if deleted {
        return Ok(None);
    }
    // From now on this is what the phone has.
    conn.execute(
        "UPDATE task_phone_rows SET row_json = ?2 WHERE task_id = ?1",
        params![t.id, serde_json::to_string(&TaskRow::pushed(&t))?],
    )?;

    let moved = ours.day() != seen.day();
    // Cancelled for being on a day it is no longer on.
    let cancelled_too_late =
        moved && t.task_status == Some(CANCELLED) && seen.status != Some(CANCELLED);
    if ours.status != seen.status || cancelled_too_late {
        (t.done, t.task_status) = (ours.done, ours.status);
    }
    if moved {
        (t.date, t.due_date) = (ours.date, ours.due_date);
    }
    if (ours.start, ours.end) != (seen.start, seen.end) {
        (t.start_time_minutes, t.end_time_minutes) = (ours.start, ours.end);
    }
    if ours.title != seen.title {
        t.title = ours.title;
    }
    if ours.notes != seen.notes {
        t.notes = ours.notes;
    }
    Ok(Some(t))
}

/// Called with the tasks changed after `since` on their way to the phone: from
/// here on, what it pushes was made knowing the desktop's changes.
///
/// A deleted task keeps its row: the phone never brings one back, so a late
/// push of it is always a stale one.
pub(super) fn phone_has_pulled(conn: &Connection, since: i64) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM task_phone_rows WHERE task_id IN \
            (SELECT id FROM tasks WHERE deleted_at IS NULL AND (?1 <= 0 OR updated_at > ?1))",
        params![since],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Config, db::DbPool};
    use axum::extract::Query;

    const YESTERDAY: i64 = 1_000;
    const TODAY: i64 = 2_000;
    const FRIDAY: i64 = 5_000;

    struct Server(AppState);

    impl Server {
        fn new() -> Self {
            let pool: DbPool = db::init_memory().unwrap();
            Self(AppState::new(
                Config::new(":memory:".into(), "k".into()),
                pool,
            ))
        }

        /// A phone sync's first half: every task the phone has.
        async fn push(&self, task: &Value) {
            let payload = serde_json::from_value(json!({ "tasks": [task] })).unwrap();
            let _ = super::super::push::push_tasks(State(self.0.clone()), Json(payload)).await;
        }

        /// Its second half.
        async fn pull(&self) {
            let query = Query(serde_json::from_value(json!({ "since": 0 })).unwrap());
            let _ = super::super::pull::pull_tasks(State(self.0.clone()), query).await;
        }

        async fn edit(&self, edit: Value) -> Result<(), StatusCode> {
            let edit = serde_json::from_value(edit).unwrap();
            put_task(State(self.0.clone()), Path("t".into()), Json(edit))
                .await
                .map(|_| ())
                .map_err(|e| e.0)
        }

        async fn delete(&self) -> Result<(), StatusCode> {
            delete_task(State(self.0.clone()), Path("t".into()))
                .await
                .map(|_| ())
                .map_err(|e| e.0)
        }

        fn row(&self) -> (TaskRow, bool) {
            TaskRow::load(&self.0.db.get().unwrap(), "t")
                .unwrap()
                .unwrap()
        }

        fn sql(&self, sql: &str) {
            self.0.db.get().unwrap().execute_batch(sql).unwrap();
        }
    }

    fn task(date: i64) -> Value {
        json!({ "id": "t", "date": date, "title": "Dentist", "done": 0, "taskStatus": 0, "carryOver": false,
                "sortOrder": 0, "startTimeMinutes": 540, "endTimeMinutes": 600, "createdAt": 1 })
    }

    fn with(mut task: Value, changes: Value) -> Value {
        task.as_object_mut()
            .unwrap()
            .extend(changes.as_object().unwrap().clone());
        task
    }

    fn to(title: &str, date: i64) -> Value {
        json!({ "title": title, "date": date, "startTimeMinutes": 540, "endTimeMinutes": 600, "notes": null })
    }

    #[tokio::test]
    async fn a_phone_that_has_not_pulled_keeps_an_edit_however_often_it_pushes() {
        let s = Server::new();
        s.push(&task(TODAY)).await;
        s.edit(to("Dentist, bring card", FRIDAY)).await.unwrap();
        s.edit(to("Dentist, level 2", FRIDAY)).await.unwrap();
        // The second push is a sync whose pull failed.
        for _ in 0..2 {
            s.push(&task(TODAY)).await;
            let (row, _) = s.row();
            assert_eq!((row.title.as_str(), row.date), ("Dentist, level 2", FRIDAY));
        }
    }

    #[tokio::test]
    async fn what_the_phone_changed_meanwhile_is_kept_beside_the_edit() {
        let s = Server::new();
        s.push(&task(TODAY)).await;
        s.edit(to("Orthodontist", TODAY)).await.unwrap();
        let theirs = with(
            task(TODAY),
            json!({ "done": 1, "taskStatus": 1, "notes": "Bring card", "title": "Teeth" }),
        );
        for _ in 0..2 {
            s.push(&theirs).await;
            let (row, _) = s.row();
            assert_eq!(
                (row.done, row.status, row.notes.as_deref()),
                (1, Some(1), Some("Bring card"))
            );
            assert_eq!(row.title, "Orthodontist", "both changed the title");
        }
    }

    #[tokio::test]
    async fn a_phone_edit_made_after_pulling_wins() {
        let s = Server::new();
        s.push(&task(TODAY)).await;
        s.edit(to("Dentist", FRIDAY)).await.unwrap();
        s.pull().await;
        // Put back by hand, which looks just like the row before the edit.
        s.push(&task(TODAY)).await;
        assert_eq!(s.row().0.date, TODAY);

        // And the next desktop edit is guarded from what the phone has now.
        s.pull().await;
        s.edit(to("Dentist", FRIDAY)).await.unwrap();
        s.push(&task(TODAY)).await;
        assert_eq!(s.row().0.date, FRIDAY);
    }

    #[tokio::test]
    async fn an_event_moved_off_a_past_day_is_not_cancelled_with_it() {
        let s = Server::new();
        s.push(&task(YESTERDAY)).await;
        s.edit(to("Dentist", FRIDAY)).await.unwrap();
        s.push(&with(task(YESTERDAY), json!({ "taskStatus": 2 })))
            .await;
        let (row, _) = s.row();
        assert_eq!((row.date, row.status), (FRIDAY, Some(0)));

        // Nor when the phone had cancelled it before the move.
        let s = Server::new();
        s.push(&with(
            task(YESTERDAY),
            json!({ "taskStatus": 2, "dueDate": YESTERDAY }),
        ))
        .await;
        s.edit(to("Dentist", FRIDAY)).await.unwrap();
        s.push(&with(
            task(YESTERDAY),
            json!({ "taskStatus": 2, "dueDate": YESTERDAY }),
        ))
        .await;
        let (row, _) = s.row();
        assert_eq!(
            (row.date, row.due_date, row.status),
            (FRIDAY, Some(FRIDAY), Some(0))
        );
    }

    #[tokio::test]
    async fn a_deleted_task_stays_deleted() {
        let s = Server::new();
        s.push(&task(TODAY)).await;
        s.delete().await.unwrap();
        s.push(&task(TODAY)).await;
        assert!(s.row().1);
        // Even from a phone that changed it, or whose pull was lost on the way.
        s.pull().await;
        s.push(&with(task(TODAY), json!({ "taskStatus": 2 }))).await;
        assert!(s.row().1);
        assert_eq!(s.delete().await, Err(StatusCode::NOT_FOUND));
    }

    #[tokio::test]
    async fn a_phone_can_still_delete_what_was_edited_here() {
        let s = Server::new();
        s.push(&task(TODAY)).await;
        s.edit(to("Dentist", FRIDAY)).await.unwrap();
        s.push(&with(task(TODAY), json!({ "deletedAt": 9 }))).await;
        assert!(s.row().1);
    }

    #[tokio::test]
    async fn repeating_and_synced_tasks_are_refused_and_so_are_bad_times() {
        let s = Server::new();
        s.push(&task(TODAY)).await;
        let times = |start: Value, end: Value| {
            with(
                to("Dentist", TODAY),
                json!({ "startTimeMinutes": start, "endTimeMinutes": end }),
            )
        };
        for bad in [
            times(json!(600), json!(540)),
            times(json!(null), json!(540)),
            times(json!(1440), json!(null)),
            to(" ", TODAY),
        ] {
            assert_eq!(s.edit(bad).await, Err(StatusCode::BAD_REQUEST));
        }
        s.sql("UPDATE tasks SET series_id = 't'");
        assert_eq!(s.edit(to("x", TODAY)).await, Err(StatusCode::CONFLICT));
        assert_eq!(s.delete().await, Err(StatusCode::CONFLICT));
        s.sql(
            "UPDATE tasks SET series_id = NULL;
             INSERT INTO mail_accounts (id, provider, address, created_at, updated_at) VALUES ('a', 'google', 'me@example.com', 1, 1);
             INSERT INTO task_events VALUES ('t', 'a', 'e', 1);",
        );
        assert_eq!(s.edit(to("x", TODAY)).await, Err(StatusCode::CONFLICT));
        assert_eq!(s.row().0.title, "Dentist");
    }
}
