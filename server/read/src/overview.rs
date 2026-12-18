//! What the desktop's Overview reads here: the tasks left over from earlier
//! days, and the day and workout helpers `energy` and `training` share. Food,
//! weight, training and spending over a range are in `energy`.
//!
//! Days are the reader's own, like the phone's, so everything takes `now` with
//! its time zone.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, TimeZone};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::rows::column_exists;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    /// Oldest first.
    pub overdue: Vec<OverdueTask>,
    /// The scheduled reading's last run, ended or going; `None` before the
    /// first, or on a database from before it (v37).
    pub last_scheduled_run: Option<ScheduledRun>,
}

/// One run of the scheduled reading (`scheduled_runs`). `summary` is the
/// server's `scheduled_reading::Summary` as JSON, `None` while it runs.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledRun {
    pub started_at: i64,
    pub ended_at: Option<i64>,
    /// `window` or `manual`.
    pub trigger: String,
    pub summary: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Nutrients {
    pub calories: f64,
    pub protein: f64,
    pub carbs: f64,
    pub fat: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OverdueTask {
    pub id: String,
    pub title: String,
    pub day: NaiveDate,
}

pub fn overview<Tz: TimeZone>(conn: &Connection, now: &DateTime<Tz>) -> rusqlite::Result<Overview> {
    Ok(Overview {
        overdue: overdue(conn, now)?,
        last_scheduled_run: last_scheduled_run(conn)?,
    })
}

/// The newest run of the scheduled reading.
pub fn last_scheduled_run(conn: &Connection) -> rusqlite::Result<Option<ScheduledRun>> {
    if !column_exists(conn, "scheduled_runs", "summary") {
        return Ok(None);
    }
    conn.query_row(
        "SELECT started_at, ended_at, trigger, summary FROM scheduled_runs
          ORDER BY started_at DESC, id DESC LIMIT 1",
        [],
        |r| {
            Ok(ScheduledRun {
                started_at: r.get(0)?,
                ended_at: r.get(1)?,
                trigger: r.get(2)?,
                summary: r
                    .get::<_, Option<String>>(3)?
                    .and_then(|s| serde_json::from_str(&s).ok()),
            })
        },
    )
    .optional()
}

pub(crate) fn day_of<Tz: TimeZone>(tz: &Tz, epoch_ms: i64) -> NaiveDate {
    DateTime::from_timestamp_millis(epoch_ms)
        .unwrap_or_default()
        .with_timezone(tz)
        .date_naive()
}

/// When `day` starts. Where the clocks skip midnight, the first hour there is.
pub(crate) fn start_of<Tz: TimeZone>(tz: &Tz, day: NaiveDate) -> i64 {
    (0..24)
        .filter_map(|h| {
            tz.from_local_datetime(&day.and_hms_opt(h, 0, 0)?)
                .earliest()
        })
        .map(|t| t.timestamp_millis())
        .next()
        .unwrap_or_default()
}

// ---- Training ----

/// One exercise of a workout, from its completed sets. A set is completed once
/// it has an actual count, time or distance, as on the phone; the planned
/// numbers of one that was never done count for nothing.
pub(crate) struct Block {
    pub(crate) cardio: bool,
    pub(crate) met: Option<f64>,
    pub(crate) sets: u32,
    pub(crate) minutes: f64,
}

#[derive(Default)]
pub(crate) struct Workout {
    pub(crate) date: i64,
    /// Start to finish; `None` for one logged after the fact.
    pub(crate) elapsed_minutes: Option<f64>,
    pub(crate) volume_kg: f64,
    /// Of the completed cardio sets.
    pub(crate) meters: f64,
    pub(crate) blocks: Vec<Block>,
}

/// What a workout cost, and whether some of it could not be estimated.
///
/// The phone's `estimateWorkoutEnergy`: kcal = MET × body weight × hours, gross.
/// Cardio sets carry their own time. Strength sets share what is left of the
/// workout's elapsed time, rests included, by their number.
pub(crate) fn energy(w: &Workout, weight_kg: Option<f64>) -> (f64, bool) {
    let Some(kg) = weight_kg.filter(|kg| *kg > 0.0) else {
        return (0.0, true);
    };
    let (cardio, strength): (Vec<&Block>, Vec<&Block>) = w.blocks.iter().partition(|b| b.cardio);
    let mut kcal = 0.0;
    let mut partial = false;
    for b in &cardio {
        match b.met {
            Some(met) if b.minutes > 0.0 => kcal += met * kg * b.minutes / 60.0,
            _ => partial = true,
        }
    }
    // Cardio's time is spoken for whether or not it could be rated.
    let left = w.elapsed_minutes.unwrap_or(0.0) - cardio.iter().map(|b| b.minutes).sum::<f64>();
    let sets: u32 = strength.iter().map(|b| b.sets).sum();
    for b in &strength {
        match b.met {
            Some(met) if left > 0.0 => {
                kcal += met * kg * (left * f64::from(b.sets) / f64::from(sets)) / 60.0
            }
            _ => partial = true,
        }
    }
    (kcal, partial)
}

/// The latest weight, which the phone uses for every workout.
pub(crate) fn latest_weight(conn: &Connection) -> Option<f64> {
    conn.query_row(
        "SELECT weight_kg FROM body_metrics WHERE deleted_at IS NULL AND weight_kg IS NOT NULL ORDER BY date DESC LIMIT 1",
        [],
        |r| r.get(0),
    )
    .ok()
}

/// The completed sets of every workout from `since` on, or of one, by workout.
pub(crate) fn done_workouts(
    conn: &Connection,
    since: i64,
    only: Option<&str>,
) -> rusqlite::Result<HashMap<String, Workout>> {
    let met = if column_exists(conn, "exercises", "met") {
        "e.met"
    } else {
        "NULL"
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT w.id, w.date, w.started_at, w.completed_at, e.exercise_type, {met}, COUNT(*), \
                COALESCE(SUM(s.actual_duration_minutes), 0), \
                COALESCE(SUM(COALESCE(s.actual_reps, 0) * COALESCE(s.actual_weight_kg, 0)), 0), \
                COALESCE(SUM(s.actual_distance_meters), 0) \
         FROM exercise_sets s \
         JOIN workout_exercises we ON we.id = s.workout_exercise_id \
         JOIN workouts w ON w.id = we.workout_id \
         LEFT JOIN exercises e ON e.id = we.exercise_id \
         WHERE s.deleted_at IS NULL AND we.deleted_at IS NULL AND w.deleted_at IS NULL AND w.date >= ?1 \
           AND (?2 IS NULL OR w.id = ?2) \
           AND (s.actual_reps IS NOT NULL OR s.actual_duration_minutes IS NOT NULL OR s.actual_distance_meters IS NOT NULL) \
         GROUP BY w.id, we.id",
    ))?;
    let mut workouts: HashMap<String, Workout> = HashMap::new();
    let mut rows = stmt.query(params![since, only])?;
    while let Some(r) = rows.next()? {
        let w = workouts.entry(r.get(0)?).or_default();
        w.date = r.get(1)?;
        let (started, completed): (Option<i64>, Option<i64>) = (r.get(2)?, r.get(3)?);
        w.elapsed_minutes = started
            .zip(completed)
            .map(|(a, b)| (b - a) as f64 / 60_000.0);
        let minutes: f64 = r.get(7)?;
        w.volume_kg += r.get::<_, f64>(8)?;
        w.meters += r.get::<_, f64>(9)?;
        let kind: Option<String> = r.get(4)?;
        w.blocks.push(Block {
            cardio: kind.map_or(minutes > 0.0, |k| k == "cardio"),
            met: r.get(5)?,
            sets: r.get(6)?,
            minutes,
        });
    }
    Ok(workouts)
}

// ---- Tasks ----

/// Unfinished tasks of earlier days that are meant to be carried over. Events
/// and repeating tasks are not: their day is over.
fn overdue<Tz: TimeZone>(
    conn: &Connection,
    now: &DateTime<Tz>,
) -> rusqlite::Result<Vec<OverdueTask>> {
    let tz = now.timezone();
    let mut stmt = conn.prepare(
        "SELECT id, title, COALESCE(due_date, date) AS day FROM tasks \
         WHERE deleted_at IS NULL AND done = 0 AND COALESCE(task_status, 0) = 0 AND carry_over = 1 \
           AND recurrence IS NULL AND series_id IS NULL AND COALESCE(due_date, date) < ?1 \
         ORDER BY day, title",
    )?;
    let rows = stmt.query_map([start_of(&tz, now.date_naive())], |r| {
        Ok(OverdueTask {
            id: r.get(0)?,
            title: r.get(1)?,
            day: day_of(&tz, r.get(2)?),
        })
    })?;
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    /// Wednesday 9 December 2026, 10:00, two hours ahead of UTC.
    fn now() -> DateTime<FixedOffset> {
        at(2026, 12, 9, 10, 0)
    }

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(7200)
            .unwrap()
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .unwrap()
    }

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn ms(t: DateTime<FixedOffset>) -> i64 {
        t.timestamp_millis()
    }

    fn seeded(sql: &str, check: impl FnOnce(&Connection)) {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        conn.execute_batch(sql).unwrap();
        check(&conn);
    }

    #[test]
    fn an_empty_database_has_nothing_overdue() {
        seeded("", |conn| {
            assert!(overview(conn, &now()).unwrap().overdue.is_empty())
        });
    }

    #[test]
    fn the_overview_carries_the_last_scheduled_run() {
        seeded("", |conn| {
            assert_eq!(overview(conn, &now()).unwrap().last_scheduled_run, None)
        });
        seeded(
            r#"INSERT INTO scheduled_runs (id, started_at, ended_at, trigger, summary) VALUES
                 ('a', 1, 2, 'window', '{"cloudCalls":3}'),
                 ('b', 5, NULL, 'manual', NULL);"#,
            |conn| {
                let run = overview(conn, &now()).unwrap().last_scheduled_run.unwrap();
                assert_eq!((run.started_at, run.ended_at), (5, None));
                assert_eq!(run.trigger, "manual");
            },
        );
        seeded("DROP TABLE scheduled_runs;", |conn| {
            assert_eq!(last_scheduled_run(conn).unwrap(), None)
        });
    }

    // The phone's own cases, in mobile/test/workout_energy_test.dart.

    fn cardio(met: Option<f64>, minutes: f64) -> Block {
        Block {
            cardio: true,
            met,
            sets: 1,
            minutes,
        }
    }

    fn strength(met: f64, sets: u32) -> Block {
        Block {
            cardio: false,
            met: Some(met),
            sets,
            minutes: 0.0,
        }
    }

    fn estimate(elapsed_minutes: Option<f64>, blocks: Vec<Block>, kg: Option<f64>) -> (f64, bool) {
        let (kcal, partial) = energy(
            &Workout {
                elapsed_minutes,
                blocks,
                ..Default::default()
            },
            kg,
        );
        ((kcal * 100.0).round() / 100.0, partial)
    }

    #[test]
    fn energy_matches_the_phone() {
        // Cardio uses its own duration.
        assert_eq!(
            estimate(None, vec![cardio(Some(7.0), 45.0)], Some(70.0)),
            (367.5, false)
        );
        // Strength splits the remaining time by completed sets.
        let blocks = vec![cardio(Some(8.0), 20.0), strength(3.5, 3), strength(3.8, 1)];
        assert_eq!(estimate(Some(60.0), blocks, Some(80.0)), (404.0, false));
        // An unrated exercise keeps its time and is reported.
        assert_eq!(
            estimate(
                Some(60.0),
                vec![cardio(None, 30.0), strength(3.5, 1)],
                Some(70.0)
            ),
            (122.5, true)
        );
        // Strength in an untimed workout, and no body weight.
        assert_eq!(
            estimate(None, vec![strength(3.5, 1)], Some(70.0)),
            (0.0, true)
        );
        assert_eq!(
            estimate(None, vec![cardio(Some(7.0), 45.0)], None),
            (0.0, true)
        );
    }

    #[test]
    fn overdue_is_what_the_phone_would_carry_over() {
        let monday = ms(at(2026, 12, 7, 0, 0));
        let today = ms(at(2026, 12, 9, 0, 0));
        let sql = format!(
            "INSERT INTO tasks (id, date, title, done, task_status, carry_over, sort_order, due_date, recurrence, created_at) VALUES
                ('late', {monday}, 'Call', 0, 0, 1, 0, NULL, NULL, 1),
                ('due-today', {monday}, 'x', 0, NULL, 1, 0, {today}, NULL, 1),
                ('today', {today}, 'x', 0, 0, 1, 0, NULL, NULL, 1),
                ('done', {monday}, 'x', 1, 1, 1, 0, NULL, NULL, 1),
                ('cancelled', {monday}, 'x', 0, 2, 1, 0, NULL, NULL, 1),
                ('event', {monday}, 'x', 0, 0, 0, 0, NULL, NULL, 1),
                ('repeating', {monday}, 'x', 0, 0, 1, 0, NULL, '{{}}', 1);"
        );
        seeded(&sql, |conn| {
            assert_eq!(
                overdue(conn, &now()).unwrap(),
                [OverdueTask {
                    id: "late".into(),
                    title: "Call".into(),
                    day: day(2026, 12, 7)
                }]
            );
        });
    }
}
