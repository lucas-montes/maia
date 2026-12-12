//! Energy over a range of days, for the desktop's Overview chart: what was
//! eaten and its trend, weight and its trend, BMR and TDEE worked out the way
//! the phone does, an observed TDEE from intake against the weight trend,
//! workouts and their burn, and money spent. context/energy.md.
//!
//! BMR and TDEE use the phone's values (its pushed `profile`) with the phone's
//! equations, activity factors and fallbacks, so the desktop and the phone show
//! the same figure. The activity factor already covers exercise, so workout
//! burn is shown and never added.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Days, NaiveDate, TimeZone};
use rusqlite::{Connection, params};
use serde::Serialize;

use crate::overview::{
    Nutrients, day_of, done_workouts, energy as workout_energy, latest_weight, start_of,
};

/// The phone's fallbacks for what has not been measured or set
/// (`calorie_inputs.dart`).
const FALLBACK_WEIGHT_KG: f64 = 70.0;
const FALLBACK_HEIGHT_CM: f64 = 170.0;
const FALLBACK_AGE: i64 = 30;
const FALLBACK_SEX: &str = "male";
/// An unset activity level is moderate on the phone, not sedentary.
const FALLBACK_ACTIVITY: &str = "moderate";

/// Share of the gap to each new weigh-in the weight trend moves by.
const WEIGHT_SMOOTHING: f64 = 0.1;
const KCAL_PER_KG: f64 = 7700.0;
/// The intake trend: logged days among the last 7, at least 4 of them.
const TREND_DAYS: u64 = 7;
const TREND_LEAST: usize = 4;
/// The observed TDEE: logged days among the last 28, at least 21 of them, with
/// a weigh-in in the first and in the last week of it.
const OBSERVED_DAYS: u64 = 28;
const OBSERVED_LEAST: usize = 21;
const OBSERVED_EDGE_DAYS: u64 = 7;

/// The phone's `ActivityLevel` multipliers.
pub fn activity_factor(level: &str) -> Option<f64> {
    match level {
        "sedentary" => Some(1.2),
        "light" => Some(1.375),
        "moderate" => Some(1.55),
        "active" => Some(1.725),
        "veryActive" => Some(1.9),
        _ => None,
    }
}

/// Mifflin–St Jeor: 10w + 6.25h − 5a, +5 for men and −161 for women.
pub fn mifflin_st_jeor(sex: &str, weight_kg: f64, height_cm: f64, age: i64) -> f64 {
    let base = 10.0 * weight_kg + 6.25 * height_cm - 5.0 * age as f64;
    if sex == "female" {
        base - 161.0
    } else {
        base + 5.0
    }
}

/// Katch–McArdle: 370 + 21.6 × lean mass. The phone uses it when body fat is
/// tracked and set.
pub fn katch_mcardle(weight_kg: f64, body_fat_percent: f64) -> f64 {
    370.0 + 21.6 * weight_kg * (1.0 - body_fat_percent / 100.0)
}

/// What the phone pushed; see `maia::handlers::push::ProfileFields`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub age: Option<i64>,
    pub age_set_at: Option<i64>,
    pub sex: Option<String>,
    pub body_fat_percent: Option<f64>,
    pub track_body_fat: bool,
    pub activity_level: Option<String>,
    pub updated_at: i64,
}

/// The profile the phone last pushed; `None` before the first push, or on a
/// database from before the table (v31).
pub fn profile(conn: &Connection) -> Option<Profile> {
    conn.query_row(
        "SELECT age, age_set_at, sex, body_fat_percent, track_body_fat, activity_level, updated_at FROM profile WHERE id = 1",
        [],
        |r| {
            Ok(Profile {
                age: r.get(0)?,
                age_set_at: r.get(1)?,
                sex: r.get(2)?,
                body_fat_percent: r.get(3)?,
                track_body_fat: r.get(4)?,
                activity_level: r.get(5)?,
                updated_at: r.get(6)?,
            })
        },
    )
    .ok()
}

/// What BMR and TDEE are worked out from, for the page to say.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Basis {
    /// False until the phone has pushed its profile.
    pub from_phone: bool,
    /// Today, grown from the age the phone was given.
    pub age: i64,
    pub sex: String,
    pub height_cm: f64,
    pub activity_level: String,
    pub activity_factor: f64,
    /// `mifflinStJeor` or `katchMcArdle`.
    pub formula: String,
    /// The inputs that were not measured or set, filled with the phone's
    /// fallbacks: `age`, `sex`, `height`, `weight`.
    pub assumed: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Day {
    pub day: NaiveDate,
    /// Null when nothing was logged: a gap, never a fast.
    pub eaten: Option<Nutrients>,
    /// Calories of the logged days among the last 7; today joins once it is over.
    pub intake_trend: Option<f64>,
    /// The day's last weigh-in.
    pub weight_kg: Option<f64>,
    /// Smoothed weigh-ins, carried over days without one; null before the first.
    pub weight_trend: Option<f64>,
    pub bmr: f64,
    /// BMR × the phone's activity factor.
    pub tdee: f64,
    /// Intake over the last 28 days less the weight trend's change at 7,700
    /// kcal a kg; null with too little logged or no weigh-ins at both ends.
    pub observed_tdee: Option<f64>,
    pub workouts: Vec<WorkoutDone>,
    /// Expenses in the base currency.
    pub spent: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkoutDone {
    pub name: String,
    pub kcal: f64,
    /// Part of it could not be estimated (no MET, no time).
    pub partial: bool,
    /// Reps × kg of the done sets.
    pub volume_kg: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timeline {
    /// Both included.
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub today: NaiveDate,
    pub basis: Basis,
    pub days: Vec<Day>,
}

/// Every day from `from` (or the first day with a meal, weigh-in or workout)
/// to `to`, both included.
pub fn timeline<Tz: TimeZone>(
    conn: &Connection,
    from: Option<NaiveDate>,
    to: NaiveDate,
    now: &DateTime<Tz>,
) -> rusqlite::Result<Timeline> {
    let tz = now.timezone();
    let today = now.date_naive();
    let from = match from {
        Some(day) => day,
        None => first_day(conn, &tz)?.unwrap_or(to),
    }
    .min(to);
    // The trends look back before `from`.
    let history = from - Days::new(OBSERVED_DAYS + TREND_DAYS);
    let after = to + Days::new(1);

    let eaten = eaten_by_day(conn, &tz, history, after)?;
    let weigh_ins = weigh_ins_by_day(conn, &tz)?;
    let spent = spent_by_day(conn, &tz, from, after)?;
    let p = profile(conn);
    let height = latest_height(conn);
    let any_weight = latest_weight(conn);

    // The weight trend from the first weigh-in on, through `to`.
    let mut trend: BTreeMap<NaiveDate, f64> = BTreeMap::new();
    if let Some((&first, _)) = weigh_ins.iter().next() {
        let mut t = weigh_ins[&first];
        for day in first.iter_days().take_while(|d| *d <= to) {
            if let Some(w) = weigh_ins.get(&day) {
                t += WEIGHT_SMOOTHING * (w - t);
            }
            trend.insert(day, t);
        }
    }

    let sex = p.as_ref().and_then(|p| p.sex.clone());
    let level = p.as_ref().and_then(|p| p.activity_level.clone());
    let factor = level.as_deref().and_then(activity_factor).unwrap_or(1.55);
    let katch = p
        .as_ref()
        .and_then(|p| p.track_body_fat.then_some(p.body_fat_percent).flatten());
    let age_on = |day: NaiveDate| -> i64 {
        let Some(age) = p.as_ref().and_then(|p| p.age) else {
            return FALLBACK_AGE;
        };
        let since = p
            .as_ref()
            .and_then(|p| p.age_set_at)
            .map(|ms| day_of(&tz, ms));
        let years = since.map_or(0, |s| (day - s).num_days().max(0) * 4 / 1461);
        age + years
    };
    let bmr_on = |day: NaiveDate| -> f64 {
        let weight = trend
            .get(&day)
            .copied()
            .or(any_weight)
            .unwrap_or(FALLBACK_WEIGHT_KG);
        match katch {
            Some(fat) => katch_mcardle(weight, fat),
            None => mifflin_st_jeor(
                sex.as_deref().unwrap_or(FALLBACK_SEX),
                weight,
                height.unwrap_or(FALLBACK_HEIGHT_CM),
                age_on(day),
            ),
        }
    };

    // Today is not over: its trends are yesterday's.
    let last_whole = |day: NaiveDate| {
        if day >= today {
            today - Days::new(1)
        } else {
            day
        }
    };
    let intake_trend = |day: NaiveDate| -> Option<f64> {
        let end = last_whole(day);
        let logged: Vec<f64> = (0..TREND_DAYS)
            .filter_map(|i| eaten.get(&(end - Days::new(i))).map(|n| n.calories))
            .collect();
        (logged.len() >= TREND_LEAST).then(|| logged.iter().sum::<f64>() / logged.len() as f64)
    };
    let observed = |day: NaiveDate| -> Option<f64> {
        let end = last_whole(day);
        let start = end - Days::new(OBSERVED_DAYS - 1);
        let logged: Vec<f64> = start
            .iter_days()
            .take(OBSERVED_DAYS as usize)
            .filter_map(|d| eaten.get(&d).map(|n| n.calories))
            .collect();
        if logged.len() < OBSERVED_LEAST {
            return None;
        }
        let weighed = |from: NaiveDate| {
            from.iter_days()
                .take(OBSERVED_EDGE_DAYS as usize)
                .any(|d| weigh_ins.contains_key(&d))
        };
        if !weighed(start) || !weighed(end - Days::new(OBSERVED_EDGE_DAYS - 1)) {
            return None;
        }
        let change = trend.get(&end)? - trend.get(&start)?;
        let mean = logged.iter().sum::<f64>() / logged.len() as f64;
        Some(mean - change * KCAL_PER_KG / (OBSERVED_DAYS - 1) as f64)
    };

    let mut workouts: HashMap<NaiveDate, Vec<WorkoutDone>> = HashMap::new();
    let names = workout_names(conn, start_of(&tz, from), start_of(&tz, after))?;
    for (id, w) in done_workouts(conn, start_of(&tz, from), None)? {
        let day = day_of(&tz, w.date);
        if day > to {
            continue;
        }
        let weight = trend.get(&day).copied().or(any_weight);
        let (kcal, partial) = workout_energy(&w, weight);
        workouts.entry(day).or_default().push(WorkoutDone {
            name: names
                .get(&id)
                .cloned()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| "Workout".into()),
            kcal,
            partial,
            volume_kg: w.volume_kg,
        });
    }

    let days = from
        .iter_days()
        .take_while(|d| *d <= to)
        .map(|day| {
            let bmr = bmr_on(day);
            let mut done = workouts.remove(&day).unwrap_or_default();
            done.sort_by(|a, b| a.name.cmp(&b.name));
            Day {
                day,
                eaten: eaten.get(&day).cloned(),
                intake_trend: intake_trend(day),
                weight_kg: weigh_ins.get(&day).copied(),
                weight_trend: trend.get(&day).copied(),
                bmr,
                tdee: bmr * factor,
                observed_tdee: observed(day),
                workouts: done,
                spent: spent.get(&day).copied().unwrap_or(0.0),
            }
        })
        .collect();

    let mut assumed = Vec::new();
    if p.as_ref().and_then(|p| p.age).is_none() && katch.is_none() {
        assumed.push("age".to_string());
    }
    if sex.is_none() && katch.is_none() {
        assumed.push("sex".to_string());
    }
    if height.is_none() && katch.is_none() {
        assumed.push("height".to_string());
    }
    if any_weight.is_none() {
        assumed.push("weight".to_string());
    }
    Ok(Timeline {
        basis: Basis {
            from_phone: p.is_some(),
            age: age_on(today),
            sex: sex.clone().unwrap_or_else(|| FALLBACK_SEX.into()),
            height_cm: height.unwrap_or(FALLBACK_HEIGHT_CM),
            activity_level: level
                .filter(|l| activity_factor(l).is_some())
                .unwrap_or_else(|| FALLBACK_ACTIVITY.into()),
            activity_factor: factor,
            formula: if katch.is_some() {
                "katchMcArdle"
            } else {
                "mifflinStJeor"
            }
            .into(),
            assumed,
        },
        from,
        to,
        today,
        days,
    })
}

/// The first day with a meal, a weigh-in or a workout.
fn first_day<Tz: TimeZone>(conn: &Connection, tz: &Tz) -> rusqlite::Result<Option<NaiveDate>> {
    let first: Option<i64> = conn.query_row(
        "SELECT MIN(t) FROM ( \
           SELECT MIN(eaten_at) AS t FROM meals WHERE deleted_at IS NULL \
           UNION ALL SELECT MIN(date) FROM body_metrics WHERE deleted_at IS NULL AND weight_kg IS NOT NULL \
           UNION ALL SELECT MIN(date) FROM workouts WHERE deleted_at IS NULL)",
        [],
        |r| r.get(0),
    )?;
    Ok(first.map(|ms| day_of(tz, ms)))
}

fn eaten_by_day<Tz: TimeZone>(
    conn: &Connection,
    tz: &Tz,
    from: NaiveDate,
    until: NaiveDate,
) -> rusqlite::Result<HashMap<NaiveDate, Nutrients>> {
    let mut stmt = conn.prepare(
        "SELECT m.eaten_at, mf.calories, mf.protein, mf.carbs, mf.fat FROM meal_foods mf \
         JOIN meals m ON m.id = mf.meal_id \
         WHERE mf.deleted_at IS NULL AND m.deleted_at IS NULL AND m.eaten_at >= ?1 AND m.eaten_at < ?2",
    )?;
    let mut by_day: HashMap<NaiveDate, Nutrients> = HashMap::new();
    let mut rows = stmt.query(params![start_of(tz, from), start_of(tz, until)])?;
    while let Some(r) = rows.next()? {
        let n = by_day.entry(day_of(tz, r.get(0)?)).or_default();
        n.calories += r.get::<_, f64>(1)?;
        n.protein += r.get::<_, f64>(2)?;
        n.carbs += r.get::<_, f64>(3)?;
        n.fat += r.get::<_, f64>(4)?;
    }
    Ok(by_day)
}

/// Every weigh-in, the last of each day.
fn weigh_ins_by_day<Tz: TimeZone>(
    conn: &Connection,
    tz: &Tz,
) -> rusqlite::Result<BTreeMap<NaiveDate, f64>> {
    let mut stmt = conn.prepare("SELECT date, weight_kg FROM body_metrics WHERE deleted_at IS NULL AND weight_kg IS NOT NULL ORDER BY date")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)))?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (ms, kg) = row?;
        out.insert(day_of(tz, ms), kg);
    }
    Ok(out)
}

fn latest_height(conn: &Connection) -> Option<f64> {
    conn.query_row(
        "SELECT height_cm FROM body_metrics WHERE deleted_at IS NULL AND height_cm IS NOT NULL ORDER BY date DESC LIMIT 1",
        [],
        |r| r.get(0),
    )
    .ok()
}

fn workout_names(
    conn: &Connection,
    from: i64,
    until: i64,
) -> rusqlite::Result<HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT id, COALESCE(name, '') FROM workouts WHERE deleted_at IS NULL AND date >= ?1 AND date < ?2")?;
    let rows = stmt.query_map(params![from, until], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

fn spent_by_day<Tz: TimeZone>(
    conn: &Connection,
    tz: &Tz,
    from: NaiveDate,
    until: NaiveDate,
) -> rusqlite::Result<HashMap<NaiveDate, f64>> {
    let mut stmt = conn.prepare(
        "SELECT date, amount_base FROM transactions \
         WHERE type = 'expense' AND is_draft = 0 AND deleted_at IS NULL AND date >= ?1 AND date < ?2",
    )?;
    let mut by_day: HashMap<NaiveDate, f64> = HashMap::new();
    let mut rows = stmt.query(params![start_of(tz, from), start_of(tz, until)])?;
    while let Some(r) = rows.next()? {
        *by_day.entry(day_of(tz, r.get(0)?)).or_default() += r.get::<_, f64>(1)?;
    }
    Ok(by_day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    const TODAY: (i32, u32, u32) = (2026, 12, 11);

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }
    fn today() -> NaiveDate {
        day(TODAY.0, TODAY.1, TODAY.2)
    }
    fn ms(d: NaiveDate, hour: u32) -> i64 {
        d.and_hms_opt(hour, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis()
    }
    fn now() -> DateTime<Utc> {
        today().and_hms_opt(18, 0, 0).unwrap().and_utc()
    }

    /// The server's own schema, so the queries are checked against real columns.
    fn db() -> maia::db::DbConnection {
        let conn = maia::db::init_memory().unwrap().get().unwrap();
        conn.execute(
            "INSERT INTO foods (id, name, created_at, updated_at) VALUES ('f', 'Food', 1, 1)",
            [],
        )
        .unwrap();
        conn
    }

    fn eat(conn: &Connection, d: NaiveDate, kcal: f64) {
        let id = format!("m{d}");
        conn.execute(
            "INSERT INTO meals (id, name, eaten_at, created_at) VALUES (?1, '', ?2, 1)",
            params![id, ms(d, 12)],
        )
        .unwrap();
        // 25 g protein, 50 g carbs, the rest fat.
        conn.execute(
            "INSERT INTO meal_foods (id, meal_id, food_id, amount, calories, protein, carbs, fat) VALUES (?1, ?1, 'f', 100, ?2, 25, 50, ?3)",
            params![id, kcal, (kcal - 300.0) / 9.0],
        )
        .unwrap();
    }
    fn weigh(conn: &Connection, d: NaiveDate, kg: f64) {
        conn.execute(
            "INSERT INTO body_metrics (id, date, weight_kg, height_cm, created_at, updated_at) VALUES (?1, ?2, ?3, 180, 1, 1)",
            params![format!("b{d}"), ms(d, 7), kg],
        )
        .unwrap();
    }
    fn set_profile(conn: &Connection, age: i64, set_on: NaiveDate, level: &str) {
        conn.execute(
            "INSERT INTO profile (id, age, age_set_at, sex, track_body_fat, activity_level, updated_at) VALUES (1, ?1, ?2, 'male', 0, ?3, 1)",
            params![age, ms(set_on, 9), level],
        )
        .unwrap();
    }

    #[test]
    fn the_formulas_are_the_phones() {
        assert_eq!(mifflin_st_jeor("male", 80.0, 180.0, 34), 1760.0);
        assert_eq!(mifflin_st_jeor("female", 80.0, 180.0, 34), 1594.0);
        assert!((katch_mcardle(80.0, 20.0) - 1752.4).abs() < 1e-9);
        assert_eq!(activity_factor("light"), Some(1.375));
        assert_eq!(activity_factor("veryActive"), Some(1.9));
        assert_eq!(activity_factor("athlete"), None);
    }

    #[test]
    fn without_a_profile_the_phones_fallbacks_are_used_and_said() {
        let conn = db();
        let t = timeline(&conn, Some(today()), today(), &now()).unwrap();
        assert!(!t.basis.from_phone);
        assert_eq!(t.basis.activity_level, "moderate");
        assert_eq!(t.basis.assumed, ["age", "sex", "height", "weight"]);
        let d = &t.days[0];
        // 70 kg, 170 cm, 30 years, male.
        assert_eq!(d.bmr, mifflin_st_jeor("male", 70.0, 170.0, 30));
        assert!((d.tdee - d.bmr * 1.55).abs() < 1e-9);
        assert_eq!(d.eaten, None);
    }

    #[test]
    fn the_profile_sets_tdee_and_its_age_grows_with_time() {
        let conn = db();
        weigh(&conn, today(), 80.0);
        set_profile(&conn, 34, day(2024, 12, 1), "light");
        let t = timeline(&conn, Some(today()), today(), &now()).unwrap();
        assert!(t.basis.from_phone);
        assert_eq!(t.basis.age, 36);
        assert!(t.basis.assumed.is_empty());
        let d = &t.days[0];
        assert_eq!(d.bmr, mifflin_st_jeor("male", 80.0, 180.0, 36));
        assert!((d.tdee - d.bmr * 1.375).abs() < 1e-9);
    }

    #[test]
    fn the_intake_trend_needs_four_logged_days_and_waits_for_today_to_end() {
        let conn = db();
        let d = |n: u64| today() - Days::new(n);
        for (n, kcal) in [(1, 2000.0), (2, 2200.0), (3, 2400.0), (6, 1800.0)] {
            eat(&conn, d(n), kcal);
        }
        eat(&conn, today(), 500.0);
        let t = timeline(&conn, Some(d(4)), today(), &now()).unwrap();
        let by: HashMap<NaiveDate, &Day> = t.days.iter().map(|x| (x.day, x)).collect();
        // Today: the 7 days to yesterday, its own 500 kcal left out.
        assert_eq!(
            by[&today()].intake_trend,
            Some((2000.0 + 2200.0 + 2400.0 + 1800.0) / 4.0)
        );
        assert_eq!(by[&today()].eaten.as_ref().unwrap().calories, 500.0);
        // Four days ago only two days were logged in its last 7.
        assert_eq!(by[&d(4)].intake_trend, None);
        assert_eq!(by[&d(4)].eaten, None);
    }

    #[test]
    fn the_observed_tdee_follows_intake_and_the_weight_trend() {
        let conn = db();
        let start = today() - Days::new(40);
        for (i, d) in start.iter_days().take_while(|d| *d < today()).enumerate() {
            // A day in 6 is not logged; still 21 or more of every 28.
            if i % 6 != 5 {
                eat(&conn, d, 2000.0);
            }
            if i % 3 == 0 {
                weigh(&conn, d, 80.0 - 0.03 * i as f64);
            }
        }
        let t = timeline(
            &conn,
            Some(today() - Days::new(1)),
            today() - Days::new(1),
            &now(),
        )
        .unwrap();
        let end = today() - Days::new(1);
        let first = end - Days::new(27);
        let all = timeline(&conn, Some(first), end, &now()).unwrap();
        let change =
            all.days.last().unwrap().weight_trend.unwrap() - all.days[0].weight_trend.unwrap();
        let expected = 2000.0 - change * 7700.0 / 27.0;
        let got = t.days[0].observed_tdee.unwrap();
        assert!((got - expected).abs() < 1e-6, "{got} vs {expected}");
        // Losing weight on 2,000 kcal means burning more than that.
        assert!(got > 2000.0);
        // Ten days in there is not enough logged yet.
        let early = timeline(
            &conn,
            Some(start + Days::new(10)),
            start + Days::new(10),
            &now(),
        )
        .unwrap();
        assert_eq!(early.days[0].observed_tdee, None);
    }

    #[test]
    fn workouts_and_spending_land_on_their_days_and_all_time_starts_with_the_data() {
        let conn = db();
        let d = today() - Days::new(2);
        weigh(&conn, d, 80.0);
        conn.execute_batch(&format!(
            "INSERT INTO exercises (id, name, exercise_type, met, created_at, updated_at) VALUES ('run', 'Run', 'cardio', 10.0, 1, 1);
             INSERT INTO workouts (id, name, date, created_at) VALUES ('w1', 'Run 8 km', {date}, 1);
             INSERT INTO workout_exercises (id, workout_id, exercise_id, sort_order) VALUES ('we1', 'w1', 'run', 0);
             INSERT INTO exercise_sets (id, workout_exercise_id, set_number, actual_duration_minutes, actual_distance_meters) VALUES ('s1', 'we1', 1, 45, 8000);
             INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, date, created_at, is_draft) VALUES
                 ('t1', 'expense', 1, 'EUR', 12.5, 1, {date}, 1, 0), ('t2', 'expense', 1, 'EUR', 7.5, 1, {date}, 1, 0),
                 ('t3', 'income', 1, 'EUR', 100, 1, {date}, 1, 0), ('t4', 'expense', 1, 'EUR', 50, 1, {date}, 1, 1);",
            date = ms(d, 9)
        ))
        .unwrap();
        let t = timeline(&conn, None, today(), &now()).unwrap();
        assert_eq!(t.from, d);
        assert_eq!(t.days.len(), 3);
        let first = &t.days[0];
        // MET 10 × 80 kg × 0.75 h.
        assert_eq!(
            first.workouts,
            [WorkoutDone {
                name: "Run 8 km".into(),
                kcal: 600.0,
                partial: false,
                volume_kg: 0.0
            }]
        );
        assert_eq!(first.spent, 20.0);
        assert_eq!(t.days[1].workouts, []);
        assert_eq!(t.days[1].weight_trend, Some(80.0));
        assert_eq!(t.days[1].weight_kg, None);
    }
}
