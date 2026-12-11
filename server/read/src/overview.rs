//! What the desktop's Overview shows: recent food, training and spending, and
//! the tasks left over from earlier days.
//!
//! Days are the reader's own, like the phone's, so everything takes `now` with
//! its time zone.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Datelike, Days, Months, NaiveDate, TimeZone};
use rusqlite::{Connection, params};
use serde::Serialize;

use crate::rows::column_exists;

const FOOD_DAYS: u64 = 14;
const AVERAGE_DAYS: usize = 7;
const TRAINING_WEEKS: u64 = 12;
const TOP_CATEGORIES: usize = 5;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub food: Food,
    /// The last 12 weeks, oldest first, this one included. Weeks without a
    /// workout are there too.
    pub training: Vec<TrainingWeek>,
    pub spending: Spending,
    /// Oldest first.
    pub overdue: Vec<OverdueTask>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Nutrients {
    pub calories: f64,
    pub protein: f64,
    pub carbs: f64,
    pub fat: f64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Food {
    /// The last 14 full days, oldest first.
    pub days: Vec<FoodDay>,
    /// So far; `None` when nothing is logged yet.
    pub today: Option<Nutrients>,
    /// A day's average over the last 7 full days, counting only the days with
    /// something logged: a day nobody logged was not a fast.
    pub average: Option<Nutrients>,
    pub average_days: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct FoodDay {
    pub day: NaiveDate,
    pub total: Option<Nutrients>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainingWeek {
    /// Its Monday.
    pub week: NaiveDate,
    pub workouts: u32,
    pub volume_kg: f64,
    pub kcal: f64,
    /// Workouts whose energy is missing here, in whole or in part.
    pub not_estimated: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Spending {
    /// The 1st of the latest month with spending. That is often not this month:
    /// transactions arrive with a statement, weeks later.
    pub month: NaiveDate,
    /// Added up day by day, to the end of `month` or to today.
    pub current: Vec<f64>,
    /// The same for the whole month before it.
    pub previous: Vec<f64>,
    /// The largest of `month`, largest first.
    pub categories: Vec<CategoryTotal>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CategoryTotal {
    pub category: String,
    pub total: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OverdueTask {
    pub id: String,
    pub title: String,
    pub day: NaiveDate,
}

pub fn overview<Tz: TimeZone>(conn: &Connection, now: &DateTime<Tz>) -> rusqlite::Result<Overview> {
    Ok(Overview {
        food: food(conn, now)?,
        training: training(conn, now)?,
        spending: spending(conn, now)?,
        overdue: overdue(conn, now)?,
    })
}

fn day_of<Tz: TimeZone>(tz: &Tz, epoch_ms: i64) -> NaiveDate {
    DateTime::from_timestamp_millis(epoch_ms)
        .unwrap_or_default()
        .with_timezone(tz)
        .date_naive()
}

/// When `day` starts. Where the clocks skip midnight, the first hour there is.
fn start_of<Tz: TimeZone>(tz: &Tz, day: NaiveDate) -> i64 {
    (0..24)
        .filter_map(|h| {
            tz.from_local_datetime(&day.and_hms_opt(h, 0, 0)?)
                .earliest()
        })
        .map(|t| t.timestamp_millis())
        .next()
        .unwrap_or_default()
}

fn monday(day: NaiveDate) -> NaiveDate {
    day - Days::new(day.weekday().num_days_from_monday().into())
}

// ---- Food ----

fn food<Tz: TimeZone>(conn: &Connection, now: &DateTime<Tz>) -> rusqlite::Result<Food> {
    let tz = now.timezone();
    let today = now.date_naive();
    let first = today - Days::new(FOOD_DAYS);
    let mut stmt = conn.prepare(
        "SELECT m.eaten_at, mf.calories, mf.protein, mf.carbs, mf.fat FROM meal_foods mf \
         JOIN meals m ON m.id = mf.meal_id \
         WHERE mf.deleted_at IS NULL AND m.deleted_at IS NULL AND m.eaten_at >= ?1",
    )?;
    let mut by_day: HashMap<NaiveDate, Nutrients> = HashMap::new();
    let mut rows = stmt.query([start_of(&tz, first)])?;
    while let Some(r) = rows.next()? {
        let n = by_day.entry(day_of(&tz, r.get(0)?)).or_default();
        n.calories += r.get::<_, f64>(1)?;
        n.protein += r.get::<_, f64>(2)?;
        n.carbs += r.get::<_, f64>(3)?;
        n.fat += r.get::<_, f64>(4)?;
    }

    let days: Vec<FoodDay> = first
        .iter_days()
        .take(FOOD_DAYS as usize)
        .map(|day| FoodDay {
            day,
            total: by_day.get(&day).cloned(),
        })
        .collect();
    let logged: Vec<&Nutrients> = days
        .iter()
        .rev()
        .take(AVERAGE_DAYS)
        .filter_map(|d| d.total.as_ref())
        .collect();
    let mean = |pick: fn(&Nutrients) -> f64| {
        logged.iter().map(|n| pick(n)).sum::<f64>() / logged.len() as f64
    };
    let average = (!logged.is_empty()).then(|| Nutrients {
        calories: mean(|n| n.calories),
        protein: mean(|n| n.protein),
        carbs: mean(|n| n.carbs),
        fat: mean(|n| n.fat),
    });
    Ok(Food {
        average,
        average_days: logged.len(),
        today: by_day.get(&today).cloned(),
        days,
    })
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

fn training<Tz: TimeZone>(
    conn: &Connection,
    now: &DateTime<Tz>,
) -> rusqlite::Result<Vec<TrainingWeek>> {
    let tz = now.timezone();
    let this_week = monday(now.date_naive());
    let first = this_week - Days::new(7 * (TRAINING_WEEKS - 1));
    let weight_kg = latest_weight(conn);
    let workouts = done_workouts(conn, start_of(&tz, first), None)?;

    let mut weeks: BTreeMap<NaiveDate, TrainingWeek> = (0..TRAINING_WEEKS)
        .map(|i| first + Days::new(7 * i))
        .map(|week| {
            (
                week,
                TrainingWeek {
                    week,
                    workouts: 0,
                    volume_kg: 0.0,
                    kcal: 0.0,
                    not_estimated: 0,
                },
            )
        })
        .collect();
    for w in workouts.values() {
        // A workout dated after this week has no place here yet.
        let Some(week) = weeks.get_mut(&monday(day_of(&tz, w.date))) else {
            continue;
        };
        let (kcal, partial) = energy(w, weight_kg);
        week.workouts += 1;
        week.volume_kg += w.volume_kg;
        week.kcal += kcal;
        week.not_estimated += u32::from(partial);
    }
    Ok(weeks.into_values().collect())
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

// ---- Spending ----

fn spending<Tz: TimeZone>(conn: &Connection, now: &DateTime<Tz>) -> rusqlite::Result<Spending> {
    let tz = now.timezone();
    let today = now.date_naive();
    let tomorrow = today + Days::new(1);
    let latest: Option<i64> = conn.query_row(
        "SELECT MAX(date) FROM transactions WHERE type = 'expense' AND is_draft = 0 AND deleted_at IS NULL AND date < ?1",
        [start_of(&tz, tomorrow)],
        |r| r.get(0),
    )?;
    let in_month = latest.map_or(today, |ms| day_of(&tz, ms));
    let month = in_month.with_day(1).unwrap_or(in_month);
    let before = month - Months::new(1);
    let end = tomorrow.min(month + Months::new(1));
    let mut stmt = conn.prepare(
        "SELECT date, category, amount_base FROM transactions \
         WHERE type = 'expense' AND is_draft = 0 AND deleted_at IS NULL AND date >= ?1 AND date < ?2",
    )?;
    let mut by_day: HashMap<NaiveDate, f64> = HashMap::new();
    let mut by_category: HashMap<String, f64> = HashMap::new();
    let mut rows = stmt.query(params![start_of(&tz, before), start_of(&tz, end)])?;
    while let Some(r) = rows.next()? {
        let day = day_of(&tz, r.get(0)?);
        let amount: f64 = r.get(2)?;
        *by_day.entry(day).or_default() += amount;
        if day >= month {
            let category = r
                .get::<_, Option<String>>(1)?
                .filter(|c| !c.trim().is_empty());
            *by_category
                .entry(category.unwrap_or_else(|| "Uncategorized".into()))
                .or_default() += amount;
        }
    }
    let added_up = |from: NaiveDate, until: NaiveDate| -> Vec<f64> {
        from.iter_days()
            .take_while(|d| *d < until)
            .scan(0.0, |sum, day| {
                *sum += by_day.get(&day).copied().unwrap_or(0.0);
                Some(*sum)
            })
            .collect()
    };
    let mut categories: Vec<CategoryTotal> = by_category
        .into_iter()
        .map(|(category, total)| CategoryTotal { category, total })
        .collect();
    categories.sort_by(|a, b| {
        b.total
            .total_cmp(&a.total)
            .then_with(|| a.category.cmp(&b.category))
    });
    categories.truncate(TOP_CATEGORIES);
    Ok(Spending {
        current: added_up(month, end),
        previous: added_up(before, month),
        categories,
        month,
    })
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
    fn an_empty_database_still_has_its_days_weeks_and_months() {
        seeded("", |conn| {
            let o = overview(conn, &now()).unwrap();
            assert_eq!(
                (o.food.days.len(), o.food.average, o.food.today),
                (14, None, None)
            );
            assert_eq!(
                (o.food.days[0].day, o.food.days[13].day),
                (day(2026, 11, 25), day(2026, 12, 8))
            );
            assert_eq!(
                (o.training.len(), o.training[11].week),
                (12, day(2026, 12, 7))
            );
            assert_eq!(
                (o.spending.current.len(), o.spending.previous.len()),
                (9, 30)
            );
            assert!(o.overdue.is_empty());
        });
    }

    #[test]
    fn food_counts_local_days_and_averages_only_logged_ones() {
        let meal = |id: &str, t: DateTime<FixedOffset>, kcal: i32| {
            format!(
                "INSERT INTO meals (id, name, eaten_at, created_at) VALUES ('{id}', '', {}, 1);
                 INSERT INTO meal_foods (id, meal_id, food_id, amount, calories, protein, carbs, fat) VALUES ('{id}', '{id}', 'f', 100, {kcal}, 10, 20, 5);",
                ms(t)
            )
        };
        let sql = [
            "INSERT INTO foods (id, name, created_at, updated_at) VALUES ('f', 'Food', 1, 1);"
                .to_string(),
            // 00:30 on the 8th here is still the 7th in UTC.
            meal("a", at(2026, 12, 8, 0, 30), 1000),
            meal("b", at(2026, 12, 8, 20, 0), 1200),
            meal("c", at(2026, 12, 5, 12, 0), 1800),
            meal("today", at(2026, 12, 9, 8, 0), 400),
            meal("before-the-average", at(2026, 12, 1, 12, 0), 9000),
            meal("too-old", at(2026, 11, 24, 23, 59), 9000),
            meal("deleted", at(2026, 12, 8, 12, 0), 9000),
            "UPDATE meals SET deleted_at = 1 WHERE id = 'deleted';".to_string(),
        ];
        seeded(&sql.concat(), |conn| {
            let f = food(conn, &now()).unwrap();
            let kcal: Vec<Option<f64>> = f
                .days
                .iter()
                .rev()
                .take(4)
                .map(|d| d.total.as_ref().map(|n| n.calories))
                .collect();
            assert_eq!(kcal, [Some(2200.0), None, None, Some(1800.0)]);
            assert_eq!(f.days[0].total, None);
            assert_eq!(f.today.unwrap().calories, 400.0);
            assert_eq!(f.average_days, 2);
            assert_eq!(
                f.average.unwrap(),
                Nutrients {
                    calories: 2000.0,
                    protein: 15.0,
                    carbs: 30.0,
                    fat: 7.5
                }
            );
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
    fn training_counts_completed_sets_into_local_weeks() {
        let workout = |id: &str, start: DateTime<FixedOffset>| {
            format!(
                "INSERT INTO workouts (id, name, date, started_at, completed_at, created_at) VALUES ('{id}', '', {0}, {0}, {1}, 1);
                 INSERT INTO workout_exercises (id, workout_id, exercise_id, sort_order) VALUES ('{id}', '{id}', 'bench', 0);",
                ms(start),
                ms(start) + 3_600_000
            )
        };
        let sql = [
            "INSERT INTO exercises (id, name, exercise_type, met, created_at, updated_at) VALUES ('bench', 'Bench', 'weightlifting', 4.0, 1, 1);
             INSERT INTO body_metrics (id, date, weight_kg, created_at, updated_at) VALUES ('old', 1, 60, 1, 1), ('new', 2, 80, 1, 1), ('height', 3, NULL, 1, 1);"
                .to_string(),
            // 00:30 on Monday here is still Sunday, and last week, in UTC.
            workout("monday", at(2026, 12, 7, 0, 30)),
            workout("planned", at(2026, 12, 8, 9, 0)),
            workout("earlier", at(2026, 11, 24, 9, 0)),
            "INSERT INTO exercise_sets (id, workout_exercise_id, set_number, reps, weight_kg, actual_reps, actual_weight_kg) VALUES
                ('1', 'monday', 1, 5, 100, 5, 80), ('2', 'monday', 2, 5, 100, 4, 80), ('3', 'monday', 3, 5, 100, NULL, NULL),
                ('4', 'planned', 1, 5, 100, NULL, NULL), ('5', 'earlier', 1, 5, 50, 5, 50);"
                .to_string(),
        ];
        seeded(&sql.concat(), |conn| {
            let weeks = training(conn, &now()).unwrap();
            let expected = |week, workouts, volume_kg, kcal| TrainingWeek {
                week,
                workouts,
                volume_kg,
                kcal,
                not_estimated: 0,
            };
            assert_eq!(weeks[11], expected(day(2026, 12, 7), 1, 720.0, 320.0));
            assert_eq!(weeks[10], expected(day(2026, 11, 30), 0, 0.0, 0.0));
            assert_eq!(weeks[9], expected(day(2026, 11, 23), 1, 250.0, 320.0));
        });
    }

    #[test]
    fn spending_adds_up_both_months_and_ranks_this_ones_categories() {
        let expense = |id: &str, t: DateTime<FixedOffset>, amount: f64, category: &str| {
            format!(
                "INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, category, date, created_at)
                 VALUES ('{id}', 'expense', 1, 'USD', {amount}, 1, {category}, {}, 1);",
                ms(t)
            )
        };
        let sql = [
            expense("rent", at(2026, 12, 1, 0, 30), 800.0, "'Housing'"),
            expense("food", at(2026, 12, 3, 12, 0), 30.0, "'Groceries'"),
            expense("more-food", at(2026, 12, 9, 9, 0), 20.0, "'Groceries'"),
            expense("unknown", at(2026, 12, 3, 12, 0), 5.0, "' '"),
            expense("november", at(2026, 11, 30, 23, 30), 100.0, "'Groceries'"),
            expense("october", at(2026, 10, 31, 12, 0), 999.0, "'Groceries'"),
            expense("tomorrow", at(2026, 12, 10, 0, 0), 999.0, "'Groceries'"),
            expense("draft", at(2026, 12, 2, 12, 0), 999.0, "'Groceries'"),
            expense("salary", at(2026, 12, 2, 12, 0), 999.0, "'Salary'"),
            "UPDATE transactions SET is_draft = 1 WHERE id = 'draft'; UPDATE transactions SET type = 'income' WHERE id = 'salary';".into(),
        ];
        seeded(&sql.concat(), |conn| {
            let s = spending(conn, &now()).unwrap();
            assert_eq!(s.month, day(2026, 12, 1));
            assert_eq!(
                s.current,
                [
                    800.0, 800.0, 835.0, 835.0, 835.0, 835.0, 835.0, 835.0, 855.0
                ]
            );
            assert_eq!((s.previous[28], s.previous[29]), (0.0, 100.0));
            let top: Vec<(&str, f64)> = s
                .categories
                .iter()
                .map(|c| (c.category.as_str(), c.total))
                .collect();
            assert_eq!(
                top,
                [
                    ("Housing", 800.0),
                    ("Groceries", 50.0),
                    ("Uncategorized", 5.0)
                ]
            );

            // Before December's statement is in, November is the one to show.
            conn.execute(
                "DELETE FROM transactions WHERE date >= ?1",
                [ms(at(2026, 12, 1, 0, 0))],
            )
            .unwrap();
            let s = spending(conn, &now()).unwrap();
            assert_eq!(
                (s.month, s.current.len(), s.previous.len()),
                (day(2026, 11, 1), 30, 31)
            );
            assert_eq!((s.current[29], s.previous[30]), (100.0, 999.0));
            assert_eq!(
                s.categories,
                [CategoryTotal {
                    category: "Groceries".into(),
                    total: 100.0
                }]
            );
        });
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
