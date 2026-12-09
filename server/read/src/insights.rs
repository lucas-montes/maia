//! What the Insights charts plot: bucketed training, nutrition and spending,
//! and an account's running balance.
//!
//! Plain functions over a `&Connection`, so the tests below can seed an
//! in-memory database and call them directly.

use chrono::Datelike;
use rusqlite::{Connection, params};
use serde_json::Value;

use crate::finance::{opening_balance, signed_effect};

/// Buckets an epoch-millisecond timestamp into a sortable period key.
///
/// Weeks start on Monday -- picked once here and reused by every chart below,
/// since mixing a Monday-start convention in one chart with a Sunday-start in
/// another would make two independently-correct charts visually disagree
/// about what "this week" means. "day" (and anything else unrecognized)
/// passes through as a plain calendar day.
///
/// Days are local, as on the phone: in UTC a meal eaten just after midnight
/// lands on the day before, and the two apps show different daily totals.
pub fn bucket_key(epoch_ms: i64, period: &str) -> String {
    bucket_key_in(&chrono::Local, epoch_ms, period)
}

/// [`bucket_key`] in an explicit time zone, so its test does not depend on the
/// machine's.
fn bucket_key_in<Tz: chrono::TimeZone>(tz: &Tz, epoch_ms: i64, period: &str) -> String {
    let date = chrono::DateTime::from_timestamp_millis(epoch_ms)
        .unwrap_or_default()
        .with_timezone(tz)
        .date_naive();
    match period {
        "month" => date.format("%Y-%m-01").to_string(),
        "week" => {
            let monday = date - chrono::Duration::days(date.weekday().num_days_from_monday() as i64);
            monday.format("%Y-%m-%d").to_string()
        }
        _ => date.format("%Y-%m-%d").to_string(),
    }
}

/// Weight/reps progression for one exercise, chronological.
///
/// Prefers `actual_*` (what was actually done) over the planned `weight_kg`/
/// `reps`, matching how the rest of the app treats planned-vs-actual. A set
/// with neither -- bodyweight or cardio work, where weight does not apply --
/// is skipped rather than plotted as a false zero.
pub fn exercise_progression(
    conn: &Connection,
    exercise_id: &str,
) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT w.date, es.weight_kg, es.reps, es.actual_weight_kg, es.actual_reps \
         FROM exercise_sets es \
         JOIN workout_exercises we ON we.id = es.workout_exercise_id \
         JOIN workouts w ON w.id = we.workout_id \
         WHERE we.exercise_id = ?1 AND es.deleted_at IS NULL AND we.deleted_at IS NULL \
           AND w.deleted_at IS NULL \
         ORDER BY w.date ASC",
    )?;
    let rows: Vec<(i64, Option<f64>, Option<i64>, Option<f64>, Option<i64>)> = stmt
        .query_map(params![exercise_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows
        .into_iter()
        .filter_map(|(date, weight, reps, aweight, areps)| {
            let weight = aweight.or(weight)?;
            let reps = areps.or(reps);
            Some(serde_json::json!({"date": date, "weightKg": weight, "reps": reps}))
        })
        .collect())
}

/// Training volume (Σ weight_kg * reps, actual preferred over planned) per
/// workout, summed into day/week/month buckets.
pub fn exercise_volume(conn: &Connection, period: &str) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT w.id, w.date, es.weight_kg, es.reps, es.actual_weight_kg, es.actual_reps \
         FROM exercise_sets es \
         JOIN workout_exercises we ON we.id = es.workout_exercise_id \
         JOIN workouts w ON w.id = we.workout_id \
         WHERE es.deleted_at IS NULL AND we.deleted_at IS NULL AND w.deleted_at IS NULL \
         ORDER BY w.date ASC",
    )?;
    let rows: Vec<(String, i64, Option<f64>, Option<i64>, Option<f64>, Option<i64>)> = stmt
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })?
        .filter_map(|r| r.ok())
        .collect();

    // Per-workout volume first -- the chart buckets whole workouts, not sets
    // -- then each workout's single volume number drops into its date's
    // bucket.
    let mut workout_date: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    let mut workout_volume: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
    for (workout_id, date, weight, reps, aweight, areps) in rows {
        let w = aweight.or(weight).unwrap_or(0.0);
        let r = areps.or(reps).unwrap_or(0) as f64;
        workout_date.entry(workout_id.clone()).or_insert(date);
        *workout_volume.entry(workout_id).or_insert(0.0) += w * r;
    }
    let mut totals: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
    for (workout_id, volume) in workout_volume {
        let key = bucket_key(workout_date[&workout_id], period);
        *totals.entry(key).or_insert(0.0) += volume;
    }
    Ok(totals
        .into_iter()
        .map(|(bucket, volume_kg)| serde_json::json!({"bucket": bucket, "volumeKg": volume_kg}))
        .collect())
}

/// One averaged nutrition row per bucket: the mean of the *per-day totals*
/// over the distinct days with logged meals in that bucket.
struct NutritionAverages {
    bucket: String,
    calories: f64,
    protein: f64,
    carbs: f64,
    fat: f64,
}

/// Calories and macros scaled per day. For a `day` bucket the average over
/// its single day is just the day's total. For week/month buckets, summing
/// every meal in the bucket would print bigger-and-bigger numbers as history
/// accumulates, so the chart gets the average daily total instead. A day
/// with no meals does not dilute the average: skipped logging days are
/// anomalous, not dietary, and averaging over 7 calendar days would make a
/// week containing 3 logged days look like a winning diet.
fn nutrition_averages(conn: &Connection, period: &str) -> rusqlite::Result<Vec<NutritionAverages>> {
    let mut stmt = conn.prepare(
        "SELECT m.eaten_at, mf.calories, mf.protein, mf.carbs, mf.fat FROM meal_foods mf \
         JOIN meals m ON m.id = mf.meal_id \
         WHERE mf.deleted_at IS NULL AND m.deleted_at IS NULL \
         ORDER BY m.eaten_at ASC",
    )?;
    let rows: Vec<(i64, f64, f64, f64, f64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .filter_map(|r| r.ok())
        .collect();

    // First collapse every meal into per-day totals, so each day counts once
    // regardless of how many meals were logged on it.
    let mut by_day: std::collections::BTreeMap<String, (f64, f64, f64, f64)> = std::collections::BTreeMap::new();
    for (eaten_at, calories, protein, carbs, fat) in rows {
        let entry = by_day
            .entry(bucket_key(eaten_at, "day"))
            .or_insert((0.0, 0.0, 0.0, 0.0));
        entry.0 += calories;
        entry.1 += protein;
        entry.2 += carbs;
        entry.3 += fat;
    }

    // Then average each bucket's day totals.
    let mut by_bucket: std::collections::BTreeMap<String, (f64, f64, f64, f64, u32)> = std::collections::BTreeMap::new();
    for (day, (calories, protein, carbs, fat)) in by_day {
        // `day` is already a normalized `YYYY-MM-DD` key, so re-bucketing it
        // needs no timestamp round-trip.
        let key = bucket_key_from_date(&day, period);
        let entry = by_bucket.entry(key).or_insert((0.0, 0.0, 0.0, 0.0, 0));
        entry.0 += calories;
        entry.1 += protein;
        entry.2 += carbs;
        entry.3 += fat;
        entry.4 += 1;
    }

    Ok(by_bucket
        .into_iter()
        .map(|(bucket, (calories, protein, carbs, fat, days))| {
            let n = days as f64;
            NutritionAverages {
                bucket,
                calories: calories / n,
                protein: protein / n,
                carbs: carbs / n,
                fat: fat / n,
            }
        })
        .collect())
}

/// Buckets an already-normalized `YYYY-MM-DD` date string without re-parsing
/// it through a timestamp (`bucket_key` takes epoch millis). On malformed
/// input the day is passed through unchanged rather than inventing 1970.
fn bucket_key_from_date(day: &str, period: &str) -> String {
    match period {
        "month" => format!("{}-01", &day[..7]),
        "week" => match chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d") {
            Ok(date) => {
                (date - chrono::Duration::days(date.weekday().num_days_from_monday() as i64))
                    .format("%Y-%m-%d")
                    .to_string()
            }
            Err(_) => day.to_string(),
        },
        _ => day.to_string(),
    }
}

pub fn nutrition_calories(conn: &Connection, period: &str) -> rusqlite::Result<Vec<Value>> {
    Ok(nutrition_averages(conn, period)?
        .into_iter()
        .map(|a| serde_json::json!({"bucket": a.bucket, "calories": a.calories}))
        .collect())
}

/// Protein/carbs/fat logged per day, as three parallel series. Week/month
/// buckets are averaged daily values, mirroring [`nutrition_calories`].
pub fn nutrition_macros(conn: &Connection, period: &str) -> rusqlite::Result<Vec<Value>> {
    Ok(nutrition_averages(conn, period)?
        .into_iter()
        .map(|a| {
            serde_json::json!({"bucket": a.bucket, "protein": a.protein, "carbs": a.carbs, "fat": a.fat})
        })
        .collect())
}

/// Expense totals (in `amount_base`, already currency-converted) grouped by
/// category per day/week/month. Income and transfers are not spending, so
/// only `type='expense'` rows count; a null/empty category becomes
/// "Uncategorized" rather than being dropped.
pub fn category_totals(conn: &Connection, period: &str) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT date, category, amount_base FROM transactions \
         WHERE type = 'expense' AND deleted_at IS NULL \
         ORDER BY date ASC",
    )?;
    let rows: Vec<(i64, Option<String>, f64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .filter_map(|r| r.ok())
        .collect();
    let mut totals: std::collections::BTreeMap<(String, String), f64> = std::collections::BTreeMap::new();
    for (date, category, amount_base) in rows {
        let category = category
            .filter(|c| !c.trim().is_empty())
            .unwrap_or_else(|| "Uncategorized".to_string());
        let key = (bucket_key(date, period), category);
        *totals.entry(key).or_insert(0.0) += amount_base;
    }
    Ok(totals
        .into_iter()
        .map(|((bucket, category), total)| serde_json::json!({"bucket": bucket, "category": category, "total": total}))
        .collect())
}

/// One raw transaction row relevant to a single account's running balance:
/// `(date, type, amount_base, account_id, to_account_id)`.
pub type BalanceRow = (i64, String, f64, Option<String>, Option<String>);

/// The running-balance math, factored out of [`account_balance`] so it can be
/// unit tested against seeded rows without a database.
///
/// Starts at `opening` and walks `rows` (already ordered by date) in order; see
/// [`signed_effect`] for which way each row moves the balance. Only the last
/// balance observed in each period bucket is kept, which is what a
/// day/week/month toggle on a running balance should show: where the balance
/// *ended up* by the end of that bucket, not a sum of changes within it.
pub fn running_balance_series(opening: f64, rows: &[BalanceRow], account_id: &str, period: &str) -> Vec<Value> {
    let mut balance = opening;
    let mut order: Vec<String> = Vec::new();
    let mut last: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
    for (date, type_, amount_base, from, to) in rows {
        balance += signed_effect(type_, *amount_base, from.as_deref(), to.as_deref(), account_id);
        let key = bucket_key(*date, period);
        if !last.contains_key(&key) {
            order.push(key.clone());
        }
        last.insert(key, balance);
    }
    order
        .into_iter()
        .map(|key| serde_json::json!({"bucket": key, "balance": last[&key]}))
        .collect()
}

/// One live account's running balance, bucketed; `None` when there is no such
/// account.
pub fn account_balance(conn: &Connection, account_id: &str, period: &str) -> rusqlite::Result<Option<Vec<Value>>> {
    let Some(opening) = opening_balance(conn, account_id)? else {
        return Ok(None);
    };
    let mut stmt = conn.prepare(
        "SELECT date, type, amount_base, account_id, to_account_id FROM transactions \
         WHERE deleted_at IS NULL AND (account_id = ?1 OR to_account_id = ?1) \
         ORDER BY date ASC",
    )?;
    let rows: Vec<BalanceRow> = stmt
        .query_map(params![account_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .filter_map(|r| r.ok())
        .collect();
    Ok(Some(running_balance_series(opening, &rows, account_id, period)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(year: i32, month: u32, day: u32) -> i64 {
        chrono::NaiveDate::from_ymd_opt(year, month, day)
            .unwrap()
            .and_hms_opt(12, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis()
    }

    #[test]
    fn bucket_key_uses_monday_start_weeks() {
        // 2024-01-10 is a Wednesday; its week starts Monday 2024-01-08.
        assert_eq!(bucket_key(ms(2024, 1, 10), "day"), "2024-01-10");
        assert_eq!(bucket_key(ms(2024, 1, 10), "week"), "2024-01-08");
        assert_eq!(bucket_key(ms(2024, 1, 10), "month"), "2024-01-01");
        // A Monday is its own week-start.
        assert_eq!(bucket_key(ms(2024, 1, 8), "week"), "2024-01-08");
        // A Sunday belongs to the week that started the preceding Monday.
        assert_eq!(bucket_key(ms(2024, 1, 14), "week"), "2024-01-08");
    }

    /// 00:30 on Monday 2024-04-01 in UTC+2 is still Sunday 31 March in UTC:
    /// the day, the week and the month all differ.
    #[test]
    fn bucket_key_uses_the_local_day_after_midnight() {
        let tz = chrono::FixedOffset::east_opt(2 * 3600).unwrap();
        let at = chrono::DateTime::parse_from_rfc3339("2024-04-01T00:30:00+02:00")
            .unwrap()
            .timestamp_millis();
        assert_eq!(bucket_key_in(&tz, at, "day"), "2024-04-01");
        assert_eq!(bucket_key_in(&tz, at, "week"), "2024-04-01");
        assert_eq!(bucket_key_in(&tz, at, "month"), "2024-04-01");
        assert_eq!(bucket_key_in(&chrono::Utc, at, "day"), "2024-03-31");
    }

    /// The one piece of real accounting logic in this plan: a transfer's
    /// `account_id` is the source and `to_account_id` is the destination, and
    /// `amount_base` is always a positive magnitude, so the sign has to come
    /// from which side of the transfer this account is on. Get that backwards
    /// and every balance after the first transfer is wrong.
    #[test]
    fn running_balance_series_handles_transfers() {
        let day1 = ms(2024, 1, 8);
        let day2 = ms(2024, 1, 9);
        let rows: Vec<BalanceRow> = vec![
            // Day 1: +50 income, then -30 out via transfer to a2.
            (day1, "income".to_string(), 50.0, Some("a1".to_string()), None),
            (day1, "transfer".to_string(), 30.0, Some("a1".to_string()), Some("a2".to_string())),
            // Day 2: -20 expense, then +40 in via transfer from a3.
            (day2, "expense".to_string(), 20.0, Some("a1".to_string()), None),
            (day2, "transfer".to_string(), 40.0, Some("a3".to_string()), Some("a1".to_string())),
        ];
        let series = running_balance_series(100.0, &rows, "a1", "day");
        assert_eq!(series.len(), 2, "{series:?}");
        assert_eq!(series[0]["bucket"], "2024-01-08");
        assert_eq!(series[0]["balance"], 120.0, "100 + 50 - 30");
        assert_eq!(series[1]["bucket"], "2024-01-09");
        assert_eq!(series[1]["balance"], 140.0, "120 - 20 + 40");
    }

    #[test]
    fn running_balance_series_keeps_only_the_last_balance_per_bucket() {
        // Two changes land in the same day/week/month bucket; the chart
        // should show where the balance ended up, not every intermediate step.
        let day = ms(2024, 1, 8);
        let rows: Vec<BalanceRow> = vec![
            (day, "income".to_string(), 10.0, Some("a1".to_string()), None),
            (day, "expense".to_string(), 4.0, Some("a1".to_string()), None),
        ];
        let series = running_balance_series(0.0, &rows, "a1", "month");
        assert_eq!(series.len(), 1);
        assert_eq!(series[0]["balance"], 6.0);
    }

    #[test]
    fn account_balance_matches_hand_computed_running_balance() {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        conn.execute(
            "INSERT INTO accounts (id, name, type, opening_balance, created_at, updated_at) VALUES ('a1','Checking','bank',100,1000,1000)",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO accounts (id, name, type, opening_balance, created_at, updated_at) VALUES ('a2','Savings','bank',0,1000,1000)",
            [],
        ).unwrap();
        let day1 = ms(2024, 1, 8);
        let day2 = ms(2024, 1, 9);
        conn.execute(
            "INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, account_id, to_account_id, date, created_at, updated_at) VALUES ('t1','income',50,'EUR',50,1,'a1',NULL,?1,1000,1000)",
            params![day1],
        ).unwrap();
        conn.execute(
            "INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, account_id, to_account_id, date, created_at, updated_at) VALUES ('t2','transfer',30,'EUR',30,1,'a1','a2',?1,1000,1000)",
            params![day2],
        ).unwrap();
        conn.execute(
            "INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, account_id, to_account_id, date, created_at, updated_at) VALUES ('t3','expense',20,'EUR',20,1,'a1',NULL,?1,1000,1000)",
            params![day2],
        ).unwrap();
        // Hand-computed: 100 opening + 50 income - 30 transferred out - 20 expense = 100.
        let series = account_balance(&conn, "a1", "day").unwrap().unwrap();
        assert_eq!(series.last().unwrap()["balance"], 100.0, "{series:?}");
        // The receiving side of the transfer must see its own +30.
        let series_a2 = account_balance(&conn, "a2", "day").unwrap().unwrap();
        assert_eq!(series_a2.last().unwrap()["balance"], 30.0, "{series_a2:?}");
    }

    #[test]
    fn category_totals_matches_hand_summed_check() {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        let day = ms(2024, 1, 8);
        conn.execute(
            "INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, category, date, created_at, updated_at) VALUES ('t1','expense',10,'EUR',10,1,'Groceries',?1,1000,1000)",
            params![day],
        ).unwrap();
        conn.execute(
            "INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, category, date, created_at, updated_at) VALUES ('t2','expense',5,'EUR',5,1,'Groceries',?1,1000,1000)",
            params![day],
        ).unwrap();
        conn.execute(
            "INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, category, date, created_at, updated_at) VALUES ('t3','expense',7,'EUR',7,1,NULL,?1,1000,1000)",
            params![day],
        ).unwrap();
        // Income must not count as spending.
        conn.execute(
            "INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, category, date, created_at, updated_at) VALUES ('t4','income',1000,'EUR',1000,1,'Salary',?1,1000,1000)",
            params![day],
        ).unwrap();
        let totals = category_totals(&conn, "day").unwrap();
        let groceries = totals.iter().find(|r| r["category"] == "Groceries").unwrap();
        assert_eq!(groceries["total"], 15.0, "{totals:?}");
        let uncategorized = totals.iter().find(|r| r["category"] == "Uncategorized").unwrap();
        assert_eq!(uncategorized["total"], 7.0, "{totals:?}");
        assert!(
            totals.iter().all(|r| r["category"] != "Salary"),
            "income leaked into spending-by-category: {totals:?}"
        );
    }

    #[test]
    fn exercise_progression_skips_sets_without_weight() {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at) VALUES ('e1','Bench','weightlifting',1000,1000)", []).unwrap();
        conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at) VALUES ('e2','Plank','bodyweight',1000,1000)", []).unwrap();
        conn.execute("INSERT INTO workouts (id, name, date, created_at, updated_at) VALUES ('w1','Push',1000,1000,1000)", []).unwrap();
        conn.execute("INSERT INTO workout_exercises (id, workout_id, exercise_id, sort_order, updated_at) VALUES ('we1','w1','e1',0,1000)", []).unwrap();
        conn.execute("INSERT INTO workout_exercises (id, workout_id, exercise_id, sort_order, updated_at) VALUES ('we2','w1','e2',1,1000)", []).unwrap();
        // Planned 80kg/8, but actually did 85kg/6 -- actual must win.
        conn.execute("INSERT INTO exercise_sets (id, workout_exercise_id, set_number, reps, weight_kg, actual_reps, actual_weight_kg, updated_at) VALUES ('s1','we1',1,8,80,6,85,1000)", []).unwrap();
        // A plank set: no weight planned or done -- must be skipped, not zeroed.
        conn.execute("INSERT INTO exercise_sets (id, workout_exercise_id, set_number, updated_at) VALUES ('s2','we2',1,1000)", []).unwrap();
        let bench = exercise_progression(&conn, "e1").unwrap();
        assert_eq!(bench.len(), 1);
        assert_eq!(bench[0]["weightKg"], 85.0);
        assert_eq!(bench[0]["reps"], 6);
        let plank = exercise_progression(&conn, "e2").unwrap();
        assert!(plank.is_empty(), "bodyweight set should be skipped: {plank:?}");
    }

    #[test]
    fn exercise_volume_rebuckets_by_month() {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        conn.execute("INSERT INTO exercises (id, name, exercise_type, created_at, updated_at) VALUES ('e1','Bench','weightlifting',1000,1000)", []).unwrap();
        let week1 = ms(2024, 1, 1);
        let week3 = ms(2024, 1, 15);
        conn.execute("INSERT INTO workouts (id, name, date, created_at, updated_at) VALUES ('w1','Push',?1,1000,1000)", params![week1]).unwrap();
        conn.execute("INSERT INTO workouts (id, name, date, created_at, updated_at) VALUES ('w2','Push',?1,1000,1000)", params![week3]).unwrap();
        conn.execute("INSERT INTO workout_exercises (id, workout_id, exercise_id, sort_order, updated_at) VALUES ('we1','w1','e1',0,1000)", []).unwrap();
        conn.execute("INSERT INTO workout_exercises (id, workout_id, exercise_id, sort_order, updated_at) VALUES ('we2','w2','e1',0,1000)", []).unwrap();
        // 100kg x 10 = 1000 each workout.
        conn.execute("INSERT INTO exercise_sets (id, workout_exercise_id, set_number, reps, weight_kg, updated_at) VALUES ('s1','we1',1,10,100,1000)", []).unwrap();
        conn.execute("INSERT INTO exercise_sets (id, workout_exercise_id, set_number, reps, weight_kg, updated_at) VALUES ('s2','we2',1,10,100,1000)", []).unwrap();

        let by_week = exercise_volume(&conn, "week").unwrap();
        assert_eq!(by_week.len(), 2, "two different weeks: {by_week:?}");

        let by_month = exercise_volume(&conn, "month").unwrap();
        assert_eq!(by_month.len(), 1, "same month should collapse to one bar: {by_month:?}");
        assert_eq!(by_month[0]["volumeKg"], 2000.0);
    }

    #[test]
    fn nutrition_calories_day_bucket_is_daily_total() {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        conn.execute("INSERT INTO foods (id, name, created_at, updated_at) VALUES ('f1','Oats',1000,1000)", []).unwrap();
        let day = ms(2024, 1, 8);
        conn.execute("INSERT INTO meals (id, name, eaten_at, created_at, updated_at) VALUES ('m1','Breakfast',?1,1000,1000)", params![day]).unwrap();
        conn.execute("INSERT INTO meals (id, name, eaten_at, created_at, updated_at) VALUES ('m2','Lunch',?1,1000,1000)", params![day]).unwrap();
        conn.execute("INSERT INTO meal_foods (id, meal_id, food_id, amount, calories, protein, carbs, fat, updated_at) VALUES ('mf1','m1','f1',100,300,10,40,8,1000)", []).unwrap();
        conn.execute("INSERT INTO meal_foods (id, meal_id, food_id, amount, calories, protein, carbs, fat, updated_at) VALUES ('mf2','m2','f1',100,500,20,60,15,1000)", []).unwrap();
        let totals = nutrition_calories(&conn, "day").unwrap();
        assert_eq!(totals.len(), 1);
        // A day bucket averages over exactly that day, so it is the sum.
        assert_eq!(totals[0]["calories"], 800.0, "{totals:?}");
    }

    #[test]
    fn nutrition_calories_averages_logged_days_per_bucket() {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        conn.execute("INSERT INTO foods (id, name, created_at, updated_at) VALUES ('f1','Oats',1000,1000)", []).unwrap();
        // 2024-01-08 is a Monday (see `bucket_key_uses_monday_start_weeks`).
        let meal = |id: &str, day: u32, calories: f64| {
            conn.execute(
                "INSERT INTO meals (id, name, eaten_at, created_at, updated_at) VALUES (?1,'Meal',?2,1000,1000)",
                params![format!("meal{id}"), ms(2024, 1, day)],
            ).unwrap();
            conn.execute(
                "INSERT INTO meal_foods (id, meal_id, food_id, amount, calories, protein, carbs, fat, updated_at) VALUES (?1,?2,'f1',100,?3,0,0,0,1000)",
                params![id, format!("meal{id}"), calories],
            ).unwrap();
        };
        meal("mf1", 8, 800.0);
        meal("mf2", 9, 400.0);
        meal("mf3", 10, 200.0);

        let week = nutrition_calories(&conn, "week").unwrap();
        assert_eq!(week.len(), 1, "same week: {week:?}");
        // Mean of the three logged days -- NOT sum/7 and NOT sum over the week.
        assert_eq!(week[0]["calories"], (800.0 + 400.0 + 200.0) / 3.0, "{week:?}");

        let month = nutrition_calories(&conn, "month").unwrap();
        assert_eq!(month.len(), 1, "same month: {month:?}");
        assert_eq!(month[0]["calories"], (800.0 + 400.0 + 200.0) / 3.0, "{month:?}");
    }

    #[test]
    fn nutrition_macros_average_per_bucket_too() {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        conn.execute("INSERT INTO foods (id, name, created_at, updated_at) VALUES ('f1','Oats',1000,1000)", []).unwrap();
        let insert = |id: &str, day: u32, protein: f64, carbs: f64, fat: f64| {
            conn.execute(
                "INSERT INTO meals (id, name, eaten_at, created_at, updated_at) VALUES (?1,'Meal',?2,1000,1000)",
                params![format!("meal{id}"), ms(2024, 1, day)],
            ).unwrap();
            conn.execute(
                "INSERT INTO meal_foods (id, meal_id, food_id, amount, calories, protein, carbs, fat, updated_at) VALUES (?1,?2,'f1',100,0,?3,?4,?5,1000)",
                params![id, format!("meal{id}"), protein, carbs, fat],
            ).unwrap();
        };
        insert("mf1", 8, 100.0, 200.0, 50.0);
        insert("mf2", 9, 50.0, 100.0, 25.0);

        let macros = nutrition_macros(&conn, "week").unwrap();
        assert_eq!(macros.len(), 1, "{macros:?}");
        assert_eq!(macros[0]["protein"], 75.0, "{macros:?}");
        assert_eq!(macros[0]["carbs"], 150.0, "{macros:?}");
        assert_eq!(macros[0]["fat"], 37.5, "{macros:?}");
    }
}
