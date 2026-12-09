//! Ingredients, foods (recipes), meals, stores and body metrics.
//!
//! A food is a named collection of ingredients with amounts, and carries **no
//! nutrition of its own**. Every number is derived from
//! foods -> food_ingredients -> ingredients on read, so an ingredient edit is
//! visible in every food built from it with nothing to recompute or invalidate.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::pricing;
use crate::rows::{column_exists, field, sub_rows, table_exists};

/// Every ingredient by name, with its pictures and recent prices.
pub fn ingredients(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, sodium_per100g, \
         fiber_per100g, sugar_per100g, is_archived, brand, barcode, created_at FROM ingredients ORDER BY name LIMIT 1000",
    )?;
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        String,
        String,
        f64,
        f64,
        f64,
        f64,
        Option<f64>,
        Option<f64>,
        Option<f64>,
        i64,
        Option<String>,
        Option<String>,
        i64,
    )> = stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
                r.get(9)?,
                r.get(10)?,
                r.get(11)?,
                r.get(12)?,
            ))
        })?
        .filter_map(|r| r.ok())
        .collect();
    // The receipt a price came from (server migration v17), for the back link.
    let price_receipt = if table_exists(conn, "receipt_line_matches") {
        "(SELECT m.receipt_id FROM receipt_line_matches m WHERE m.ingredient_price_id = ingredient_prices.id LIMIT 1)"
    } else {
        "NULL"
    };
    let mut pictures_stmt =
        conn.prepare("SELECT id, image_path, sort_order FROM ingredient_pictures WHERE ingredient_id=?1 ORDER BY sort_order")?;
    // package_grams is what turns a price into a comparable cost-per-100g;
    // source_url is the optional "where I saw this" link.
    let mut prices_stmt = conn.prepare(&format!(
        "SELECT id, store_id, price, currency_code, package_grams, recorded_at, source_url, {price_receipt} \
         FROM ingredient_prices WHERE ingredient_id=?1 AND deleted_at IS NULL ORDER BY recorded_at DESC LIMIT 100"
    ))?;
    let mut out = Vec::new();
    for (id, name, cal, prot, carb, fat, sod, fib, sug, arch, brand, barcode, created) in rows {
        let pics: Vec<Value> = pictures_stmt
            .query_map([&id], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "imagePath": r.get::<_, String>(1)?,
                    "sortOrder": r.get::<_, i64>(2)?,
                }))
            })?
            .filter_map(|r| r.ok())
            .collect();
        let prices: Vec<Value> = prices_stmt
            .query_map([&id], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "storeId": r.get::<_, String>(1)?,
                    "price": r.get::<_, f64>(2)?,
                    "currencyCode": r.get::<_, String>(3)?,
                    "packageGrams": r.get::<_, Option<f64>>(4)?,
                    "recordedAt": r.get::<_, i64>(5)?,
                    "sourceUrl": r.get::<_, Option<String>>(6)?,
                    "receiptId": r.get::<_, Option<String>>(7)?,
                }))
            })?
            .filter_map(|r| r.ok())
            .collect();
        out.push(json!({
            "id": id, "name": name,
            "calories_per100g": cal, "protein_per100g": prot, "carbs_per100g": carb, "fat_per100g": fat,
            "sodium_per100g": sod, "fiber_per100g": fib, "sugar_per100g": sug,
            "is_archived": arch != 0, "brand": brand, "barcode": barcode, "createdAt": created,
            "pictures": pics, "prices": prices,
        }));
    }
    Ok(out)
}

/// An ingredient in the shape `POST /ingredients` expects.
///
/// Includes the pictures and prices sub-tables, because the endpoint upserts all
/// three: sending empty lists would wipe them.
pub fn ingredient_for_push(conn: &Connection, id: &str) -> rusqlite::Result<Option<Value>> {
    let Some(mut out) = conn
        .query_row(
            "SELECT id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g,
                    sodium_per100g, fiber_per100g, sugar_per100g, is_archived, brand, barcode, created_at
             FROM ingredients WHERE id = ?1 AND deleted_at IS NULL",
            params![id],
            |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "name": r.get::<_, String>(1)?,
                    "caloriesPer100g": r.get::<_, f64>(2)?,
                    "proteinPer100g": r.get::<_, f64>(3)?,
                    "carbsPer100g": r.get::<_, f64>(4)?,
                    "fatPer100g": r.get::<_, f64>(5)?,
                    "sodiumPer100g": r.get::<_, Option<f64>>(6)?,
                    "fiberPer100g": r.get::<_, Option<f64>>(7)?,
                    "sugarPer100g": r.get::<_, Option<f64>>(8)?,
                    "isArchived": r.get::<_, i64>(9)? != 0,
                    "brand": r.get::<_, Option<String>>(10)?,
                    "barcode": r.get::<_, Option<String>>(11)?,
                    "createdAt": r.get::<_, i64>(12)?,
                }))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };

    // The push endpoint wants camelCase (`IngredientPicturePush` and
    // `IngredientPricePush` require `imagePath`/`storeId`/etc), so the raw
    // column names are remapped.
    let pictures: Vec<Value> = sub_rows(
        conn,
        "ingredient_pictures",
        "ingredient_id",
        id,
        &["id", "image_path", "sort_order", "created_at"],
        "ingredientId",
    )
    .into_iter()
    .map(|p| {
        json!({
            "id": field(&p, "id"),
            "ingredientId": field(&p, "ingredientId"),
            "imagePath": field(&p, "image_path"),
            "sortOrder": field(&p, "sort_order"),
            "createdAt": field(&p, "created_at"),
        })
    })
    .collect();
    let prices: Vec<Value> = sub_rows(
        conn,
        "ingredient_prices",
        "ingredient_id",
        id,
        &["id", "store_id", "price", "currency_code", "package_grams", "recorded_at", "source_url"],
        "ingredientId",
    )
    .into_iter()
    .map(|p| {
        json!({
            "id": field(&p, "id"),
            "ingredientId": field(&p, "ingredientId"),
            "storeId": field(&p, "store_id"),
            "price": field(&p, "price"),
            "currencyCode": field(&p, "currency_code"),
            "packageGrams": field(&p, "package_grams"),
            "recordedAt": field(&p, "recorded_at"),
            "sourceUrl": field(&p, "source_url"),
        })
    })
    .collect();
    if let Some(obj) = out.as_object_mut() {
        obj.insert("pictures".into(), Value::Array(pictures));
        obj.insert("prices".into(), Value::Array(prices));
    }
    Ok(Some(out))
}

/// Whether `id` names a live, unarchived ingredient: what a food may be built
/// from.
pub fn is_usable_ingredient(conn: &Connection, id: &str) -> bool {
    conn.query_row(
        "SELECT count(*) FROM ingredients WHERE id=?1 AND is_archived=0 AND deleted_at IS NULL",
        params![id],
        |r| r.get::<_, i64>(0),
    )
    .unwrap_or(0)
        > 0
}

/// Every ingredient's price-per-100g for the `period` containing `at_ms`,
/// plus the derived price-per-gram of `nutrient` ("protein" | "carbs" | "fat"
/// | "sodium" | "fiber" | "sugar"). Rows with no price data for the period, or
/// no figure for the chosen nutrient, are omitted rather than shown as a
/// misleading zero. Sorted cheapest-per-nutrient-gram first.
pub fn nutrient_price_comparison(
    conn: &Connection,
    base: &str,
    period: pricing::Period,
    nutrient: &str,
    at_ms: i64,
) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, protein_per100g, carbs_per100g, fat_per100g, sodium_per100g, fiber_per100g, sugar_per100g
         FROM ingredients WHERE deleted_at IS NULL AND is_archived = 0 ORDER BY name",
    )?;
    #[allow(clippy::type_complexity)]
    let rows: Vec<(String, String, Option<f64>, Option<f64>, Option<f64>, Option<f64>, Option<f64>, Option<f64>)> = stmt
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
        })?
        .collect::<rusqlite::Result<_>>()?;

    let mut out = Vec::new();
    for (id, name, protein, carbs, fat, sodium, fiber, sugar) in rows {
        let Ok(Some(price_per_100g)) = pricing::price_per_100g_for_period(conn, &id, base, period, at_ms) else {
            continue;
        };
        let nutrient_per_100g = match nutrient {
            "protein" => protein,
            "carbs" => carbs,
            "fat" => fat,
            "sodium" => sodium,
            "fiber" => fiber,
            "sugar" => sugar,
            _ => None,
        };
        let Some(per_gram) = pricing::price_per_nutrient_gram(price_per_100g, nutrient_per_100g) else {
            continue;
        };
        out.push(json!({
            "ingredientId": id,
            "name": name,
            "pricePer100g": price_per_100g,
            "pricePerNutrientGram": per_gram,
            "currencyCode": base,
        }));
    }
    out.sort_by(|a, b| {
        let av = a["pricePerNutrientGram"].as_f64().unwrap_or(f64::MAX);
        let bv = b["pricePerNutrientGram"].as_f64().unwrap_or(f64::MAX);
        av.partial_cmp(&bv).unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(out)
}

/// The live stores by name, with what identifies them and how much points at
/// them.
pub fn stores(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    // What identifies a store (server migration v16), or NULLs on a database
    // the server has not migrated yet. Deleted stores stay out of the list.
    let migrated = column_exists(conn, "stores", "tax_id");
    let details = [
        "brand", "legal_name", "country", "tax_id", "tax_id_kind", "vat_number", "address", "city", "postcode",
        "website", "details_source",
    ];
    let columns = if migrated {
        details.join(", ")
    } else {
        details.iter().map(|_| "NULL").collect::<Vec<_>>().join(", ")
    };
    let receipts = if migrated {
        "(SELECT COUNT(*) FROM receipts r WHERE r.store_id = s.id AND r.deleted_at IS NULL)"
    } else {
        "0"
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT s.id, s.name, s.created_at, {receipts},
                (SELECT COUNT(*) FROM ingredient_prices p WHERE p.store_id = s.id AND p.deleted_at IS NULL),
                {columns}
         FROM stores s WHERE s.deleted_at IS NULL ORDER BY s.name"
    ))?;
    let rows = stmt
        .query_map([], |r| {
            let mut row = json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "createdAt": r.get::<_, i64>(2)?,
                "receiptCount": r.get::<_, i64>(3)?,
                "priceCount": r.get::<_, i64>(4)?,
            });
            for (i, column) in details.iter().enumerate() {
                let camel: String = column
                    .split('_')
                    .enumerate()
                    .map(|(j, w)| if j == 0 { w.to_string() } else { w[..1].to_uppercase() + &w[1..] })
                    .collect();
                row[camel] = json!(r.get::<_, Option<String>>(5 + i)?);
            }
            Ok(row)
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// The latest live meals with what was logged in each.
pub fn meals(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare("SELECT id, name, eaten_at, created_at FROM meals WHERE deleted_at IS NULL ORDER BY eaten_at DESC LIMIT 200")?;
    let meals: Vec<(String, String, i64, i64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .filter_map(|r| r.ok())
        .collect();
    // Logged foods with their frozen portion snapshot, and the food name
    // joined live so a rename shows up in an old meal without its numbers
    // moving.
    let mut foods_stmt = conn.prepare(
        "SELECT mf.id, mf.food_id, f.name, mf.amount, mf.calories, mf.protein, mf.carbs, mf.fat \
         FROM meal_foods mf LEFT JOIN foods f ON f.id = mf.food_id \
         WHERE mf.meal_id = ?1 AND mf.deleted_at IS NULL",
    )?;
    let mut out = Vec::new();
    for (id, name, eaten, created) in meals {
        let foods: Vec<Value> = foods_stmt
            .query_map([&id], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "foodId": r.get::<_, String>(1)?,
                    "foodName": r.get::<_, Option<String>>(2)?,
                    "amount": r.get::<_, f64>(3)?,
                    "calories": r.get::<_, f64>(4)?,
                    "protein": r.get::<_, f64>(5)?,
                    "carbs": r.get::<_, f64>(6)?,
                    "fat": r.get::<_, f64>(7)?,
                }))
            })?
            .filter_map(|r| r.ok())
            .collect();
        out.push(json!({"id": id, "name": name, "eatenAt": eaten, "createdAt": created, "foods": foods}));
    }
    Ok(out)
}

/// The latest body measurements.
pub fn body_metrics(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt =
        conn.prepare("SELECT id, date, weight_kg, height_cm, created_at FROM body_metrics ORDER BY date DESC LIMIT 500")?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "date": r.get::<_, i64>(1)?,
                "weightKg": r.get::<_, Option<f64>>(2)?,
                "heightCm": r.get::<_, Option<f64>>(3)?,
                "createdAt": r.get::<_, i64>(4)?,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// The live per-100g profile of a food, derived from its composition.
///
/// `None` when the food cannot be resolved: no composition, no weight in it, or
/// a part whose ingredient row is missing. That last case matters — summing the
/// parts that happen to be present would report a confident number for a recipe
/// that is really missing an ingredient, and would drop those parts from the
/// weight denominator, inflating the rest.
pub fn food_nutrition(conn: &Connection, food_id: &str) -> rusqlite::Result<Option<Value>> {
    let mut stmt = conn.prepare(
        "SELECT fi.amount, i.calories_per100g, i.protein_per100g, i.carbs_per100g, \
         i.fat_per100g, i.sodium_per100g, i.fiber_per100g, i.sugar_per100g \
         FROM food_ingredients fi JOIN ingredients i ON i.id = fi.ingredient_id \
         WHERE fi.food_id = ?1 AND fi.deleted_at IS NULL",
    )?;
    #[allow(clippy::type_complexity)]
    let rows: Vec<(f64, f64, f64, f64, f64, Option<f64>, Option<f64>, Option<f64>)> = stmt
        .query_map([food_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
        })?
        .collect::<rusqlite::Result<_>>()?;

    // Every part must be present. An inner join would silently shorten the list.
    let parts: i64 = conn.query_row(
        "SELECT count(*) FROM food_ingredients WHERE food_id = ?1 AND deleted_at IS NULL",
        [food_id],
        |r| r.get(0),
    )?;
    if rows.is_empty() || rows.len() as i64 != parts {
        return Ok(None);
    }

    // Cooking changes the batch's mass, not its calories, so the final weight
    // is the denominator. NULL (legacy recipes) means the raw sum.
    let cooked_weight: Option<f64> =
        conn.query_row("SELECT cooked_weight FROM foods WHERE id = ?1", [food_id], |r| r.get(0))?;

    let mut total_amount = 0.0;
    let (mut cal, mut prot, mut carb, mut fat) = (0.0, 0.0, 0.0, 0.0);
    let (mut sod, mut fib, mut sug) = (0.0, 0.0, 0.0);
    // The columns are NOT NULL and zero-defaulted, so a component that omits
    // one contributes a real zero rather than leaving the total undefined.
    for (amount, c, p, cb, f, s, fb, sg) in rows {
        total_amount += amount;
        cal += c * amount;
        prot += p * amount;
        carb += cb * amount;
        fat += f * amount;
        sod += s.unwrap_or(0.0) * amount;
        fib += fb.unwrap_or(0.0) * amount;
        sug += sg.unwrap_or(0.0) * amount;
    }
    if total_amount <= 0.0 {
        return Ok(None);
    }

    // Each term is already an absolute amount (per-100g x amount), so dividing
    // by the denominator lands directly on a per-100g figure. A non-positive
    // cooked weight is treated as unset, matching the phone's resolver.
    let denominator = match cooked_weight {
        Some(w) if w > 0.0 => w,
        _ => total_amount,
    };
    let f = 1.0 / denominator;
    Ok(Some(json!({
        "caloriesPer100g": cal * f,
        "proteinPer100g": prot * f,
        "carbsPer100g": carb * f,
        "fatPer100g": fat * f,
        "sodiumPer100g": sod * f,
        "fiberPer100g": fib * f,
        "sugarPer100g": sug * f,
        "totalAmount": denominator,
    })))
}

/// Every live food by name, with its composition and resolved nutrition.
/// Ingredients mirrored as foods (`i:` ids) are not recipes and stay out.
pub fn foods(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, created_at, archived_at, cooked_weight FROM foods \
         WHERE deleted_at IS NULL AND id NOT LIKE 'i:%' ORDER BY name",
    )?;
    let rows: Vec<(String, String, i64, Option<i64>, Option<f64>)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .filter_map(|r| r.ok())
        .collect();
    // Parts come back ordered by ingredient name: there is no stored sort
    // order, because the order carries no meaning.
    let mut parts_stmt = conn.prepare(
        "SELECT fi.ingredient_id, fi.amount, i.name FROM food_ingredients fi \
         JOIN ingredients i ON i.id = fi.ingredient_id \
         WHERE fi.food_id = ?1 AND fi.deleted_at IS NULL ORDER BY i.name",
    )?;
    let mut out = Vec::new();
    for (id, name, created_at, archived_at, cooked_weight) in rows {
        let components: Vec<Value> = parts_stmt
            .query_map([&id], |r| {
                Ok(json!({
                    "ingredientId": r.get::<_, String>(0)?,
                    "amount": r.get::<_, f64>(1)?,
                    "name": r.get::<_, String>(2)?,
                }))
            })?
            .filter_map(|r| r.ok())
            .collect();
        out.push(json!({
            "id": id, "name": name, "createdAt": created_at,
            "archivedAt": archived_at, "cookedWeight": cooked_weight,
            "components": components,
            "nutrition": food_nutrition(conn, &id)?,
        }));
    }
    Ok(out)
}

/// A food in the shape `POST /foods` expects, with its composition included.
pub fn food_for_push(conn: &Connection, id: &str) -> rusqlite::Result<Option<Value>> {
    let Some(mut food) = conn
        .query_row(
            "SELECT id, name, created_at, archived_at, cooked_weight FROM foods WHERE id=?1 AND deleted_at IS NULL",
            params![id],
            |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "name": r.get::<_, String>(1)?,
                    "createdAt": r.get::<_, i64>(2)?,
                    "archivedAt": r.get::<_, Option<i64>>(3)?,
                    "cookedWeight": r.get::<_, Option<f64>>(4)?,
                }))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    // `food_id` is not part of a component payload; the list is scoped by it.
    let components: Vec<Value> =
        sub_rows(conn, "food_ingredients", "food_id", id, &["ingredient_id", "amount"], "food_id")
            .into_iter()
            .map(|p| json!({ "ingredientId": field(&p, "ingredient_id"), "amount": field(&p, "amount") }))
            .collect();
    if let Some(obj) = food.as_object_mut() {
        obj.insert("components".into(), Value::Array(components));
    }
    Ok(Some(food))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meals_leaves_out_deleted_ones() {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        conn.execute_batch(
            "INSERT INTO meals (id, name, eaten_at, created_at, updated_at, deleted_at) VALUES
             ('live', '', 1, 1, 1, NULL), ('gone', '', 2, 1, 2, 2);",
        )
        .unwrap();
        let listed = meals(&conn).unwrap();
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0]["id"], "live");
    }
}
