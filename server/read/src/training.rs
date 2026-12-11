//! The desktop's Workouts and Templates pages: every workout with what was
//! done in it, and every template with how it has been used.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::exercises::DoneSet;
use crate::overview::{done_workouts, energy, latest_weight};

/// One workout in the list.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkoutRow {
    pub id: String,
    pub name: String,
    pub date: i64,
    pub template_id: Option<String>,
    /// The template's name, while it is not deleted.
    pub template_name: Option<String>,
    pub started_at: Option<i64>,
    pub completed_at: Option<i64>,
    pub exercises: u32,
    /// Planned, and done: a set is done once it has an actual count, time or distance.
    pub sets: u32,
    pub sets_done: u32,
    /// Reps × kg of the done sets.
    pub volume_kg: f64,
    /// Of the done cardio sets.
    pub meters: f64,
    pub cardio_minutes: f64,
    /// The phone's estimate; `None` when part of it can't be estimated (an
    /// exercise without a MET, no time, no body weight) or nothing was done.
    pub kcal: Option<f64>,
}

/// Every live workout, newest first.
pub fn workouts(conn: &Connection) -> rusqlite::Result<Vec<WorkoutRow>> {
    let done = done_workouts(conn, i64::MIN, None)?;
    let weight = latest_weight(conn);
    let mut stmt = conn.prepare(
        "SELECT w.id, w.name, w.date, w.template_id, t.name, w.started_at, w.completed_at, \
                (SELECT COUNT(*) FROM workout_exercises we WHERE we.workout_id = w.id AND we.deleted_at IS NULL), \
                (SELECT COUNT(*) FROM exercise_sets s JOIN workout_exercises we ON we.id = s.workout_exercise_id \
                  WHERE we.workout_id = w.id AND we.deleted_at IS NULL AND s.deleted_at IS NULL) \
         FROM workouts w LEFT JOIN workout_templates t ON t.id = w.template_id AND t.deleted_at IS NULL \
         WHERE w.deleted_at IS NULL ORDER BY w.date DESC, w.id",
    )?;
    let rows = stmt.query_map([], |r| {
        let id: String = r.get(0)?;
        let mut row = WorkoutRow {
            name: r.get(1)?,
            date: r.get(2)?,
            template_id: r.get(3)?,
            template_name: r.get(4)?,
            started_at: r.get(5)?,
            completed_at: r.get(6)?,
            exercises: r.get(7)?,
            sets: r.get(8)?,
            sets_done: 0,
            volume_kg: 0.0,
            meters: 0.0,
            cardio_minutes: 0.0,
            kcal: None,
            id,
        };
        if let Some(w) = done.get(&row.id) {
            let (kcal, partial) = energy(w, weight);
            row.sets_done = w.blocks.iter().map(|b| b.sets).sum();
            row.volume_kg = w.volume_kg;
            row.meters = w.meters;
            row.cardio_minutes = w
                .blocks
                .iter()
                .filter(|b| b.cardio)
                .map(|b| b.minutes)
                .sum();
            row.kcal = (!partial).then_some(kcal);
        }
        Ok(row)
    })?;
    rows.collect()
}

/// What one workout burned, as in its list row.
pub fn workout_kcal(conn: &Connection, id: &str) -> rusqlite::Result<Option<f64>> {
    let done = done_workouts(conn, i64::MIN, Some(id))?;
    Ok(done
        .get(id)
        .and_then(|w| match energy(w, latest_weight(conn)) {
            (kcal, false) => Some(kcal),
            _ => None,
        }))
}

/// A live template's name.
pub fn template_name(conn: &Connection, id: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT name FROM workout_templates WHERE id = ?1 AND deleted_at IS NULL",
        [id],
        |r| r.get(0),
    )
    .optional()
}

/// One template in the list.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateRow {
    pub id: String,
    pub name: String,
    pub notes: Option<String>,
    /// The rule as stored: JSON, read by `recurrence.ts`.
    pub recurrence: Option<String>,
    /// Exercise names, in order.
    pub exercises: Vec<String>,
    pub sets: u32,
    /// The newest workout made from it.
    pub last_done: Option<i64>,
    /// Workouts made from it since `since`.
    pub done_since: u32,
}

/// Every live template, by name; `since` is where `done_since` starts counting.
pub fn templates(conn: &Connection, since: i64) -> rusqlite::Result<Vec<TemplateRow>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.name, t.notes, t.recurrence, \
                (SELECT MAX(w.date) FROM workouts w WHERE w.template_id = t.id AND w.deleted_at IS NULL), \
                (SELECT COUNT(*) FROM workouts w WHERE w.template_id = t.id AND w.deleted_at IS NULL AND w.date >= ?1) \
         FROM workout_templates t WHERE t.deleted_at IS NULL ORDER BY t.name COLLATE NOCASE, t.id",
    )?;
    let mut rows = stmt
        .query_map([since], |r| {
            Ok(TemplateRow {
                id: r.get(0)?,
                name: r.get(1)?,
                notes: r.get(2)?,
                recurrence: r.get(3)?,
                exercises: Vec::new(),
                sets: 0,
                last_done: r.get(4)?,
                done_since: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut parts = conn.prepare(
        "SELECT e.name, (SELECT COUNT(*) FROM workout_template_sets s WHERE s.template_exercise_id = te.id AND s.deleted_at IS NULL) \
         FROM workout_template_exercises te JOIN exercises e ON e.id = te.exercise_id \
         WHERE te.template_id = ?1 AND te.deleted_at IS NULL ORDER BY te.sort_order, te.id",
    )?;
    for row in &mut rows {
        for part in parts.query_map([&row.id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?))
        })? {
            let (name, sets) = part?;
            row.exercises.push(name);
            row.sets += sets;
        }
    }
    Ok(rows)
}

/// The latest time an exercise was done, for a template's "Last time".
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LastTime {
    pub workout_id: String,
    pub date: i64,
    pub sets: Vec<DoneSet>,
}

/// For each exercise, its done sets in the newest workout that has any.
pub fn last_times(
    conn: &Connection,
    exercise_ids: &[String],
) -> rusqlite::Result<HashMap<String, LastTime>> {
    let mut stmt = conn.prepare(
        "SELECT w.id, w.date, s.actual_reps, s.actual_weight_kg, s.actual_duration_minutes, s.actual_distance_meters \
         FROM exercise_sets s JOIN workout_exercises we ON we.id = s.workout_exercise_id JOIN workouts w ON w.id = we.workout_id \
         WHERE we.exercise_id = ?1 AND s.deleted_at IS NULL AND we.deleted_at IS NULL AND w.deleted_at IS NULL \
           AND w.id = (SELECT w2.id FROM exercise_sets s2 JOIN workout_exercises we2 ON we2.id = s2.workout_exercise_id \
                       JOIN workouts w2 ON w2.id = we2.workout_id \
                       WHERE we2.exercise_id = ?1 AND s2.deleted_at IS NULL AND we2.deleted_at IS NULL AND w2.deleted_at IS NULL \
                         AND (s2.actual_reps IS NOT NULL OR s2.actual_duration_minutes IS NOT NULL OR s2.actual_distance_meters IS NOT NULL) \
                       ORDER BY w2.date DESC, w2.id LIMIT 1) \
           AND (s.actual_reps IS NOT NULL OR s.actual_duration_minutes IS NOT NULL OR s.actual_distance_meters IS NOT NULL) \
         ORDER BY we.sort_order, s.set_number",
    )?;
    let mut found = HashMap::new();
    for id in exercise_ids {
        let mut last: Option<LastTime> = None;
        for r in stmt.query_map(params![id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                DoneSet {
                    reps: r.get(2)?,
                    weight_kg: r.get(3)?,
                    minutes: r.get(4)?,
                    meters: r.get(5)?,
                },
            ))
        })? {
            let (workout_id, date, set) = r?;
            last.get_or_insert_with(|| LastTime {
                workout_id,
                date,
                sets: Vec::new(),
            })
            .sets
            .push(set);
        }
        if let Some(last) = last {
            found.insert(id.clone(), last);
        }
    }
    Ok(found)
}

/// Every live weigh-in, newest first.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BodyMetric {
    pub id: String,
    pub date: i64,
    pub weight_kg: Option<f64>,
    pub height_cm: Option<f64>,
}

pub fn body_metrics(conn: &Connection) -> rusqlite::Result<Vec<BodyMetric>> {
    let mut stmt = conn.prepare(
        "SELECT id, date, weight_kg, height_cm FROM body_metrics WHERE deleted_at IS NULL ORDER BY date DESC, id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(BodyMetric {
            id: r.get(0)?,
            date: r.get(1)?,
            weight_kg: r.get(2)?,
            height_cm: r.get(3)?,
        })
    })?;
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seeded(sql: &str) -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE exercises (id TEXT PRIMARY KEY, name TEXT, exercise_type TEXT, met REAL, deleted_at INTEGER);
             CREATE TABLE workout_templates (id TEXT PRIMARY KEY, name TEXT, notes TEXT, recurrence TEXT, deleted_at INTEGER);
             CREATE TABLE workout_template_exercises (id TEXT PRIMARY KEY, template_id TEXT, exercise_id TEXT, sort_order INTEGER, deleted_at INTEGER);
             CREATE TABLE workout_template_sets (id TEXT PRIMARY KEY, template_exercise_id TEXT, deleted_at INTEGER);
             CREATE TABLE workouts (id TEXT PRIMARY KEY, name TEXT, date INTEGER, template_id TEXT, started_at INTEGER, completed_at INTEGER, deleted_at INTEGER);
             CREATE TABLE workout_exercises (id TEXT PRIMARY KEY, workout_id TEXT, exercise_id TEXT, sort_order INTEGER, deleted_at INTEGER);
             CREATE TABLE exercise_sets (id TEXT PRIMARY KEY, workout_exercise_id TEXT, set_number INTEGER, actual_reps INTEGER, actual_weight_kg REAL,
                 actual_duration_minutes REAL, actual_distance_meters REAL, deleted_at INTEGER);
             CREATE TABLE body_metrics (id TEXT PRIMARY KEY, date INTEGER, weight_kg REAL, height_cm REAL, deleted_at INTEGER);",
        )
        .unwrap();
        conn.execute_batch(sql).unwrap();
        conn
    }

    fn gym() -> Connection {
        seeded(
            "INSERT INTO exercises VALUES ('bench', 'Bench', 'weightlifting', 4.0, NULL), ('curl', 'Curl', 'weightlifting', NULL, NULL), ('run', 'Run', 'cardio', 10.0, NULL);
             INSERT INTO body_metrics VALUES ('old', 1, 90, 180, NULL), ('new', 2, 80, NULL, NULL), ('gone', 3, 70, NULL, 5);
             INSERT INTO workout_templates VALUES ('push', 'Push', NULL, '{\"type\":\"weekly\",\"weekdays\":[1]}', NULL), ('old', 'Old', NULL, NULL, 9);
             INSERT INTO workout_template_exercises VALUES ('tb', 'push', 'bench', 0, NULL), ('tc', 'push', 'curl', 1, NULL), ('tx', 'push', 'run', 2, 9);
             INSERT INTO workout_template_sets VALUES ('s1', 'tb', NULL), ('s2', 'tb', NULL), ('s3', 'tc', NULL), ('s4', 'tc', 9);
             -- 1: bench, two sets planned, one done, an hour long
             INSERT INTO workouts VALUES ('w1', 'Push', 1000, 'push', 0, 3600000, NULL);
             INSERT INTO workout_exercises VALUES ('e1', 'w1', 'bench', 0, NULL);
             INSERT INTO exercise_sets VALUES ('a', 'e1', 1, 5, 100, NULL, NULL, NULL), ('b', 'e1', 2, NULL, NULL, NULL, NULL, NULL);
             -- 2: curl has no MET, so no estimate; from a deleted template
             INSERT INTO workouts VALUES ('w2', 'Arms', 2000, 'old', 0, 3600000, NULL);
             INSERT INTO workout_exercises VALUES ('e2', 'w2', 'curl', 0, NULL), ('e3', 'w2', 'bench', 1, NULL);
             INSERT INTO exercise_sets VALUES ('c', 'e2', 1, 10, 10, NULL, NULL, NULL), ('d', 'e3', 1, 3, 120, NULL, NULL, NULL);
             -- 3: a run, 30 minutes and 5 km
             INSERT INTO workouts VALUES ('w3', 'Run', 3000, NULL, NULL, NULL, NULL);
             INSERT INTO workout_exercises VALUES ('e4', 'w3', 'run', 0, NULL);
             INSERT INTO exercise_sets VALUES ('r', 'e4', 1, NULL, NULL, 30, 5000, NULL);
             -- 4: nothing done yet; 5: deleted
             INSERT INTO workouts VALUES ('w4', 'Plan', 4000, 'push', NULL, NULL, NULL), ('w5', 'Gone', 5000, NULL, NULL, NULL, 1);",
        )
    }

    #[test]
    fn a_workout_counts_its_done_sets_and_what_they_burned() {
        let conn = gym();
        let rows = workouts(&conn).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["w4", "w3", "w2", "w1"]
        );
        let w1 = &rows[3];
        assert_eq!(
            (w1.exercises, w1.sets, w1.sets_done, w1.volume_kg),
            (1, 2, 1, 500.0)
        );
        assert_eq!(w1.template_name.as_deref(), Some("Push"));
        // MET 4 × 80 kg (the latest live weight) × 1 hour.
        assert_eq!(w1.kcal, Some(320.0));
        let w2 = &rows[2];
        assert_eq!((w2.sets_done, w2.volume_kg, w2.kcal), (2, 460.0, None));
        assert_eq!(w2.template_name, None);
        let w3 = &rows[1];
        assert_eq!(
            (w3.meters, w3.cardio_minutes, w3.volume_kg),
            (5000.0, 30.0, 0.0)
        );
        assert_eq!(w3.kcal, Some(400.0));
        let w4 = &rows[0];
        assert_eq!((w4.exercises, w4.sets_done, w4.kcal), (0, 0, None));
        assert_eq!(workout_kcal(&conn, "w1").unwrap(), Some(320.0));
        assert_eq!(workout_kcal(&conn, "w2").unwrap(), None);
    }

    #[test]
    fn a_template_lists_its_live_parts_and_how_often_it_was_done() {
        let conn = gym();
        let rows = templates(&conn, 2000).unwrap();
        assert_eq!(rows.len(), 1);
        let push = &rows[0];
        assert_eq!(push.exercises, ["Bench", "Curl"]);
        assert_eq!(
            template_name(&conn, "push").unwrap().as_deref(),
            Some("Push")
        );
        assert_eq!(template_name(&conn, "old").unwrap(), None);
        assert_eq!(push.sets, 3);
        assert_eq!((push.last_done, push.done_since), (Some(4000), 1));
    }

    #[test]
    fn last_time_is_the_newest_workout_with_done_sets() {
        let conn = gym();
        let found = last_times(&conn, &["bench".into(), "curl".into(), "nothing".into()]).unwrap();
        let bench = &found["bench"];
        assert_eq!((bench.workout_id.as_str(), bench.sets.len()), ("w2", 1));
        assert_eq!(
            (bench.sets[0].reps, bench.sets[0].weight_kg),
            (Some(3), Some(120.0))
        );
        assert_eq!(found["curl"].workout_id, "w2");
        assert!(!found.contains_key("nothing"));
    }

    #[test]
    fn weigh_ins_leave_out_deleted_ones() {
        let conn = gym();
        let rows = body_metrics(&conn).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["new", "old"]
        );
    }
}
