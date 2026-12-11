//! `GET /agenda` -- what needs attention right now.
//!
//! Waybar's whole integration is one authenticated poll of this endpoint:
//! overdue and due-today tasks, today's events and the next one, and the
//! receipts and statements waiting for the user. An event is a time-blocked
//! task (`start_time_minutes` set) on its `date`; recurring series are not
//! expanded here, only rows that exist count. Nothing here mutates state; the
//! due-task notifier in [`crate::notifier`] is the only thing that writes
//! `tasks.notified_at`.

use axum::{Json, extract::State, response::IntoResponse};
use maia_read::dashboard::{Waiting, waiting};
use rusqlite::Connection;
use serde::Serialize;

use crate::{db, server::AppState};

/// Milliseconds in a day. `due_date` / `date` are stored as local-midnight
/// epoch ms (the client's own `DateTime(y, m, d)`), so this is both the
/// width of "today" and the fallback span for a date-only deadline.
pub(crate) const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Serialize, PartialEq)]
pub struct AgendaTask {
    pub id: String,
    pub title: String,
    #[serde(rename = "dueDate")]
    pub due_date: i64,
    #[serde(rename = "dueTimeMinutes")]
    pub due_time_minutes: Option<i64>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgendaEvent {
    pub id: String,
    pub title: String,
    /// Local midnight of its day, epoch ms.
    pub date: i64,
    pub start_time_minutes: i64,
    pub end_time_minutes: Option<i64>,
}

impl AgendaEvent {
    fn start_ms(&self) -> i64 {
        self.date + self.start_time_minutes * 60_000
    }

    /// Without an end time, an event is over once it has started.
    fn end_ms(&self) -> i64 {
        self.date + self.end_time_minutes.unwrap_or(self.start_time_minutes) * 60_000
    }
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgendaResponse {
    pub overdue: Vec<AgendaTask>,
    pub due_today: Vec<AgendaTask>,
    /// Today's events that have not ended, by start.
    pub events: Vec<AgendaEvent>,
    /// The first event that has not ended, on any day; it may be in progress.
    pub next_event: Option<AgendaEvent>,
    /// The Overview's "waiting for you": receipts to check or that failed,
    /// statements to import.
    pub waiting: Waiting,
}

pub async fn get_agenda(State(state): State<AppState>) -> impl IntoResponse {
    let now_ms = db::server_time_ms();
    let conn = state.db.get().unwrap();
    Json(build_agenda(&conn, now_ms))
}

/// Instant (epoch ms) a due date is actually due at.
///
/// A date-only deadline (`due_time_minutes` unset) is due for the *whole*
/// local day it names -- it becomes overdue only once that day has fully
/// elapsed, not the instant midnight ticks over. A task due "tomorrow" with
/// no time attached should still read as due *today* at 23:59, not overdue
/// at 00:00.
pub(crate) fn due_instant_ms(due_date: i64, due_time_minutes: Option<i64>) -> i64 {
    match due_time_minutes {
        Some(minutes) => due_date + minutes * 60_000,
        None => due_date + DAY_MS - 1,
    }
}

/// Local midnight for the day `now_ms` falls in, in epoch ms.
///
/// `due_date` / `date` are anchored to local midnight on the client, so
/// "today" has to be computed in the same local timezone the server is
/// running in -- a day boundary taken in UTC would shift by the server's
/// offset and either drop late-night due tasks from "due today" too early or
/// hold onto them a day too long.
pub(crate) fn local_day_start_ms(now_ms: i64) -> i64 {
    let now = chrono::DateTime::from_timestamp_millis(now_ms).unwrap_or_default();
    let local = now.with_timezone(&chrono::Local);
    local
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|naive| naive.and_local_timezone(chrono::Local).single())
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(now_ms)
}

/// Builds the agenda for `now_ms` from `conn`. Split out from the handler so
/// tests can seed a database and call this directly without going through
/// HTTP.
pub(crate) fn build_agenda(conn: &Connection, now_ms: i64) -> AgendaResponse {
    let day_start = local_day_start_ms(now_ms);
    let day_end = day_start + DAY_MS;

    let mut overdue = Vec::new();
    let mut due_today = Vec::new();

    let mut stmt = conn
        .prepare(
            "SELECT id, title, due_date, due_time_minutes FROM tasks \
             WHERE due_date IS NOT NULL AND done = 0 AND deleted_at IS NULL",
        )
        .unwrap();
    let rows: Vec<(String, String, i64, Option<i64>)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .filter_map(|r| r.ok())
        .collect();

    for (id, title, due_date, due_time_minutes) in rows {
        let instant = due_instant_ms(due_date, due_time_minutes);
        let task = AgendaTask {
            id,
            title,
            due_date,
            due_time_minutes,
        };
        if instant < now_ms {
            overdue.push(task);
        } else if due_date >= day_start && due_date < day_end {
            due_today.push(task);
        }
    }
    overdue.sort_by_key(|t| due_instant_ms(t.due_date, t.due_time_minutes));
    due_today.sort_by_key(|t| due_instant_ms(t.due_date, t.due_time_minutes));

    let upcoming = upcoming_events(conn, now_ms);
    let events = upcoming
        .iter()
        .filter(|e| e.date >= day_start && e.date < day_end)
        .cloned()
        .collect();

    AgendaResponse {
        overdue,
        due_today,
        events,
        next_event: upcoming.into_iter().next(),
        waiting: waiting(conn),
    }
}

/// Not-done, time-blocked tasks that have not ended at `now_ms`, by start.
fn upcoming_events(conn: &Connection, now_ms: i64) -> Vec<AgendaEvent> {
    let mut stmt = conn
        .prepare(
            "SELECT id, title, date, start_time_minutes, end_time_minutes FROM tasks \
             WHERE start_time_minutes IS NOT NULL AND done = 0 AND deleted_at IS NULL",
        )
        .unwrap();
    let mut events: Vec<AgendaEvent> = stmt
        .query_map([], |r| {
            Ok(AgendaEvent {
                id: r.get(0)?,
                title: r.get(1)?,
                date: r.get(2)?,
                start_time_minutes: r.get(3)?,
                end_time_minutes: r.get(4)?,
            })
        })
        .unwrap()
        .filter_map(|r| r.ok())
        .filter(|e| e.end_ms() >= now_ms)
        .collect();
    events.sort_by_key(AgendaEvent::start_ms);
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    fn conn_with_tasks() -> r2d2::PooledConnection<r2d2_sqlite::SqliteConnectionManager> {
        let pool = crate::db::init_memory().unwrap();
        pool.get().unwrap()
    }

    fn insert_task(
        conn: &Connection,
        id: &str,
        title: &str,
        due_date: Option<i64>,
        due_time_minutes: Option<i64>,
        date: i64,
        start_time_minutes: Option<i64>,
        done: i64,
    ) {
        conn.execute(
            "INSERT INTO tasks (id, date, title, done, carry_over, sort_order, due_date, due_time_minutes, start_time_minutes, created_at) \
             VALUES (?1, ?2, ?3, ?4, 1, 0, ?5, ?6, ?7, 0)",
            params![id, date, title, done, due_date, due_time_minutes, start_time_minutes],
        )
        .unwrap();
    }

    #[test]
    fn overdue_and_due_today_are_split_correctly() {
        let conn = conn_with_tasks();
        let today_start = local_day_start_ms(1_800_000_000_000); // fixed instant, any timezone
        let now_ms = today_start + 12 * 60 * 60 * 1000; // noon today

        // Overdue: due yesterday at noon.
        insert_task(
            &conn,
            "overdue-1",
            "Pay rent",
            Some(today_start - DAY_MS),
            Some(12 * 60),
            today_start - DAY_MS,
            None,
            0,
        );
        // Overdue: due today, but at 6am -- already passed relative to noon.
        insert_task(
            &conn,
            "overdue-2",
            "Standup",
            Some(today_start),
            Some(6 * 60),
            today_start,
            None,
            0,
        );
        // Due today: later today (11pm), not yet passed.
        insert_task(
            &conn,
            "today-1",
            "Ship the report",
            Some(today_start),
            Some(23 * 60),
            today_start,
            None,
            0,
        );
        // Due today: date-only deadline (no time attached) -- due for the
        // whole day, so not overdue even though "today" started 12h ago.
        insert_task(
            &conn,
            "today-2",
            "Water the plants",
            Some(today_start),
            None,
            today_start,
            None,
            0,
        );
        // Due tomorrow: must not appear anywhere.
        insert_task(
            &conn,
            "future-1",
            "Renew passport",
            Some(today_start + DAY_MS),
            Some(9 * 60),
            today_start + DAY_MS,
            None,
            0,
        );
        // Done tasks never appear even if overdue.
        insert_task(
            &conn,
            "done-1",
            "Already finished",
            Some(today_start - DAY_MS),
            Some(9 * 60),
            today_start - DAY_MS,
            None,
            1,
        );

        let agenda = build_agenda(&conn, now_ms);

        let overdue_ids: Vec<&str> = agenda.overdue.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(overdue_ids, vec!["overdue-1", "overdue-2"]);

        let today_ids: Vec<&str> = agenda.due_today.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(today_ids, vec!["today-1", "today-2"]);
    }

    #[test]
    fn empty_lists_are_returned_rather_than_an_error_when_nothing_is_due() {
        let conn = conn_with_tasks();
        let agenda = build_agenda(&conn, 1_800_000_000_000);
        assert!(agenda.overdue.is_empty());
        assert!(agenda.due_today.is_empty());
        assert!(agenda.events.is_empty());
        assert!(agenda.next_event.is_none());
        assert_eq!(agenda.waiting, Waiting::default());
    }

    fn insert_event(
        conn: &Connection,
        id: &str,
        date: i64,
        start: i64,
        end: Option<i64>,
        done: i64,
    ) {
        insert_task(conn, id, id, None, None, date, Some(start), done);
        conn.execute(
            "UPDATE tasks SET end_time_minutes = ?2 WHERE id = ?1",
            params![id, end],
        )
        .unwrap();
    }

    #[test]
    fn events_are_todays_not_ended_and_next_event_may_be_in_progress() {
        let conn = conn_with_tasks();
        let today_start = local_day_start_ms(1_800_000_000_000);
        let now_ms = today_start + 13 * 60 * 60 * 1000; // 13:00

        // Ended: 9:00-10:00, and 12:00 with no end (over once started).
        insert_event(&conn, "ended", today_start, 9 * 60, Some(10 * 60), 0);
        insert_event(&conn, "no-end", today_start, 12 * 60, None, 0);
        // In progress: 12:30-14:00.
        insert_event(&conn, "now", today_start, 12 * 60 + 30, Some(14 * 60), 0);
        // Later today, inserted out of order.
        insert_event(&conn, "evening", today_start, 20 * 60, None, 0);
        insert_event(&conn, "afternoon", today_start, 15 * 60, Some(16 * 60), 0);
        // Done, and tomorrow.
        insert_event(&conn, "done", today_start, 14 * 60, None, 1);
        insert_event(&conn, "tomorrow", today_start + DAY_MS, 9 * 60, None, 0);

        let agenda = build_agenda(&conn, now_ms);
        let ids: Vec<&str> = agenda.events.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["now", "afternoon", "evening"]);
        assert_eq!(agenda.next_event.unwrap().id, "now");

        // Once today's are over, the next event is tomorrow's.
        let agenda = build_agenda(&conn, today_start + 21 * 60 * 60 * 1000);
        assert!(agenda.events.is_empty());
        assert_eq!(agenda.next_event.unwrap().id, "tomorrow");
    }
}
