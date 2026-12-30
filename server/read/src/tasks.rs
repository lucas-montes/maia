//! Tasks, goals and tags.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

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

/// Where a new task goes in its day: after every task already there.
pub fn next_sort_order(conn: &Connection, date: i64) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM tasks WHERE date = ?1 AND deleted_at IS NULL",
        params![date],
        |r| r.get(0),
    )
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

/// The live goals, most recently updated first, each with its latest recorded
/// value and how many of its linked tasks are done.
pub fn goals(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {GOAL_COLUMNS}, \
           (SELECT e.value FROM goal_progress_entries e WHERE e.goal_id = g.id AND e.deleted_at IS NULL ORDER BY e.recorded_at DESC LIMIT 1), \
           (SELECT MAX(e.recorded_at) FROM goal_progress_entries e WHERE e.goal_id = g.id AND e.deleted_at IS NULL), \
           (SELECT count(*) FROM task_goals x JOIN tasks t ON t.id = x.task_id WHERE x.goal_id = g.id AND t.deleted_at IS NULL), \
           (SELECT count(*) FROM task_goals x JOIN tasks t ON t.id = x.task_id WHERE x.goal_id = g.id AND t.deleted_at IS NULL AND (t.done = 1 OR t.task_status = 1)), \
           (SELECT group_concat(name, char(31)) FROM (SELECT t.name FROM goal_tags x JOIN tags t ON t.id = x.tag_id WHERE x.goal_id = g.id AND t.deleted_at IS NULL ORDER BY t.sort_order, t.name)) \
         FROM goals g WHERE g.deleted_at IS NULL ORDER BY g.updated_at DESC"
    ))?;
    let rows = stmt.query_map([], |r| {
        let mut goal = goal_row(r)?;
        let object = goal.as_object_mut().expect("goal row is a JSON object");
        object.insert("latestValue".into(), json!(r.get::<_, Option<f64>>(14)?));
        object.insert("latestAt".into(), json!(r.get::<_, Option<i64>>(15)?));
        object.insert("tasks".into(), json!(r.get::<_, i64>(16)?));
        object.insert("tasksDone".into(), json!(r.get::<_, i64>(17)?));
        let tags = r.get::<_, Option<String>>(18)?.unwrap_or_default();
        object.insert(
            "tags".into(),
            json!(
                tags.split('\u{1f}')
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<_>>()
            ),
        );
        Ok(goal)
    })?;
    rows.collect()
}

const GOAL_COLUMNS: &str = "g.id, g.title, g.description, g.start_date, g.end_date, g.status, g.target_type, \
    g.target_value, g.baseline_value, g.unit, g.reminder_enabled, g.reminder_time_minutes, g.created_at, g.updated_at";

fn goal_row(r: &rusqlite::Row) -> rusqlite::Result<Value> {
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
}

/// One goal, with every recorded value (oldest first), its tasks, notes,
/// workouts and tags. None when there is no such live goal.
pub fn goal(conn: &Connection, id: &str) -> rusqlite::Result<Option<Value>> {
    let Some(mut goal) = conn
        .query_row(
            &format!("SELECT {GOAL_COLUMNS} FROM goals g WHERE g.id = ?1 AND g.deleted_at IS NULL"),
            params![id],
            goal_row,
        )
        .optional()?
    else {
        return Ok(None);
    };
    let list = |sql: &str,
                row: fn(&rusqlite::Row) -> rusqlite::Result<Value>|
     -> rusqlite::Result<Value> {
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt
            .query_map(params![id], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Value::Array(rows))
    };
    let entries = list(
        "SELECT recorded_at, value, note FROM goal_progress_entries WHERE goal_id = ?1 AND deleted_at IS NULL ORDER BY recorded_at",
        |r| {
            Ok(
                json!({ "recordedAt": r.get::<_, i64>(0)?, "value": r.get::<_, f64>(1)?, "note": r.get::<_, Option<String>>(2)? }),
            )
        },
    )?;
    let tasks = list(
        "SELECT t.id, t.title, t.date, t.due_date, t.done, t.task_status FROM task_goals x JOIN tasks t ON t.id = x.task_id \
         WHERE x.goal_id = ?1 AND t.deleted_at IS NULL ORDER BY COALESCE(t.due_date, t.date), t.sort_order",
        |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "title": r.get::<_, String>(1)?,
                "date": r.get::<_, i64>(2)?,
                "dueDate": r.get::<_, Option<i64>>(3)?,
                "done": r.get::<_, i64>(4)?,
                "taskStatus": r.get::<_, Option<i64>>(5)?,
            }))
        },
    )?;
    let notes = list(
        "SELECT n.id, n.title FROM goal_notes x JOIN notes n ON n.id = x.note_id WHERE x.goal_id = ?1 AND n.deleted_at IS NULL ORDER BY n.updated_at DESC",
        |r| Ok(json!({ "id": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)? })),
    )?;
    let workouts = list(
        "SELECT w.id, w.name, w.date FROM goal_workouts x JOIN workouts w ON w.id = x.workout_id WHERE x.goal_id = ?1 AND w.deleted_at IS NULL ORDER BY w.date DESC",
        |r| {
            Ok(
                json!({ "id": r.get::<_, String>(0)?, "name": r.get::<_, Option<String>>(1)?, "date": r.get::<_, i64>(2)? }),
            )
        },
    )?;
    let tags = list(
        "SELECT t.name FROM goal_tags x JOIN tags t ON t.id = x.tag_id WHERE x.goal_id = ?1 AND t.deleted_at IS NULL ORDER BY t.sort_order, t.name",
        |r| Ok(json!(r.get::<_, String>(0)?)),
    )?;
    let object = goal.as_object_mut().expect("goal row is a JSON object");
    object.insert("entries".into(), entries);
    object.insert("tasks".into(), tasks);
    object.insert("notes".into(), notes);
    object.insert("workouts".into(), workouts);
    object.insert("tags".into(), tags);
    Ok(Some(goal))
}

/// Every tag, in its sort order, with how many tasks, goals and notes use it.
pub fn tags(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    // Only live tasks, goals and notes count: a deleted one keeps its links.
    let mut stmt = conn.prepare(
        "SELECT t.id, t.name, t.color, t.sort_order, t.created_at, \
           (SELECT count(*) FROM task_tags x JOIN tasks o ON o.id = x.task_id WHERE x.tag_id = t.id AND o.deleted_at IS NULL), \
           (SELECT count(*) FROM goal_tags x JOIN goals o ON o.id = x.goal_id WHERE x.tag_id = t.id AND o.deleted_at IS NULL), \
           (SELECT count(*) FROM note_tags x JOIN notes o ON o.id = x.note_id WHERE x.tag_id = t.id AND o.deleted_at IS NULL) \
         FROM tags t WHERE t.deleted_at IS NULL ORDER BY t.sort_order, t.name",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "id": r.get::<_, String>(0)?,
            "name": r.get::<_, String>(1)?,
            "color": r.get::<_, Option<i64>>(2)?,
            "sortOrder": r.get::<_, i64>(3)?,
            "createdAt": r.get::<_, i64>(4)?,
            "taskCount": r.get::<_, i64>(5)?,
            "goalCount": r.get::<_, i64>(6)?,
            "noteCount": r.get::<_, i64>(7)?,
        }))
    })?;
    rows.collect()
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
        // Removed when the test ends, also when it fails.
        let dir = tempfile::Builder::new()
            .prefix("maia-test-task-")
            .tempdir()
            .unwrap();
        let path = dir.path().join("maia.db");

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
            conn.execute(
                "INSERT INTO task_tags (tag_id, task_id) VALUES ('tag1', 't1')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO goals (id, title, start_date, status, created_at, updated_at) \
                 VALUES ('g1', 'Ship it', 500, 'active', 1, 1)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO task_goals (task_id, goal_id) VALUES ('t1', 'g1')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO notes (id, title, body, updated_at, created_at) \
                 VALUES ('n1', 'Agenda', 'the list', 1, 1)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO task_notes (task_id, note_id) VALUES ('t1', 'n1')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO workouts (id, name, date, created_at, updated_at) \
                 VALUES ('w1', 'Bench press', 900, 1, 1)",
                [],
            )
            .unwrap();
        }

        let conn = crate::open_read_only(&path).expect("read-only open should succeed");
        let detail = detail(&conn, "t1")
            .unwrap()
            .expect("the task should be found");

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

    /// A goal's list row has its latest live value, its tasks done out of all
    /// and its tags; its page has every value, oldest first, and what links to
    /// it. Deleted values, tasks and goals count nowhere.
    #[test]
    fn goals_carry_their_progress_and_links() {
        // Removed when the test ends, also when it fails.
        let dir = tempfile::Builder::new()
            .prefix("maia-test-goal-")
            .tempdir()
            .unwrap();
        let path = dir.path().join("maia.db");
        let pool = maia::db::init_db(&path).unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute_batch(
                "INSERT INTO goals (id, title, start_date, status, target_type, target_value, baseline_value, unit, created_at, updated_at) \
                   VALUES ('g1', 'Bench 100', 500, 'active', 'numeric', 100, 60, 'kg', 1, 2); \
                 INSERT INTO goals (id, title, start_date, created_at, updated_at, deleted_at) VALUES ('g2', 'Gone', 500, 1, 1, 9); \
                 INSERT INTO goal_progress_entries (id, goal_id, recorded_at, value, created_at) VALUES ('e1', 'g1', 100, 70, 1); \
                 INSERT INTO goal_progress_entries (id, goal_id, recorded_at, value, note, created_at) VALUES ('e2', 'g1', 200, 80, 'easy', 1); \
                 INSERT INTO goal_progress_entries (id, goal_id, recorded_at, value, created_at, deleted_at) VALUES ('e3', 'g1', 300, 95, 1, 5); \
                 INSERT INTO tasks (id, date, title, done, sort_order, created_at, updated_at) VALUES ('t1', 1000, 'Deload', 1, 0, 1, 1); \
                 INSERT INTO tasks (id, date, title, done, sort_order, created_at, updated_at) VALUES ('t2', 2000, 'Test max', 0, 0, 1, 1); \
                 INSERT INTO tasks (id, date, title, done, sort_order, created_at, updated_at, deleted_at) VALUES ('t3', 3000, 'Old', 1, 0, 1, 1, 4); \
                 INSERT INTO task_goals (task_id, goal_id) VALUES ('t1', 'g1'), ('t2', 'g1'), ('t3', 'g1'); \
                 INSERT INTO tags (id, name, sort_order, created_at, updated_at) VALUES ('a', 'strength', 0, 1, 1), ('b', 'health', 1, 1, 1); \
                 INSERT INTO goal_tags (tag_id, goal_id) VALUES ('a', 'g1'), ('b', 'g1'); \
                 INSERT INTO notes (id, title, body, updated_at, created_at) VALUES ('n1', 'Program', '', 1, 1); \
                 INSERT INTO goal_notes (goal_id, note_id) VALUES ('g1', 'n1'); \
                 INSERT INTO workouts (id, name, date, created_at, updated_at) VALUES ('w1', 'Push', 900, 1, 1); \
                 INSERT INTO goal_workouts (goal_id, workout_id) VALUES ('g1', 'w1');",
            )
            .unwrap();
        }
        let conn = crate::open_read_only(&path).unwrap();

        let list = goals(&conn).unwrap();
        assert_eq!(list.len(), 1);
        let g = &list[0];
        assert_eq!(g["latestValue"], 80.0);
        assert_eq!(g["latestAt"], 200);
        assert_eq!(g["tasks"], 2);
        assert_eq!(g["tasksDone"], 1);
        assert_eq!(g["tags"], json!(["strength", "health"]));
        assert_eq!(g["baselineValue"], 60.0);

        let page = goal(&conn, "g1").unwrap().unwrap();
        let values: Vec<f64> = page["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["value"].as_f64().unwrap())
            .collect();
        assert_eq!(values, [70.0, 80.0]);
        assert_eq!(page["entries"][1]["note"], "easy");
        assert_eq!(page["tasks"][0]["title"], "Deload");
        assert_eq!(page["tasks"].as_array().unwrap().len(), 2);
        assert_eq!(page["notes"][0]["title"], "Program");
        assert_eq!(page["workouts"][0]["name"], "Push");
        assert_eq!(page["tags"], json!(["strength", "health"]));

        assert!(goal(&conn, "g2").unwrap().is_none());
        assert!(goal(&conn, "nope").unwrap().is_none());
    }
}
