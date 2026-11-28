//! Exercises, workouts and workout templates.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::rows::{field, sub_rows};

/// The exercise catalogue, by name.
pub fn exercises(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, exercise_type, body_part, equipment, primary_muscle, secondary_muscle, instructions, tips, \
         faqs, keywords, image_path, video_path, created_at, updated_at FROM exercises ORDER BY name LIMIT 5000",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "exercise_type": r.get::<_, Option<String>>(2)?,
                "body_part": r.get::<_, Option<String>>(3)?,
                "equipment": r.get::<_, Option<String>>(4)?,
                "primary_muscle": r.get::<_, Option<String>>(5)?,
                "secondary_muscle": r.get::<_, Option<String>>(6)?,
                "instructions": r.get::<_, Option<String>>(7)?,
                "tips": r.get::<_, Option<String>>(8)?,
                "faqs": r.get::<_, Option<String>>(9)?,
                "keywords": r.get::<_, Option<String>>(10)?,
                "image_path": r.get::<_, Option<String>>(11)?,
                "video_path": r.get::<_, Option<String>>(12)?,
                "created_at": r.get::<_, i64>(13).unwrap_or(0),
                "updated_at": r.get::<_, Option<i64>>(14)?,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// The live workout templates, most recently updated first.
pub fn templates(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, notes, start_date, recurrence, created_at, updated_at FROM workout_templates \
         WHERE deleted_at IS NULL ORDER BY updated_at DESC LIMIT 500",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "notes": r.get::<_, Option<String>>(2)?,
                "startDate": r.get::<_, i64>(3)?,
                "recurrence": r.get::<_, Option<String>>(4)?,
                "createdAt": r.get::<_, i64>(5)?,
                "updatedAt": r.get::<_, i64>(6)?,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

fn workout_json(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": r.get::<_, String>(0)?,
        "name": r.get::<_, String>(1)?,
        "date": r.get::<_, i64>(2)?,
        "startedAt": r.get::<_, Option<i64>>(3)?,
        "completedAt": r.get::<_, Option<i64>>(4)?,
        "notes": r.get::<_, Option<String>>(5)?,
        "routineId": r.get::<_, Option<String>>(6)?,
        "templateId": r.get::<_, Option<String>>(7)?,
        "createdAt": r.get::<_, i64>(8)?,
        "updatedAt": r.get::<_, i64>(9)?,
    }))
}

const WORKOUT_COLUMNS: &str =
    "id, name, date, started_at, completed_at, notes, routine_id, template_id, created_at, updated_at";

/// The recorded workouts, newest first.
pub fn workouts(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {WORKOUT_COLUMNS} FROM workouts WHERE deleted_at IS NULL ORDER BY date DESC LIMIT 500"
    ))?;
    let rows = stmt.query_map([], workout_json)?.filter_map(|r| r.ok()).collect();
    Ok(rows)
}

/// One workout with its exercises and sets.
pub fn workout(conn: &Connection, id: &str) -> rusqlite::Result<Option<Value>> {
    let Some(mut workout) = conn
        .query_row(
            &format!("SELECT {WORKOUT_COLUMNS} FROM workouts WHERE id = ?1 AND deleted_at IS NULL"),
            params![id],
            workout_json,
        )
        .optional()?
    else {
        return Ok(None);
    };
    let mut ex_stmt = conn.prepare(
        "SELECT we.id, we.exercise_id, e.name, we.sort_order, we.notes FROM workout_exercises we \
         JOIN exercises e ON e.id = we.exercise_id \
         WHERE we.workout_id = ?1 AND we.deleted_at IS NULL ORDER BY we.sort_order",
    )?;
    let exercise_rows: Vec<(String, String, String, i64, Option<String>)> = ex_stmt
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .filter_map(|r| r.ok())
        .collect();
    let mut set_stmt = conn.prepare(
        "SELECT id, set_number, reps, weight_kg, rest_seconds, actual_reps, actual_weight_kg, actual_rest_seconds, \
         duration_minutes, distance_meters, actual_duration_minutes, actual_distance_meters, notes, completed_at \
         FROM exercise_sets WHERE workout_exercise_id = ?1 AND deleted_at IS NULL ORDER BY set_number",
    )?;
    let mut exercises: Vec<Value> = Vec::new();
    for (we_id, exercise_id, exercise_name, sort_order, notes) in exercise_rows {
        let sets: Vec<Value> = set_stmt
            .query_map([&we_id], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "setNumber": r.get::<_, i64>(1)?,
                    "reps": r.get::<_, Option<i64>>(2)?,
                    "weightKg": r.get::<_, Option<f64>>(3)?,
                    "restSeconds": r.get::<_, Option<i64>>(4)?,
                    "actualReps": r.get::<_, Option<i64>>(5)?,
                    "actualWeightKg": r.get::<_, Option<f64>>(6)?,
                    "actualRestSeconds": r.get::<_, Option<i64>>(7)?,
                    "durationMinutes": r.get::<_, Option<i64>>(8)?,
                    "distanceMeters": r.get::<_, Option<f64>>(9)?,
                    "actualDurationMinutes": r.get::<_, Option<i64>>(10)?,
                    "actualDistanceMeters": r.get::<_, Option<f64>>(11)?,
                    "notes": r.get::<_, Option<String>>(12)?,
                    "completedAt": r.get::<_, Option<i64>>(13)?,
                }))
            })?
            .filter_map(|r| r.ok())
            .collect();
        exercises.push(json!({
            "id": we_id, "exerciseId": exercise_id, "exerciseName": exercise_name,
            "sortOrder": sort_order, "notes": notes, "sets": sets,
        }));
    }
    if let Some(o) = workout.as_object_mut() {
        o.insert("exercises".into(), Value::Array(exercises));
    }
    Ok(Some(workout))
}

/// A whole template with its exercises and sets, for the detail pane:
/// `{ template, exercises }`.
pub fn template(conn: &Connection, id: &str) -> rusqlite::Result<Option<Value>> {
    let Some(template) = conn
        .query_row(
            "SELECT id, name, notes, start_date, recurrence, created_at, updated_at FROM workout_templates WHERE id=?1",
            params![id],
            |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "name": r.get::<_, String>(1)?,
                    "notes": r.get::<_, Option<String>>(2)?,
                    "startDate": r.get::<_, i64>(3)?,
                    "recurrence": r.get::<_, Option<String>>(4)?,
                    "createdAt": r.get::<_, i64>(5)?,
                    "updatedAt": r.get::<_, i64>(6)?,
                }))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let mut ex_stmt = conn.prepare(
        "SELECT te.id, te.exercise_id, e.name, te.sort_order, te.notes FROM workout_template_exercises te \
         JOIN exercises e ON e.id = te.exercise_id \
         WHERE te.template_id = ?1 AND te.deleted_at IS NULL ORDER BY te.sort_order",
    )?;
    let ex_rows: Vec<(String, String, String, i64, Option<String>)> = ex_stmt
        .query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .filter_map(|r| r.ok())
        .collect();
    let mut set_stmt = conn.prepare(
        "SELECT id, set_number, reps, weight_kg, rest_seconds, duration_minutes, distance_meters \
         FROM workout_template_sets WHERE template_exercise_id = ?1 AND deleted_at IS NULL ORDER BY set_number",
    )?;
    let mut exercises = Vec::new();
    for (ex_id, exercise_id, exercise_name, sort_order, notes) in ex_rows {
        let sets: Vec<Value> = set_stmt
            .query_map([&ex_id], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "setNumber": r.get::<_, i64>(1)?,
                    "reps": r.get::<_, Option<i64>>(2)?,
                    "weightKg": r.get::<_, Option<f64>>(3)?,
                    "restSeconds": r.get::<_, Option<i64>>(4)?,
                    "durationMinutes": r.get::<_, Option<i64>>(5)?,
                    "distanceMeters": r.get::<_, Option<f64>>(6)?,
                }))
            })?
            .filter_map(|r| r.ok())
            .collect();
        exercises.push(json!({
            "id": ex_id, "exerciseId": exercise_id, "exerciseName": exercise_name,
            "sortOrder": sort_order, "notes": notes, "sets": sets,
        }));
    }
    Ok(Some(json!({ "template": template, "exercises": exercises })))
}

/// A whole template tree in the shape `POST /templates` expects.
///
/// The endpoint upserts all three tables from a single payload, so every
/// template edit has to start from the current state of the tree rather than
/// sending only the changed row -- otherwise the parts left out of the payload
/// would be recreated as-is and nothing would ever be removable.
pub fn template_for_push(conn: &Connection, template_id: &str) -> rusqlite::Result<Option<Value>> {
    let Some(template) = conn
        .query_row(
            "SELECT id, name, notes, start_date, recurrence, excluded_dates, source_routine_id, created_at, updated_at
             FROM workout_templates WHERE id=?1 AND deleted_at IS NULL",
            params![template_id],
            |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "name": r.get::<_, String>(1)?,
                    "notes": r.get::<_, Option<String>>(2)?,
                    "startDate": r.get::<_, i64>(3)?,
                    "recurrence": r.get::<_, Option<String>>(4)?,
                    "excludedDates": r.get::<_, Option<String>>(5)?,
                    "sourceRoutineId": r.get::<_, Option<String>>(6)?,
                    "createdAt": r.get::<_, i64>(7)?,
                    "updatedAt": r.get::<_, i64>(8)?,
                }))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };

    let exercises: Vec<Value> = sub_rows(
        conn,
        "workout_template_exercises",
        "template_id",
        template_id,
        &["id", "exercise_id", "sort_order", "notes"],
        "template_id",
    )
    .into_iter()
    .map(|r| {
        json!({
            "id": field(&r, "id"),
            "templateId": field(&r, "template_id"),
            "exerciseId": field(&r, "exercise_id"),
            "sortOrder": field(&r, "sort_order"),
            "notes": field(&r, "notes"),
        })
    })
    .collect();

    // Sets are addressed by their exercise, so every exercise in the tree has
    // to be walked, not just the one being edited.
    let mut sets: Vec<Value> = Vec::new();
    for ex in &exercises {
        let Some(ex_id) = ex.get("id").and_then(Value::as_str) else {
            continue;
        };
        for s in sub_rows(
            conn,
            "workout_template_sets",
            "template_exercise_id",
            ex_id,
            &["id", "set_number", "reps", "weight_kg", "rest_seconds", "duration_minutes", "distance_meters"],
            "template_exercise_id",
        ) {
            sets.push(json!({
                "id": field(&s, "id"),
                "templateExerciseId": field(&s, "template_exercise_id"),
                "setNumber": field(&s, "set_number"),
                "reps": field(&s, "reps"),
                "weightKg": field(&s, "weight_kg"),
                "restSeconds": field(&s, "rest_seconds"),
                "durationMinutes": field(&s, "duration_minutes"),
                "distanceMeters": field(&s, "distance_meters"),
            }));
        }
    }

    Ok(Some(json!({
        "workoutTemplates": [template],
        "workoutTemplateExercises": exercises,
        "workoutTemplateSets": sets,
        "deleted": [],
    })))
}

/// The template a live template exercise belongs to.
pub fn template_of_exercise(conn: &Connection, template_exercise_id: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT template_id FROM workout_template_exercises WHERE id=?1 AND deleted_at IS NULL",
        params![template_exercise_id],
        |r| r.get(0),
    )
    .optional()
}

/// The template exercise a live template set belongs to.
pub fn exercise_of_set(conn: &Connection, set_id: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT template_exercise_id FROM workout_template_sets WHERE id=?1 AND deleted_at IS NULL",
        params![set_id],
        |r| r.get(0),
    )
    .optional()
}
