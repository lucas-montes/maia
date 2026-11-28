//! Tasks, goals and tags.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

/// The live tasks, most recently updated first.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, date, title, done, task_status, carry_over, sort_order, due_date, notes, created_at, updated_at \
         FROM tasks WHERE deleted_at IS NULL ORDER BY updated_at DESC LIMIT 500",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "date": r.get::<_, i64>(1)?,
                "title": r.get::<_, String>(2)?,
                "done": r.get::<_, i64>(3)?,
                "taskStatus": r.get::<_, Option<i64>>(4)?,
                "carryOver": r.get::<_, i64>(5)? != 0,
                "sortOrder": r.get::<_, i64>(6)?,
                "dueDate": r.get::<_, Option<i64>>(7)?,
                "notes": r.get::<_, Option<String>>(8)?,
                "createdAt": r.get::<_, i64>(9)?,
                "updatedAt": r.get::<_, i64>(10)?,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// Tasks for a calendar: every task whose own day (`due_date` if set, else
/// `date`) falls within `[start, end]` (epoch ms, inclusive), plus *every*
/// recurring anchor regardless of its own date — the caller expands those, and
/// an anchor created long before `start` can still recur into the range.
pub fn in_range(conn: &Connection, start: i64, end: i64) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, date, title, done, task_status, due_date, due_time_minutes, start_time_minutes, end_time_minutes, notes, recurrence, series_id, created_at, updated_at \
         FROM tasks \
         WHERE deleted_at IS NULL \
           AND (recurrence IS NOT NULL OR COALESCE(due_date, date) BETWEEN ?1 AND ?2) \
         ORDER BY COALESCE(due_date, date) ASC",
    )?;
    let rows = stmt
        .query_map(params![start, end], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "date": r.get::<_, i64>(1)?,
                "title": r.get::<_, String>(2)?,
                "done": r.get::<_, i64>(3)?,
                "taskStatus": r.get::<_, Option<i64>>(4)?,
                "dueDate": r.get::<_, Option<i64>>(5)?,
                "dueTimeMinutes": r.get::<_, Option<i64>>(6)?,
                "startTimeMinutes": r.get::<_, Option<i64>>(7)?,
                "endTimeMinutes": r.get::<_, Option<i64>>(8)?,
                "notes": r.get::<_, Option<String>>(9)?,
                "recurrence": r.get::<_, Option<String>>(10)?,
                "seriesId": r.get::<_, Option<String>>(11)?,
                "createdAt": r.get::<_, i64>(12)?,
                "updatedAt": r.get::<_, i64>(13)?,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// One task, with everything the database knows about it.
///
/// On top of the `tasks` row this returns the task's tags, the goals and
/// notes linked to it, the names of the workout (or workout template) it
/// points at, and the sibling rows of a repeating series — a recurring task
/// is stored as one anchor row plus the occurrences already materialized
/// under the same `series_id`.
pub fn detail(conn: &Connection, id: &str) -> rusqlite::Result<Option<Value>> {
    // The workout and template names come along for the ride: a task points at
    // them by id only, and the id alone tells the reader nothing.
    let task: Option<Value> = conn
        .query_row(
            "SELECT t.id, t.date, t.title, t.done, t.task_status, t.carry_over, t.sort_order, \
             t.due_date, t.due_time_minutes, t.start_time_minutes, t.end_time_minutes, t.notes, \
             t.workout_id, t.workout_template_id, t.recurrence, t.series_id, t.created_at, t.updated_at, \
             w.name, wt.name \
             FROM tasks t \
             LEFT JOIN workouts w ON w.id = t.workout_id AND w.deleted_at IS NULL \
             LEFT JOIN workout_templates wt ON wt.id = t.workout_template_id AND wt.deleted_at IS NULL \
             WHERE t.id = ?1 AND t.deleted_at IS NULL",
            params![id],
            |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "date": r.get::<_, i64>(1)?,
                    "title": r.get::<_, String>(2)?,
                    "done": r.get::<_, i64>(3)?,
                    "taskStatus": r.get::<_, Option<i64>>(4)?,
                    "carryOver": r.get::<_, i64>(5)? != 0,
                    "sortOrder": r.get::<_, i64>(6)?,
                    "dueDate": r.get::<_, Option<i64>>(7)?,
                    "dueTimeMinutes": r.get::<_, Option<i64>>(8)?,
                    "startTimeMinutes": r.get::<_, Option<i64>>(9)?,
                    "endTimeMinutes": r.get::<_, Option<i64>>(10)?,
                    "notes": r.get::<_, Option<String>>(11)?,
                    "workoutId": r.get::<_, Option<String>>(12)?,
                    "workoutTemplateId": r.get::<_, Option<String>>(13)?,
                    "recurrence": r.get::<_, Option<String>>(14)?,
                    "seriesId": r.get::<_, Option<String>>(15)?,
                    "createdAt": r.get::<_, i64>(16)?,
                    "updatedAt": r.get::<_, i64>(17)?,
                    "workoutName": r.get::<_, Option<String>>(18)?,
                    "workoutTemplateName": r.get::<_, Option<String>>(19)?,
                }))
            },
        )
        .optional()?;
    let Some(mut task) = task else {
        return Ok(None);
    };

    let mut stmt = conn.prepare(
        "SELECT t.id, t.name, t.color FROM task_tags tt \
         JOIN tags t ON t.id = tt.tag_id \
         WHERE tt.task_id = ?1 AND t.deleted_at IS NULL \
         ORDER BY t.sort_order, t.name",
    )?;
    let tags: Vec<Value> = stmt
        .query_map(params![id], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "color": r.get::<_, Option<i64>>(2)?,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect();

    let mut stmt = conn.prepare(
        "SELECT g.id, g.title, g.status FROM task_goals tg \
         JOIN goals g ON g.id = tg.goal_id \
         WHERE tg.task_id = ?1 AND g.deleted_at IS NULL \
         ORDER BY g.start_date",
    )?;
    let goals: Vec<Value> = stmt
        .query_map(params![id], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "title": r.get::<_, String>(1)?,
                "status": r.get::<_, Option<String>>(2)?,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect();

    let mut stmt = conn.prepare(
        "SELECT n.id, n.title FROM task_notes tn \
         JOIN notes n ON n.id = tn.note_id \
         WHERE tn.task_id = ?1 AND n.deleted_at IS NULL \
         ORDER BY n.updated_at DESC",
    )?;
    let linked_notes: Vec<Value> = stmt
        .query_map(params![id], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "title": r.get::<_, String>(1)?,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect();

    // The anchor of a series carries `series_id == its own id`; the
    // occurrences materialized from it share that id. An anchor written
    // before the column was populated has a null `series_id`, so it is
    // matched by its own id instead.
    let series_key = task
        .get("seriesId")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| id.to_string());
    let mut stmt = conn.prepare(
        "SELECT id, date, done, task_status FROM tasks \
         WHERE deleted_at IS NULL AND (series_id = ?1 OR (series_id IS NULL AND id = ?1)) \
         ORDER BY date",
    )?;
    let series: Vec<Value> = stmt
        .query_map(params![series_key], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "date": r.get::<_, i64>(1)?,
                "done": r.get::<_, i64>(2)?,
                "taskStatus": r.get::<_, Option<i64>>(3)?,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect();

    let object = task.as_object_mut().expect("task row is a JSON object");
    object.insert("tags".into(), Value::Array(tags));
    object.insert("linkedGoals".into(), Value::Array(goals));
    object.insert("linkedNotes".into(), Value::Array(linked_notes));
    object.insert("series".into(), Value::Array(series));
    Ok(Some(task))
}

/// The live goals, most recently updated first.
pub fn goals(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, title, description, start_date, end_date, status, target_type, target_value, baseline_value, unit, \
         reminder_enabled, reminder_time_minutes, created_at, updated_at \
         FROM goals WHERE deleted_at IS NULL ORDER BY updated_at DESC LIMIT 500",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "title": r.get::<_, String>(1)?,
                "description": r.get::<_, Option<String>>(2)?,
                "startDate": r.get::<_, i64>(3)?,
                "endDate": r.get::<_, Option<i64>>(4)?,
                "status": r.get::<_, String>(5)?,
                "targetType": r.get::<_, String>(6)?,
                "targetValue": r.get::<_, Option<f64>>(7)?,
                "baselineValue": r.get::<_, Option<f64>>(8)?,
                "unit": r.get::<_, Option<String>>(9)?,
                "reminderEnabled": r.get::<_, i64>(10)? != 0,
                "reminderTimeMinutes": r.get::<_, i64>(11)?,
                "createdAt": r.get::<_, i64>(12)?,
                "updatedAt": r.get::<_, i64>(13)?,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// Every tag, in its sort order, with how many tasks, goals and notes use it.
pub fn tags(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare("SELECT id, name, color, sort_order, created_at FROM tags ORDER BY sort_order")?;
    let rows: Vec<(String, String, Option<i64>, i64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .filter_map(|r| r.ok())
        .collect();
    let count = |table: &str, id: &str| -> i64 {
        conn.query_row(&format!("SELECT count(*) FROM {table} WHERE tag_id=?1"), [id], |r| r.get(0))
            .unwrap_or(0)
    };
    Ok(rows
        .into_iter()
        .map(|(id, name, color, order)| {
            json!({
                "id": id,
                "name": name,
                "color": color,
                "sortOrder": order,
                "taskCount": count("task_tags", &id),
                "goalCount": count("goal_tags", &id),
                "noteCount": count("note_tags", &id),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The task detail must carry everything the detail page shows.
    ///
    /// The page renders the row, the tags, the linked goals and notes, the
    /// linked workout's name and the occurrences of a repeating series — a
    /// join that silently dropping one of them would leave a blank section
    /// in the app with nothing to explain it.
    #[test]
    fn detail_carries_the_row_and_everything_linked_to_it() {
        let dir = std::env::temp_dir().join(format!("maia-test-task-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("maia.db");

        let pool = maia::db::init_db(&path).unwrap();
        {
            let conn = pool.get().unwrap();
            // The anchor of a recurring series, plus one occurrence already
            // materialized under the same series id.
            conn.execute(
                "INSERT INTO tasks (id, date, title, done, task_status, carry_over, sort_order, \
                 due_date, due_time_minutes, start_time_minutes, end_time_minutes, notes, \
                 workout_id, recurrence, series_id, created_at, updated_at) \
                 VALUES ('t1', 1000, 'Standup', 0, 0, 1, 3, 2000, 600, 540, 630, 'Bring the numbers', \
                 'w1', '{\"type\":\"daily\"}', 't1', 10, 11)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO tasks (id, date, title, done, task_status, carry_over, sort_order, \
                 series_id, created_at, updated_at) \
                 VALUES ('t2', 2000, 'Standup', 1, 1, 1, 3, 't1', 12, 13)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO tags (id, name, sort_order, created_at, updated_at) \
                 VALUES ('tag1', 'work', 0, 1, 1)",
                [],
            )
            .unwrap();
            conn.execute("INSERT INTO task_tags (tag_id, task_id) VALUES ('tag1', 't1')", [])
                .unwrap();
            conn.execute(
                "INSERT INTO goals (id, title, start_date, status, created_at, updated_at) \
                 VALUES ('g1', 'Ship it', 500, 'active', 1, 1)",
                [],
            )
            .unwrap();
            conn.execute("INSERT INTO task_goals (task_id, goal_id) VALUES ('t1', 'g1')", [])
                .unwrap();
            conn.execute(
                "INSERT INTO notes (id, title, body, updated_at, created_at) \
                 VALUES ('n1', 'Agenda', 'the list', 1, 1)",
                [],
            )
            .unwrap();
            conn.execute("INSERT INTO task_notes (task_id, note_id) VALUES ('t1', 'n1')", [])
                .unwrap();
            conn.execute(
                "INSERT INTO workouts (id, name, date, created_at, updated_at) \
                 VALUES ('w1', 'Bench press', 900, 1, 1)",
                [],
            )
            .unwrap();
        }

        let conn = crate::open_read_only(&path).expect("read-only open should succeed");
        let detail = detail(&conn, "t1").unwrap().expect("the task should be found");

        assert_eq!(detail["title"], "Standup");
        assert_eq!(detail["notes"], "Bring the numbers");
        assert_eq!(detail["startTimeMinutes"], 540);
        assert_eq!(detail["endTimeMinutes"], 630);
        assert_eq!(detail["dueTimeMinutes"], 600);
        assert_eq!(detail["taskStatus"], 0);
        assert_eq!(detail["workoutName"], "Bench press");
        assert_eq!(detail["tags"][0]["name"], "work");
        assert_eq!(detail["linkedGoals"][0]["title"], "Ship it");
        assert_eq!(detail["linkedNotes"][0]["title"], "Agenda");

        // The anchor and the materialized occurrence share the series.
        let series = detail["series"].as_array().unwrap();
        assert_eq!(series.len(), 2);
        assert_eq!(series[0]["id"], "t1");
        assert_eq!(series[1]["id"], "t2");

        // A task that is not there is not a task.
        assert!(super::detail(&conn, "nope").unwrap().is_none());
    }
}
