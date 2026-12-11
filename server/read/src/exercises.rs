//! The exercise catalogue with what was trained: the desktop's Exercises pages.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

/// One exercise in the list, without its long texts: the catalogue has
/// thousands.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExerciseRow {
    pub id: String,
    pub name: String,
    pub body_part: Option<String>,
    pub equipment: Option<String>,
    pub primary_muscle: Option<String>,
    pub secondary_muscle: Option<String>,
    /// Newest first; empty when it was never trained.
    pub workouts: Vec<TrainedWorkout>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExerciseDetail {
    #[serde(flatten)]
    pub row: ExerciseRow,
    /// JSON lists of strings, as the catalogue has them.
    pub instructions: Option<String>,
    pub tips: Option<String>,
    pub faqs: Option<String>,
    pub has_image: bool,
    pub has_video: bool,
}

/// The completed sets of one exercise in one workout.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TrainedWorkout {
    pub id: String,
    pub name: String,
    pub date: i64,
    pub sets: Vec<DoneSet>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoneSet {
    pub reps: Option<i64>,
    pub weight_kg: Option<f64>,
    pub minutes: Option<f64>,
    pub meters: Option<f64>,
}

const COLUMNS: &str = "id, name, body_part, equipment, primary_muscle, secondary_muscle";

/// By name.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<ExerciseRow>> {
    let mut trained = history(conn, None)?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM exercises WHERE deleted_at IS NULL ORDER BY name COLLATE NOCASE, id"
    ))?;
    let mut rows = stmt
        .query_map([], exercise_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for row in &mut rows {
        row.workouts = trained.remove(&row.id).unwrap_or_default();
    }
    Ok(rows)
}

pub fn detail(conn: &Connection, id: &str) -> rusqlite::Result<Option<ExerciseDetail>> {
    let found = conn
        .query_row(
            &format!("SELECT {COLUMNS}, instructions, tips, faqs, image_path, video_path FROM exercises WHERE id = ?1 AND deleted_at IS NULL"),
            [id],
            |r| {
                Ok(ExerciseDetail {
                    row: exercise_row(r)?,
                    instructions: text(r, 6)?,
                    tips: text(r, 7)?,
                    faqs: text(r, 8)?,
                    has_image: text(r, 9)?.is_some(),
                    has_video: text(r, 10)?.is_some(),
                })
            },
        )
        .optional()?;
    let Some(mut exercise) = found else {
        return Ok(None);
    };
    exercise.row.workouts = history(conn, Some(id))?.remove(id).unwrap_or_default();
    Ok(Some(exercise))
}

fn exercise_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ExerciseRow> {
    Ok(ExerciseRow {
        id: r.get(0)?,
        name: r.get(1)?,
        body_part: text(r, 2)?,
        equipment: text(r, 3)?,
        primary_muscle: text(r, 4)?,
        secondary_muscle: text(r, 5)?,
        workouts: Vec::new(),
    })
}

/// The catalogue writes a missing value as an empty text or the word "null".
fn text(r: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Option<String>> {
    Ok(r.get::<_, Option<String>>(column)?
        .filter(|s| !s.trim().is_empty() && !s.trim().eq_ignore_ascii_case("null")))
}

/// The completed sets of every exercise, or of one, by workout, newest first. A
/// set is completed once it has an actual count, time or distance, as on the
/// phone; what was only planned is not here.
fn history(
    conn: &Connection,
    exercise: Option<&str>,
) -> rusqlite::Result<HashMap<String, Vec<TrainedWorkout>>> {
    let mut stmt = conn.prepare(
        "SELECT we.exercise_id, w.id, w.name, w.date, s.actual_reps, s.actual_weight_kg, s.actual_duration_minutes, s.actual_distance_meters \
         FROM exercise_sets s \
         JOIN workout_exercises we ON we.id = s.workout_exercise_id \
         JOIN workouts w ON w.id = we.workout_id \
         WHERE s.deleted_at IS NULL AND we.deleted_at IS NULL AND w.deleted_at IS NULL \
           AND (?1 IS NULL OR we.exercise_id = ?1) \
           AND (s.actual_reps IS NOT NULL OR s.actual_duration_minutes IS NOT NULL OR s.actual_distance_meters IS NOT NULL) \
         ORDER BY w.date DESC, COALESCE(w.started_at, 0) DESC, w.id, we.sort_order, we.id, s.set_number",
    )?;
    let mut by_exercise: HashMap<String, Vec<TrainedWorkout>> = HashMap::new();
    let mut rows = stmt.query(params![exercise])?;
    while let Some(r) = rows.next()? {
        let workouts = by_exercise.entry(r.get(0)?).or_default();
        let id: String = r.get(1)?;
        // An exercise can be in a workout twice; that is still one workout.
        if workouts.last().is_none_or(|w| w.id != id) {
            workouts.push(TrainedWorkout {
                id,
                name: r.get(2)?,
                date: r.get(3)?,
                sets: Vec::new(),
            });
        }
        if let Some(workout) = workouts.last_mut() {
            workout.sets.push(DoneSet {
                reps: r.get(4)?,
                weight_kg: r.get(5)?,
                minutes: r.get(6)?,
                meters: r.get(7)?,
            });
        }
    }
    Ok(by_exercise)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(reps: i64, weight_kg: f64) -> DoneSet {
        DoneSet {
            reps: Some(reps),
            weight_kg: Some(weight_kg),
            minutes: None,
            meters: None,
        }
    }

    #[test]
    fn only_completed_sets_count_and_one_workout_is_one_entry() {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        conn.execute_batch(
            "INSERT INTO exercises (id, name, exercise_type, body_part, equipment, image_path, created_at, updated_at, deleted_at) VALUES
               ('bench', 'Bench', 'weightlifting', 'Chest', 'null', 'x.jpg', 1, 1, NULL),
               ('arnold', 'arnold press', 'weightlifting', NULL, '', NULL, 1, 1, NULL),
               ('gone', 'Gone', 'weightlifting', NULL, NULL, NULL, 1, 1, 5);
             INSERT INTO workouts (id, name, date, created_at, updated_at, deleted_at) VALUES
               ('old', 'Push', 1000, 1, 1, NULL), ('new', 'Push', 2000, 1, 1, NULL),
               ('planned', 'Push', 3000, 1, 1, NULL), ('deleted', 'Push', 4000, 1, 1, 5);
             INSERT INTO workout_exercises (id, workout_id, exercise_id, sort_order) VALUES
               ('a', 'old', 'bench', 0), ('b', 'new', 'bench', 0), ('c', 'new', 'bench', 1),
               ('d', 'planned', 'bench', 0), ('e', 'deleted', 'bench', 0);
             INSERT INTO exercise_sets (id, workout_exercise_id, set_number, reps, weight_kg, actual_reps, actual_weight_kg) VALUES
               ('1', 'a', 1, 8, 80, 6, 85), ('2', 'b', 2, 5, 90, 5, 90), ('3', 'b', 1, 5, 80, 5, 80),
               ('4', 'b', 3, 5, 100, NULL, NULL), ('5', 'c', 1, 9, 60, 9, 60),
               ('6', 'd', 1, 5, 120, NULL, NULL), ('7', 'e', 1, 5, 200, 5, 200);",
        )
        .unwrap();

        let rows = list(&conn).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["arnold", "bench"]
        );
        assert!(rows[0].workouts.is_empty());
        assert_eq!(rows[0].equipment, None);
        assert_eq!(rows[1].equipment, None);
        let workouts = &rows[1].workouts;
        assert_eq!(
            workouts.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            ["new", "old"]
        );
        assert_eq!(workouts[0].sets, [set(5, 80.0), set(5, 90.0), set(9, 60.0)]);
        assert_eq!(workouts[1].sets, [set(6, 85.0)]);

        let bench = detail(&conn, "bench").unwrap().unwrap();
        assert_eq!(&bench.row.workouts, workouts);
        assert!(bench.has_image && !bench.has_video);
        assert!(detail(&conn, "gone").unwrap().is_none());
    }
}
