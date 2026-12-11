//! What the desktop's Food pages show beyond the plain rows of `nutrition`:
//! every meal with what it cost, each recipe with its cost and when it was last
//! eaten, and each ingredient's price per 100 g in a period.
//!
//! Costs follow [`pricing::meal_cost_estimate`]: grams eaten times the price per
//! 100 g of the latest month at or before the meal that has one. A food or meal
//! whose ingredients have no price at all has no cost (`None`), never a zero;
//! one that is only partly priced says so with `complete: false`.

use std::collections::HashMap;

use rusqlite::{Connection, params};
use serde_json::{Value, json};

use crate::nutrition;
use crate::pricing::{self, MEAL_COST_LOOKBACK_MONTHS, Period};

const DAY_MS: i64 = 24 * 3600 * 1000;

/// Each ingredient's price per 100 g in a month, looked up once per call.
struct Prices<'a> {
    conn: &'a Connection,
    base: &'a str,
    months: HashMap<(String, i64), Option<f64>>,
}

impl<'a> Prices<'a> {
    fn new(conn: &'a Connection, base: &'a str) -> Self {
        Self {
            conn,
            base,
            months: HashMap::new(),
        }
    }

    fn per_100g(&mut self, ingredient: &str, at: i64) -> rusqlite::Result<Option<f64>> {
        let key = (ingredient.to_string(), Period::Month.bounds(at).0);
        if let Some(found) = self.months.get(&key) {
            return Ok(*found);
        }
        let found = pricing::nearest_period_price(
            self.conn,
            ingredient,
            self.base,
            Period::Month,
            at,
            MEAL_COST_LOOKBACK_MONTHS,
        )?;
        self.months.insert(key, found);
        Ok(found)
    }
}

/// What part of something was paid for: the sum of what has a price, whether
/// anything had one, and whether everything did.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cost {
    total: f64,
    priced: bool,
    complete: bool,
}

impl Cost {
    const NONE: Cost = Cost {
        total: 0.0,
        priced: false,
        complete: true,
    };

    fn add(self, other: Cost) -> Cost {
        Cost {
            total: self.total + other.total,
            priced: self.priced || other.priced,
            complete: self.complete && other.complete,
        }
    }

    fn json(self) -> (Value, bool) {
        (
            if self.priced {
                json!(self.total)
            } else {
                Value::Null
            },
            self.priced && self.complete,
        )
    }
}

/// `amount` grams of a food eaten at `at`.
fn food_cost(prices: &mut Prices, food_id: &str, amount: f64, at: i64) -> rusqlite::Result<Cost> {
    let Some(parts) = pricing::food_components(prices.conn, food_id)? else {
        return Ok(Cost {
            complete: false,
            ..Cost::NONE
        });
    };
    let mut cost = Cost::NONE;
    for (ingredient, fraction) in parts {
        cost = cost.add(match prices.per_100g(&ingredient, at)? {
            Some(price) => Cost {
                total: amount * fraction * price / 100.0,
                priced: true,
                complete: true,
            },
            None => Cost {
                complete: false,
                ..Cost::NONE
            },
        });
    }
    Ok(cost)
}

/// Every live meal, latest first, with what was logged in it and what each part
/// and the whole cost. A logged food is a recipe, or an ingredient the phone
/// logged on its own (a food whose id is `i:` and the ingredient's).
pub fn meals(conn: &Connection, base: &str) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, eaten_at FROM meals WHERE deleted_at IS NULL ORDER BY eaten_at DESC",
    )?;
    let meals: Vec<(String, Option<String>, i64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    // The numbers were frozen when the meal was logged; the name is read live,
    // so a renamed food shows its new name.
    let mut foods_stmt = conn.prepare(
        "SELECT mf.id, mf.food_id, f.name, mf.amount, mf.calories, mf.protein, mf.carbs, mf.fat \
         FROM meal_foods mf LEFT JOIN foods f ON f.id = mf.food_id \
         WHERE mf.meal_id = ?1 AND mf.deleted_at IS NULL ORDER BY mf.calories DESC",
    )?;
    let mut prices = Prices::new(conn, base);
    let mut out = Vec::with_capacity(meals.len());
    for (id, name, eaten_at) in meals {
        #[allow(clippy::type_complexity)]
        let rows: Vec<(String, String, Option<String>, f64, f64, f64, f64, f64)> = foods_stmt
            .query_map([&id], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut total = Cost::NONE;
        let mut foods = Vec::with_capacity(rows.len());
        for (row_id, food_id, food_name, amount, calories, protein, carbs, fat) in rows {
            let cost = food_cost(&mut prices, &food_id, amount, eaten_at)?;
            total = total.add(cost);
            let (cost, complete) = cost.json();
            let ingredient = food_id.strip_prefix("i:").map(str::to_string);
            foods.push(json!({
                "id": row_id,
                "foodId": food_id,
                "kind": if ingredient.is_some() { "ingredient" } else { "recipe" },
                "itemId": ingredient.unwrap_or_else(|| food_id.clone()),
                "name": food_name,
                "amount": amount,
                "calories": calories,
                "protein": protein,
                "carbs": carbs,
                "fat": fat,
                "cost": cost,
                "costComplete": complete,
            }));
        }
        let (cost, complete) = total.json();
        out.push(json!({ "id": id, "name": name, "eatenAt": eaten_at, "foods": foods, "cost": cost, "costComplete": complete }));
    }
    Ok(out)
}

/// Every recipe as [`nutrition::foods`] has it, and what it costs at `now`: each
/// part's cost, the cost per 100 g of the finished dish, how often it was eaten
/// in the 30 days before `now`, and when it was last eaten.
pub fn recipes(conn: &Connection, base: &str, now: i64) -> rusqlite::Result<Vec<Value>> {
    let mut ingredient = conn.prepare(
        "SELECT calories_per100g, protein_per100g, carbs_per100g, fat_per100g FROM ingredients WHERE id = ?1",
    )?;
    let mut eaten = conn.prepare(
        "SELECT MAX(m.eaten_at), \
                COUNT(CASE WHEN m.eaten_at >= ?2 THEN 1 END), \
                COALESCE(SUM(CASE WHEN m.eaten_at >= ?2 THEN mf.amount END), 0) \
         FROM meal_foods mf JOIN meals m ON m.id = mf.meal_id \
         WHERE mf.food_id = ?1 AND mf.deleted_at IS NULL AND m.deleted_at IS NULL AND m.eaten_at <= ?3",
    )?;
    let mut prices = Prices::new(conn, base);
    let mut out = nutrition::foods(conn)?;
    for food in &mut out {
        let id = food["id"].as_str().unwrap_or_default().to_string();
        let mut total = Cost::NONE;
        let mut raw = 0.0;
        if let Some(parts) = food["components"].as_array_mut() {
            for part in parts {
                let ingredient_id = part["ingredientId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                let amount = part["amount"].as_f64().unwrap_or(0.0);
                raw += amount;
                let per_100g: Option<(f64, f64, f64, f64)> = ingredient
                    .query_row([&ingredient_id], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                    })
                    .ok();
                let cost = match prices.per_100g(&ingredient_id, now)? {
                    Some(price) => Cost {
                        total: amount * price / 100.0,
                        priced: true,
                        complete: true,
                    },
                    None => Cost {
                        complete: false,
                        ..Cost::NONE
                    },
                };
                total = total.add(cost);
                let (cost, _) = cost.json();
                if let Some(obj) = part.as_object_mut() {
                    obj.insert("cost".into(), cost);
                    if let Some((kcal, protein, carbs, fat)) = per_100g {
                        let share = amount / 100.0;
                        obj.insert("calories".into(), json!(kcal * share));
                        obj.insert("protein".into(), json!(protein * share));
                        obj.insert("carbs".into(), json!(carbs * share));
                        obj.insert("fat".into(), json!(fat * share));
                    }
                }
            }
        }
        // The finished dish weighs what the scale said after cooking; a recipe
        // without that weight is its raw total.
        let batch = food["cookedWeight"]
            .as_f64()
            .filter(|w| *w > 0.0)
            .unwrap_or(raw);
        let (last, times, grams): (Option<i64>, i64, f64) = eaten
            .query_row(params![id, now - 30 * DAY_MS, now], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?;
        let (cost, complete) = total.json();
        if let Some(obj) = food.as_object_mut() {
            obj.insert("rawWeight".into(), json!(raw));
            obj.insert("batchWeight".into(), json!(batch));
            obj.insert("cost".into(), cost);
            obj.insert(
                "costPer100g".into(),
                if total.priced && batch > 0.0 {
                    json!(total.total / batch * 100.0)
                } else {
                    Value::Null
                },
            );
            obj.insert("costComplete".into(), json!(complete));
            obj.insert("lastEaten".into(), json!(last));
            obj.insert("timesEaten30d".into(), json!(times));
            obj.insert("gramsEaten30d".into(), json!(grams));
        }
    }
    Ok(out)
}

/// What each ingredient cost per 100 g in the `period` that holds `at`, in the
/// base currency: what was paid over what was eaten, as the price comparison
/// works it out. Ingredients with no such price are left out.
pub fn period_prices(
    conn: &Connection,
    base: &str,
    period: Period,
    at: i64,
) -> rusqlite::Result<Vec<Value>> {
    let mut stmt =
        conn.prepare("SELECT id FROM ingredients WHERE deleted_at IS NULL AND is_archived = 0")?;
    let ids: Vec<String> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for id in ids {
        if let Some(price) = pricing::price_per_100g_for_period(conn, &id, base, period, at)? {
            out.push(json!({ "ingredientId": id, "pricePer100g": price }));
        }
    }
    Ok(out)
}

/// Grams of an ingredient eaten from `since` until `until`, in every food it is in.
pub fn grams_eaten(
    conn: &Connection,
    ingredient: &str,
    since: i64,
    until: i64,
) -> rusqlite::Result<f64> {
    pricing::total_grams_eaten(conn, ingredient, since, until)
}

#[cfg(test)]
mod tests {
    use super::*;

    const JUNE: i64 = 1_780_000_000_000; // 28 May 2026, well inside a month

    fn seed(conn: &Connection) {
        conn.execute_batch(
            "INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at)
               VALUES ('rice', 'Rice', 360, 7, 79, 1, 1, 1), ('salt', 'Salt', 0, 0, 0, 0, 1, 1);
             INSERT INTO stores (id, name, created_at, updated_at) VALUES ('s1', 'Store', 1, 1);
             INSERT INTO foods (id, name, created_at, updated_at, cooked_weight) VALUES ('bowl', 'Bowl', 1, 1, 300);
             INSERT INTO food_ingredients (food_id, ingredient_id, amount, updated_at) VALUES ('bowl', 'rice', 100, 1), ('bowl', 'salt', 2, 1);
             INSERT INTO foods (id, name, created_at, updated_at) VALUES ('i:rice', 'Rice', 1, 1);
             INSERT INTO food_ingredients (food_id, ingredient_id, amount, updated_at) VALUES ('i:rice', 'rice', 100, 1);",
        )
        .unwrap();
        // Paid 2.00 for rice in the month, and 400 g of it eaten: 0.50 per 100 g.
        conn.execute(
            "INSERT INTO ingredient_prices (id, ingredient_id, store_id, price, currency_code, recorded_at, created_at, updated_at)
             VALUES ('p1', 'rice', 's1', 2.0, 'EUR', ?1, 1, 1)",
            [JUNE],
        )
        .unwrap();
        for (id, food, amount, at) in [
            ("m1", "bowl", 300.0, JUNE),
            ("m2", "i:rice", 100.0, JUNE + DAY_MS),
        ] {
            conn.execute(
                "INSERT INTO meals (id, name, eaten_at, created_at, updated_at) VALUES (?1, '', ?2, 1, 1)",
                params![id, at],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO meal_foods (id, meal_id, food_id, amount, calories, protein, carbs, fat, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 100, 2, 20, 1, 1)",
                params![format!("{id}-f"), id, food, amount],
            )
            .unwrap();
        }
    }

    #[test]
    fn a_meal_costs_what_its_foods_do_and_says_when_part_has_no_price() {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        seed(&conn);
        let meals = meals(&conn, "EUR").unwrap();
        assert_eq!(meals.len(), 2);
        // Latest first: the rice eaten alone, an ingredient, fully priced.
        let rice = &meals[0];
        assert_eq!(rice["foods"][0]["kind"], "ingredient");
        assert_eq!(rice["foods"][0]["itemId"], "rice");
        let price = pricing::price_per_100g_for_period(&conn, "rice", "EUR", Period::Month, JUNE)
            .unwrap()
            .unwrap();
        assert!((rice["cost"].as_f64().unwrap() - price).abs() < 1e-9);
        assert_eq!(rice["costComplete"], true);
        // The bowl: the rice in it is priced, the salt is not.
        let bowl = &meals[1];
        assert_eq!(bowl["foods"][0]["kind"], "recipe");
        assert!((bowl["cost"].as_f64().unwrap() - price).abs() < 1e-9);
        assert_eq!(bowl["costComplete"], false);
        // The same numbers as the estimate the rest of the app uses.
        let estimate = pricing::meal_cost_estimate(&conn, "m1", "EUR")
            .unwrap()
            .unwrap();
        assert!((estimate.total_base - bowl["cost"].as_f64().unwrap()).abs() < 1e-9);
    }

    #[test]
    fn a_recipe_has_its_cost_per_100_g_and_when_it_was_eaten() {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        seed(&conn);
        let now = JUNE + 2 * DAY_MS;
        let recipes = recipes(&conn, "EUR", now).unwrap();
        assert_eq!(
            recipes.len(),
            1,
            "an ingredient logged alone is not a recipe"
        );
        let bowl = &recipes[0];
        let price = pricing::price_per_100g_for_period(&conn, "rice", "EUR", Period::Month, JUNE)
            .unwrap()
            .unwrap();
        assert!((bowl["cost"].as_f64().unwrap() - price).abs() < 1e-9);
        assert!((bowl["costPer100g"].as_f64().unwrap() - price / 3.0).abs() < 1e-9);
        assert_eq!(bowl["costComplete"], false);
        assert_eq!(bowl["batchWeight"], 300.0);
        assert_eq!(bowl["rawWeight"], 102.0);
        assert_eq!(bowl["components"][0]["calories"], 360.0);
        assert_eq!(bowl["lastEaten"], JUNE);
        assert_eq!(bowl["timesEaten30d"], 1);
        assert_eq!(bowl["gramsEaten30d"], 300.0);
        // Nothing after `now` counts, and a recipe never eaten has no date.
        let before = recipes_at(&conn, JUNE - DAY_MS);
        assert_eq!(before["lastEaten"], Value::Null);
        assert_eq!(before["timesEaten30d"], 0);
    }

    fn recipes_at(conn: &Connection, now: i64) -> Value {
        recipes(conn, "EUR", now).unwrap().remove(0)
    }

    #[test]
    fn period_prices_leave_out_what_has_none() {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        seed(&conn);
        let prices = period_prices(&conn, "EUR", Period::Month, JUNE).unwrap();
        assert_eq!(prices.len(), 1);
        assert_eq!(prices[0]["ingredientId"], "rice");
        assert!(grams_eaten(&conn, "rice", 0, i64::MAX).unwrap() > 0.0);
    }
}
