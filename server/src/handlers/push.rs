use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::{db, error::error_response, server::AppState};

#[derive(Serialize)]
pub struct SyncAck {
    pub server_time: i64,
}

#[derive(Deserialize)]
pub struct IngredientContribution {
    pub id: String,
    pub name: String,
    #[serde(rename = "caloriesPer100g")]
    pub calories_per100g: f64,
    #[serde(rename = "proteinPer100g")]
    pub protein_per100g: f64,
    #[serde(rename = "carbsPer100g")]
    pub carbs_per100g: f64,
    #[serde(rename = "fatPer100g")]
    pub fat_per100g: f64,
    #[serde(rename = "sodiumPer100g")]
    pub sodium_per100g: Option<f64>,
    #[serde(rename = "fiberPer100g")]
    pub fiber_per100g: Option<f64>,
    #[serde(rename = "sugarPer100g")]
    pub sugar_per100g: Option<f64>,
    #[serde(rename = "isArchived")]
    pub is_archived: bool,
    pub brand: Option<String>,
    pub barcode: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(default)]
    pub pictures: Vec<IngredientPicturePush>,
    #[serde(default)]
    pub prices: Vec<IngredientPricePush>,
    /// Recipe components, applied with replace semantics (see push_ingredient).
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Deserialize)]
pub struct IngredientPicturePush {
    pub id: String,
    #[serde(rename = "ingredientId")]
    pub ingredient_id: String,
    #[serde(rename = "imagePath")]
    pub image_path: String,
    #[serde(rename = "sortOrder")]
    pub sort_order: i64,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
}

#[derive(Deserialize)]
pub struct IngredientPricePush {
    pub id: String,
    #[serde(rename = "ingredientId")]
    pub ingredient_id: String,
    #[serde(rename = "storeId")]
    pub store_id: String,
    pub price: f64,
    #[serde(rename = "currencyCode")]
    pub currency_code: String,
    #[serde(rename = "packageGrams")]
    pub package_grams: Option<f64>,
    #[serde(rename = "recordedAt")]
    pub recorded_at: i64,
    /// Where this price was observed. Optional and defaulted like
    /// `package_grams` above: an older client that omits it means "unset",
    /// same as sending an explicit null.
    #[serde(rename = "sourceUrl", default)]
    pub source_url: Option<String>,
}

#[derive(Deserialize)]
pub struct WorkoutsPush {
    #[serde(default)]
    pub workouts: Vec<WorkoutPush>,
    #[serde(rename = "workoutExercises", default)]
    pub workout_exercises: Vec<WorkoutExercisePush>,
    #[serde(rename = "exerciseSets", default)]
    pub exercise_sets: Vec<ExerciseSetPush>,
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Deserialize)]
pub struct WorkoutPush {
    pub id: String,
    pub name: String,
    pub date: i64,
    #[serde(rename = "startedAt")]
    pub started_at: Option<i64>,
    #[serde(rename = "completedAt")]
    pub completed_at: Option<i64>,
    pub notes: Option<String>,
    #[serde(rename = "routineId")]
    pub routine_id: Option<String>,
    #[serde(rename = "templateId")]
    pub template_id: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    /// The phone's own tombstone state. The wire is authoritative for
    /// liveness: a soft-deleted row ships with its timestamp and re-arms the
    /// server tombstone, an alive row ships `null` and clears it.
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

#[derive(Deserialize)]
pub struct WorkoutExercisePush {
    pub id: String,
    #[serde(rename = "workoutId")]
    pub workout_id: String,
    #[serde(rename = "exerciseId")]
    pub exercise_id: String,
    #[serde(rename = "sortOrder")]
    pub sort_order: i64,
    pub notes: Option<String>,
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

#[derive(Deserialize)]
pub struct ExerciseSetPush {
    pub id: String,
    #[serde(rename = "workoutExerciseId")]
    pub workout_exercise_id: String,
    #[serde(rename = "setNumber")]
    pub set_number: i64,
    pub reps: Option<i64>,
    #[serde(rename = "weightKg")]
    pub weight_kg: Option<f64>,
    #[serde(rename = "restSeconds")]
    pub rest_seconds: Option<i64>,
    #[serde(rename = "actualReps")]
    pub actual_reps: Option<i64>,
    #[serde(rename = "actualWeightKg")]
    pub actual_weight_kg: Option<f64>,
    #[serde(rename = "actualRestSeconds")]
    pub actual_rest_seconds: Option<i64>,
    #[serde(rename = "completedAt")]
    pub completed_at: Option<i64>,
    #[serde(rename = "durationMinutes")]
    pub duration_minutes: Option<i64>,
    #[serde(rename = "distanceMeters")]
    pub distance_meters: Option<f64>,
    #[serde(rename = "actualDurationMinutes")]
    pub actual_duration_minutes: Option<i64>,
    #[serde(rename = "actualDistanceMeters")]
    pub actual_distance_meters: Option<f64>,
    pub notes: Option<String>,
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

#[derive(Deserialize)]
pub struct TemplatesPush {
    #[serde(rename = "workoutTemplates", default)]
    pub workout_templates: Vec<WorkoutTemplatePush>,
    #[serde(rename = "workoutTemplateExercises", default)]
    pub workout_template_exercises: Vec<WorkoutTemplateExercisePush>,
    #[serde(rename = "workoutTemplateSets", default)]
    pub workout_template_sets: Vec<WorkoutTemplateSetPush>,
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Deserialize)]
pub struct WorkoutTemplatePush {
    pub id: String,
    pub name: String,
    pub notes: Option<String>,
    #[serde(rename = "startDate")]
    pub start_date: i64,
    pub recurrence: Option<String>,
    #[serde(rename = "excludedDates")]
    pub excluded_dates: Option<String>,
    #[serde(rename = "sourceRoutineId")]
    pub source_routine_id: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "updatedAt")]
    pub updated_at: i64,
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

#[derive(Deserialize)]
pub struct WorkoutTemplateExercisePush {
    pub id: String,
    #[serde(rename = "templateId")]
    pub template_id: String,
    #[serde(rename = "exerciseId")]
    pub exercise_id: String,
    #[serde(rename = "sortOrder")]
    pub sort_order: i64,
    pub notes: Option<String>,
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

#[derive(Deserialize)]
pub struct WorkoutTemplateSetPush {
    pub id: String,
    #[serde(rename = "templateExerciseId")]
    pub template_exercise_id: String,
    #[serde(rename = "setNumber")]
    pub set_number: i64,
    pub reps: Option<i64>,
    #[serde(rename = "weightKg")]
    pub weight_kg: Option<f64>,
    #[serde(rename = "restSeconds")]
    pub rest_seconds: Option<i64>,
    #[serde(rename = "durationMinutes")]
    pub duration_minutes: Option<i64>,
    #[serde(rename = "distanceMeters")]
    pub distance_meters: Option<f64>,
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

/// An ingredient's values as its history shows them; `None` when there is no
/// such ingredient.
pub(crate) fn ingredient_values(
    conn: &rusqlite::Connection,
    id: &str,
) -> Option<serde_json::Value> {
    conn.query_row(
        "SELECT json_object('name', name, 'brand', brand, 'barcode', barcode,
                'caloriesPer100g', calories_per100g, 'proteinPer100g', protein_per100g,
                'carbsPer100g', carbs_per100g, 'fatPer100g', fat_per100g,
                'sodiumPer100g', sodium_per100g, 'fiberPer100g', fiber_per100g,
                'sugarPer100g', sugar_per100g, 'archived', is_archived = 1,
                'deleted', deleted_at IS NOT NULL)
           FROM ingredients WHERE id = ?1",
        [id],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .and_then(|s| serde_json::from_str(&s).ok())
}

/// The user's change to an ingredient, from `before` to what it holds now:
/// `ingredient.created`, `ingredient.changed` or `ingredient.deleted`, and
/// nothing when it holds the same. `by` names where the values came from.
pub(crate) fn ingredient_changed(
    conn: &rusqlite::Connection,
    id: &str,
    before: Option<serde_json::Value>,
    by: Option<&str>,
    now: i64,
) -> rusqlite::Result<()> {
    let Some(after) = ingredient_values(conn, id) else {
        return Ok(());
    };
    if before.as_ref() == Some(&after) {
        return Ok(());
    }
    let deleted = |v: &serde_json::Value| {
        v["deleted"].as_bool().unwrap_or(false) || v["deleted"].as_i64() == Some(1)
    };
    let kind = match &before {
        None => "ingredient.created",
        Some(b) if !deleted(b) && deleted(&after) => "ingredient.deleted",
        Some(_) => "ingredient.changed",
    };
    let mut event =
        crate::events::Event::change(kind, "ingredients", id, crate::events::ActorKind::User)
            .after(after);
    if let Some(before) = before {
        event = event.before(before);
    }
    if let Some(by) = by {
        event = event.data(serde_json::json!({ "from": by }));
    }
    crate::events::publish(conn, &event, now)?;
    Ok(())
}

pub async fn push_ingredient(
    State(state): State<AppState>,
    Json(payload): Json<IngredientContribution>,
) -> impl IntoResponse {
    let server_time = db::server_time_ms();
    let conn = state.db.get().unwrap();
    let tx = conn.unchecked_transaction().unwrap();

    let before = ingredient_values(&tx, &payload.id);
    tx.execute(
        "INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, sodium_per100g, fiber_per100g, sugar_per100g, is_archived, brand, barcode, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, NULL) ON CONFLICT(id) DO UPDATE SET name=excluded.name, calories_per100g=excluded.calories_per100g, protein_per100g=excluded.protein_per100g, carbs_per100g=excluded.carbs_per100g, fat_per100g=excluded.fat_per100g, sodium_per100g=excluded.sodium_per100g, fiber_per100g=excluded.fiber_per100g, sugar_per100g=excluded.sugar_per100g, is_archived=excluded.is_archived, brand=excluded.brand, barcode=excluded.barcode, created_at=excluded.created_at, updated_at=excluded.updated_at WHERE ingredients.deleted_at IS NULL",
        rusqlite::params![
            payload.id,
            payload.name,
            payload.calories_per100g,
            payload.protein_per100g,
            payload.carbs_per100g,
            payload.fat_per100g,
            // Coerced rather than stored as NULL: sodium/fiber/sugar are
            // mandatory and zero-defaulted since v35, and an older client that
            // omits them means zero, not "unknown".
            payload.sodium_per100g.unwrap_or(0.0),
            payload.fiber_per100g.unwrap_or(0.0),
            payload.sugar_per100g.unwrap_or(0.0),
            if payload.is_archived { 1 } else { 0 },
            payload.brand,
            payload.barcode,
            payload.created_at,
            server_time
        ],
    )
    .unwrap();
    // An ingredient's derived wrapper (made when a meal first logs it) mirrors
    // its name, so a rename reaches old meals as it does on the phone.
    tx.execute(
        "UPDATE foods SET name=?1 WHERE id=?2",
        rusqlite::params![payload.name, format!("{DERIVED_FOOD_PREFIX}{}", payload.id)],
    )
    .unwrap();
    ingredient_changed(&tx, &payload.id, before, Some("phone"), server_time).unwrap();

    for pic in payload.pictures {
        tx.execute(
            "INSERT INTO ingredient_pictures (id, ingredient_id, image_path, sort_order, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL) ON CONFLICT(id) DO UPDATE SET ingredient_id=excluded.ingredient_id, image_path=excluded.image_path, sort_order=excluded.sort_order, created_at=excluded.created_at, updated_at=excluded.updated_at, deleted_at=NULL",
            rusqlite::params![pic.id, pic.ingredient_id, pic.image_path, pic.sort_order, pic.created_at, server_time],
        )
        .unwrap();
    }

    // The phone keeps copies of prices it pulled. A copy must not undo the
    // server: a price the server deleted (an undone receipt match) stays
    // deleted, and a price a receipt made is the receipt's, edited only from
    // its page. Both keep their row; a new id still inserts, unless the server
    // already has that ingredient's price at that store and moment.
    for price in payload.prices {
        tx.execute(
            "INSERT OR IGNORE INTO stores (id, name, created_at, updated_at) VALUES (?1, ?1, ?2, ?2)",
            rusqlite::params![price.store_id, server_time],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO ingredient_prices (id, ingredient_id, store_id, price, currency_code, package_grams, recorded_at, source_url, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?7, ?9, NULL) ON CONFLICT(id) DO UPDATE SET ingredient_id=excluded.ingredient_id, store_id=excluded.store_id, price=excluded.price, currency_code=excluded.currency_code, package_grams=excluded.package_grams, recorded_at=excluded.recorded_at, source_url=excluded.source_url, updated_at=excluded.updated_at WHERE ingredient_prices.deleted_at IS NULL AND NOT EXISTS (SELECT 1 FROM receipt_line_matches m WHERE m.ingredient_price_id = ingredient_prices.id) ON CONFLICT DO NOTHING",
            rusqlite::params![
                price.id,
                price.ingredient_id,
                price.store_id,
                price.price,
                price.currency_code,
                price.package_grams,
                price.recorded_at,
                price.source_url,
                server_time
            ],
        )
        .unwrap();
    }
    for id in payload.deleted {
        let before = ingredient_values(&tx, &id);
        let _ = tx.execute(
            "UPDATE ingredients SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
        ingredient_changed(&tx, &id, before, Some("phone"), server_time).unwrap();
        let _ = tx.execute(
            "UPDATE ingredient_pictures SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
        let _ = tx.execute(
            "UPDATE ingredient_prices SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
    }

    tx.commit().unwrap();
    Json(SyncAck { server_time })
}

/// Foods: a named recipe and the ingredients it is built from.
///
/// The composition arrives **nested inside each food**, which is what lets a
/// pull deliver a usable recipe in one request instead of making every client
/// fetch a second endpoint and stitch the join itself.
#[derive(Deserialize)]
pub struct FoodsPush {
    #[serde(default)]
    pub items: Vec<FoodPush>,
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Deserialize)]
pub struct FoodPush {
    pub id: String,
    pub name: String,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "archivedAt", default)]
    pub archived_at: Option<i64>,
    /// Final weight after cooking. Absent from older clients, so the upsert
    /// must not overwrite a stored value with NULL.
    #[serde(rename = "cookedWeight", default)]
    pub cooked_weight: Option<f64>,
    /// When the user marked the batch as finished. Null clears the mark, so
    /// unlike `cooked_weight` it is written as given.
    #[serde(rename = "finishedAt", default)]
    pub finished_at: Option<i64>,
    #[serde(default)]
    pub components: Vec<FoodComponentPush>,
}

/// One ingredient in a food, with the amount used. There is no id of its own:
/// the pair (food, ingredient) is the identity, which is what makes the same
/// ingredient twice in one food impossible rather than merely discouraged.
#[derive(Deserialize)]
pub struct FoodComponentPush {
    #[serde(rename = "ingredientId")]
    pub ingredient_id: String,
    pub amount: f64,
}

pub async fn push_foods(
    State(state): State<AppState>,
    Json(payload): Json<FoodsPush>,
) -> impl IntoResponse {
    let server_time = db::server_time_ms();
    let conn = state.db.get().unwrap();
    let tx = conn.unchecked_transaction().unwrap();

    for food in payload.items {
        tx.execute(
            "INSERT INTO foods (id, name, created_at, archived_at, updated_at, deleted_at, cooked_weight, finished_at) VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7) ON CONFLICT(id) DO UPDATE SET name=excluded.name, created_at=excluded.created_at, archived_at=excluded.archived_at, updated_at=excluded.updated_at, deleted_at=NULL, cooked_weight=COALESCE(excluded.cooked_weight, foods.cooked_weight), finished_at=excluded.finished_at",
            rusqlite::params![
                food.id,
                food.name,
                food.created_at,
                food.archived_at,
                server_time,
                food.cooked_weight,
                food.finished_at
            ],
        )
        .unwrap();

        // Replace semantics: the incoming list IS the recipe, so a part the
        // user removed disappears without needing a per-part tombstone.
        // Tombstoned rows are left alone so a deletion is never resurrected.
        tx.execute(
            "DELETE FROM food_ingredients WHERE food_id=?1 AND deleted_at IS NULL",
            rusqlite::params![food.id],
        )
        .unwrap();
        for component in food.components {
            // `PRAGMA foreign_keys` is ON and every execute() unwraps, so a
            // part referencing an ingredient this server has never seen would
            // abort the whole request. Clients pull ingredients before foods for
            // exactly this reason; skip as a safety net rather than 500.
            let known: i64 = tx
                .query_row(
                    "SELECT count(*) FROM ingredients WHERE id=?1 AND deleted_at IS NULL",
                    rusqlite::params![component.ingredient_id],
                    |r| r.get(0),
                )
                .unwrap();
            if known == 0 {
                continue;
            }
            tx.execute(
                "INSERT INTO food_ingredients (food_id, ingredient_id, amount, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, NULL) ON CONFLICT(food_id, ingredient_id) DO UPDATE SET amount=excluded.amount, updated_at=excluded.updated_at, deleted_at=NULL",
                rusqlite::params![
                    food.id,
                    component.ingredient_id,
                    component.amount,
                    server_time
                ],
            )
            .unwrap();
        }
    }

    for id in payload.deleted {
        let _ = tx.execute(
            "UPDATE foods SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
    }

    tx.commit().unwrap();
    Json(SyncAck { server_time })
}

// ---------------------------------------------------------------------------
// Bookmarks, stores and exchange rates.
//
// These have no counterpart in the phone's sync set, but the desktop app still
// has to write somewhere other than the database directly: with the app opening
// the file read-only, the server is the only writer, and every write it performs
// has to go through an endpoint.
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct UrlsPush {
    #[serde(default)]
    pub urls: Vec<UrlPush>,
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Deserialize)]
pub struct UrlPush {
    pub id: String,
    pub title: Option<String>,
    pub url: String,
    pub source: Option<String>,
    /// A JSON array encoded as a string, which is how the table stores it.
    pub tags: Option<String>,
    #[serde(rename = "isNew")]
    pub is_new: bool,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    /// Captured page HTML (e.g. from the Chrome extension's "save page"
    /// action). Absent on a metadata-only push such as `mark_url_read`'s
    /// re-send, which must not clear previously-saved content.
    #[serde(default)]
    pub content: Option<String>,
}

/// Directory (relative to the DB) holding captured page HTML, mirroring how
/// `receipt_ocr.rs` stores `receipt_pictures/<id>.<ext>`.
const URL_CONTENT_SUBDIR: &str = "url_content";

pub(crate) fn db_dir(state: &AppState) -> std::path::PathBuf {
    state
        .config
        .db_path
        .parent()
        .map(|p| p.to_path_buf())
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

/// Writes captured HTML to `<db_dir>/url_content/<id>.html` and returns the
/// path to store in `urls.content_path`, relative to `db_dir` so it survives
/// the database moving. Rejects unsafe ids rather than writing outside the
/// content directory.
fn save_url_content(state: &AppState, id: &str, content: &str) -> Option<String> {
    if !super::media::is_safe_id(id) {
        tracing::warn!(id, "refusing to store page content for unsafe url id");
        return None;
    }
    let dir = db_dir(state).join(URL_CONTENT_SUBDIR);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        tracing::warn!(error = %e, "failed to create url_content dir");
        return None;
    }
    let rel_path = format!("{URL_CONTENT_SUBDIR}/{id}.html");
    if let Err(e) = std::fs::write(dir.join(format!("{id}.html")), content) {
        tracing::warn!(error = %e, "failed to write captured page content");
        return None;
    }
    Some(rel_path)
}

pub async fn push_urls(
    State(state): State<AppState>,
    Json(payload): Json<UrlsPush>,
) -> impl IntoResponse {
    let server_time = db::server_time_ms();
    let conn = state.db.get().unwrap();
    let tx = conn.unchecked_transaction().unwrap();

    for entry in payload.urls {
        let content_path = entry
            .content
            .as_deref()
            .and_then(|content| save_url_content(&state, &entry.id, content));
        tx.execute(
            "INSERT INTO urls (id, title, url, source, tags, is_new, created_at, updated_at, deleted_at, content_path)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9)
             ON CONFLICT(id) DO UPDATE SET
                title=excluded.title,
                url=excluded.url,
                source=excluded.source,
                tags=excluded.tags,
                is_new=excluded.is_new,
                updated_at=excluded.updated_at,
                deleted_at=NULL,
                content_path=COALESCE(excluded.content_path, urls.content_path)",
            rusqlite::params![
                entry.id,
                entry.title,
                entry.url,
                entry.source,
                entry.tags,
                entry.is_new,
                entry.created_at,
                server_time,
                content_path,
            ],
        )
        .unwrap();
    }

    // Tombstones rather than DELETE: every pull filters on deleted_at, so a hard
    // delete here would leave other clients holding a row nothing ever removes.
    for id in payload.deleted {
        let _ = tx.execute(
            "UPDATE urls SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
    }

    tx.commit().unwrap();
    Json(SyncAck { server_time })
}

#[derive(Deserialize)]
pub struct StoresPush {
    #[serde(default)]
    pub stores: Vec<StorePush>,
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Deserialize)]
pub struct StorePush {
    pub id: String,
    pub name: String,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
}

pub async fn push_stores(
    State(state): State<AppState>,
    Json(payload): Json<StoresPush>,
) -> impl IntoResponse {
    let server_time = db::server_time_ms();
    let conn = state.db.get().unwrap();
    let tx = conn.unchecked_transaction().unwrap();

    // A store the server already has is the server's: receipt matching renames
    // it, fills in what identifies it, or deletes one it made by mistake. A
    // phone pushing its copy must not undo any of that, so a push only adds
    // stores it has not seen, and names the placeholder a price push made for
    // a store it did not know yet (named by its own id until then).
    for store in payload.stores {
        tx.execute(
            "INSERT INTO stores (id, name, created_at, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, NULL)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, updated_at = excluded.updated_at
                WHERE stores.name = stores.id",
            rusqlite::params![store.id, store.name, store.created_at, server_time],
        )
        .unwrap();
    }

    for id in payload.deleted {
        let _ = tx.execute(
            "UPDATE stores SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
    }

    tx.commit().unwrap();
    Json(SyncAck { server_time })
}

#[derive(Deserialize)]
pub struct TagsPush {
    #[serde(default)]
    pub tags: Vec<TagPush>,
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Deserialize)]
pub struct TagPush {
    pub id: String,
    pub name: String,
    pub color: Option<i64>,
    #[serde(rename = "sortOrder", default)]
    pub sort_order: i64,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "updatedAt")]
    pub updated_at: Option<i64>,
}

/// Ensures a tag id referenced by a link payload exists server-side.
///
/// The link payloads carry the tag's real name in `tagName` (the phone knows
/// it). Inserting that name avoids the old placeholder (`name = id`) that the
/// pull then sent back and used to overwrite the real local name. When the name
/// is missing or already equal to the id we keep the old placeholder behaviour;
/// the full `/tags` push still replaces it because that upsert is by id.
fn ensure_tag(tx: &rusqlite::Transaction<'_>, id: &str, name: Option<&str>, server_time: i64) {
    match name.filter(|n| !n.is_empty() && *n != id) {
        Some(name) => {
            let _ = tx.execute(
                "INSERT INTO tags (id, name, created_at, updated_at) VALUES (?1, ?2, ?3, ?3) ON CONFLICT(id) DO NOTHING",
                rusqlite::params![id, name, server_time],
            );
        }
        None => {
            let _ = tx.execute(
                "INSERT OR IGNORE INTO tags (id, name, created_at, updated_at) VALUES (?1, ?1, ?2, ?2)",
                rusqlite::params![id, server_time],
            );
        }
    }
}

pub async fn push_tags(
    State(state): State<AppState>,
    Json(payload): Json<TagsPush>,
) -> impl IntoResponse {
    let server_time = db::server_time_ms();
    let conn = state.db.get().unwrap();
    let tx = conn.unchecked_transaction().unwrap();

    for tag in payload.tags {
        // Upsert so a later push carrying the real name replaces the uuid-name
        // fallback the note/task/goal link pushes insert (`VALUES(?1, ?1)`).
        tx.execute(
            "INSERT INTO tags (id, name, color, sort_order, created_at, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)
             ON CONFLICT(id) DO UPDATE SET
                name=excluded.name,
                color=excluded.color,
                sort_order=excluded.sort_order,
                updated_at=excluded.updated_at,
                deleted_at=NULL",
            rusqlite::params![
                tag.id,
                tag.name,
                tag.color,
                tag.sort_order,
                tag.created_at,
                tag.updated_at.unwrap_or(server_time)
            ],
        )
        .unwrap();
    }

    for id in payload.deleted {
        let _ = tx.execute(
            "UPDATE tags SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
    }

    tx.commit().unwrap();
    Json(SyncAck { server_time })
}

pub async fn push_workouts(
    State(state): State<AppState>,
    Json(payload): Json<WorkoutsPush>,
) -> impl IntoResponse {
    let server_time = db::server_time_ms();
    let conn = state.db.get().unwrap();
    let tx = conn.unchecked_transaction().unwrap();

    for w in payload.workouts {
        tx.execute(
            "INSERT INTO workouts (id, name, date, started_at, completed_at, notes, routine_id, template_id, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) ON CONFLICT(id) DO UPDATE SET name=excluded.name, date=excluded.date, started_at=excluded.started_at, completed_at=excluded.completed_at, notes=excluded.notes, routine_id=excluded.routine_id, template_id=excluded.template_id, created_at=excluded.created_at, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
            rusqlite::params![w.id, w.name, w.date, w.started_at, w.completed_at, w.notes, w.routine_id, w.template_id, w.created_at, server_time, w.deleted_at],
        )
        .unwrap();
    }
    for we in payload.workout_exercises {
        tx.execute(
            "INSERT INTO workout_exercises (id, workout_id, exercise_id, sort_order, notes, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT(id) DO UPDATE SET workout_id=excluded.workout_id, exercise_id=excluded.exercise_id, sort_order=excluded.sort_order, notes=excluded.notes, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
            rusqlite::params![we.id, we.workout_id, we.exercise_id, we.sort_order, we.notes, server_time, we.deleted_at],
        )
        .unwrap();
    }
    for s in payload.exercise_sets {
        tx.execute(
            "INSERT INTO exercise_sets (id, workout_exercise_id, set_number, reps, weight_kg, rest_seconds, actual_reps, actual_weight_kg, actual_rest_seconds, completed_at, duration_minutes, distance_meters, actual_duration_minutes, actual_distance_meters, notes, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17) ON CONFLICT(id) DO UPDATE SET workout_exercise_id=excluded.workout_exercise_id, set_number=excluded.set_number, reps=excluded.reps, weight_kg=excluded.weight_kg, rest_seconds=excluded.rest_seconds, actual_reps=excluded.actual_reps, actual_weight_kg=excluded.actual_weight_kg, actual_rest_seconds=excluded.actual_rest_seconds, completed_at=excluded.completed_at, duration_minutes=excluded.duration_minutes, distance_meters=excluded.distance_meters, actual_duration_minutes=excluded.actual_duration_minutes, actual_distance_meters=excluded.actual_distance_meters, notes=excluded.notes, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
            rusqlite::params![s.id, s.workout_exercise_id, s.set_number, s.reps, s.weight_kg, s.rest_seconds, s.actual_reps, s.actual_weight_kg, s.actual_rest_seconds, s.completed_at, s.duration_minutes, s.distance_meters, s.actual_duration_minutes, s.actual_distance_meters, s.notes, server_time, s.deleted_at],
        ).unwrap();
    }
    for id in payload.deleted {
        let _ = tx.execute(
            "UPDATE workouts SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
        let _ = tx.execute(
            "UPDATE workout_exercises SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
        let _ = tx.execute(
            "UPDATE exercise_sets SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
    }

    tx.commit().unwrap();
    Json(SyncAck { server_time })
}

pub async fn push_templates(
    State(state): State<AppState>,
    Json(payload): Json<TemplatesPush>,
) -> impl IntoResponse {
    let server_time = db::server_time_ms();
    let conn = state.db.get().unwrap();
    let tx = conn.unchecked_transaction().unwrap();

    for t in payload.workout_templates {
        tx.execute(
            "INSERT INTO workout_templates (id, name, notes, start_date, recurrence, excluded_dates, source_routine_id, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) ON CONFLICT(id) DO UPDATE SET name=excluded.name, notes=excluded.notes, start_date=excluded.start_date, recurrence=excluded.recurrence, excluded_dates=excluded.excluded_dates, source_routine_id=excluded.source_routine_id, created_at=excluded.created_at, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
            rusqlite::params![t.id, t.name, t.notes, t.start_date, t.recurrence, t.excluded_dates, t.source_routine_id, t.created_at, t.updated_at, t.deleted_at],
        )
        .unwrap();
    }
    for te in payload.workout_template_exercises {
        tx.execute(
            "INSERT INTO workout_template_exercises (id, template_id, exercise_id, sort_order, notes, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT(id) DO UPDATE SET template_id=excluded.template_id, exercise_id=excluded.exercise_id, sort_order=excluded.sort_order, notes=excluded.notes, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
            rusqlite::params![te.id, te.template_id, te.exercise_id, te.sort_order, te.notes, server_time, te.deleted_at],
        )
        .unwrap();
    }
    for ts in payload.workout_template_sets {
        tx.execute(
            "INSERT INTO workout_template_sets (id, template_exercise_id, set_number, reps, weight_kg, rest_seconds, duration_minutes, distance_meters, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) ON CONFLICT(id) DO UPDATE SET template_exercise_id=excluded.template_exercise_id, set_number=excluded.set_number, reps=excluded.reps, weight_kg=excluded.weight_kg, rest_seconds=excluded.rest_seconds, duration_minutes=excluded.duration_minutes, distance_meters=excluded.distance_meters, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
            rusqlite::params![ts.id, ts.template_exercise_id, ts.set_number, ts.reps, ts.weight_kg, ts.rest_seconds, ts.duration_minutes, ts.distance_meters, server_time, ts.deleted_at],
        )
        .unwrap();
    }
    for id in payload.deleted {
        let _ = tx.execute(
            "UPDATE workout_templates SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
        let _ = tx.execute(
            "UPDATE workout_template_exercises SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
        let _ = tx.execute(
            "UPDATE workout_template_sets SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
    }

    tx.commit().unwrap();
    Json(SyncAck { server_time })
}

#[derive(Deserialize)]
pub struct NoteAudioPush {
    pub id: String,
    #[serde(rename = "noteId")]
    pub note_id: String,
    #[serde(rename = "audioPath")]
    pub audio_path: String,
    #[serde(rename = "durationMs")]
    pub duration_ms: i64,
    pub position: i64,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

#[derive(Deserialize)]
pub struct NotesPush {
    #[serde(default)]
    pub notes: Vec<NotePush>,
    #[serde(rename = "noteTags", default)]
    pub note_tags: Vec<NoteTagPush>,
    #[serde(rename = "noteAudio", default)]
    pub note_audio: Vec<NoteAudioPush>,
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Deserialize)]
pub struct NotePush {
    pub id: String,
    pub title: String,
    pub body: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: i64,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

#[derive(Deserialize)]
pub struct NoteTagPush {
    #[serde(rename = "tagId")]
    pub tag_id: String,
    #[serde(rename = "tagName", default)]
    pub tag_name: Option<String>,
    #[serde(rename = "noteId")]
    pub note_id: String,
}

#[derive(Deserialize)]
pub struct TasksPush {
    #[serde(default)]
    pub tasks: Vec<TaskPush>,
    #[serde(rename = "taskTags", default)]
    pub task_tags: Vec<TaskTagPush>,
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Deserialize)]
pub struct TaskPush {
    pub id: String,
    pub date: i64,
    pub title: String,
    pub done: i64,
    #[serde(rename = "taskStatus")]
    pub task_status: Option<i64>,
    #[serde(rename = "carryOver")]
    pub carry_over: bool,
    #[serde(rename = "sortOrder")]
    pub sort_order: i64,
    #[serde(rename = "dueDate")]
    pub due_date: Option<i64>,
    #[serde(rename = "dueTimeMinutes")]
    pub due_time_minutes: Option<i64>,
    #[serde(rename = "startTimeMinutes")]
    pub start_time_minutes: Option<i64>,
    #[serde(rename = "endTimeMinutes")]
    pub end_time_minutes: Option<i64>,
    pub notes: Option<String>,
    #[serde(rename = "workoutId")]
    pub workout_id: Option<String>,
    #[serde(rename = "workoutTemplateId")]
    pub workout_template_id: Option<String>,
    pub recurrence: Option<String>,
    #[serde(rename = "seriesId")]
    pub series_id: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

#[derive(Deserialize)]
pub struct TaskTagPush {
    #[serde(rename = "tagId")]
    pub tag_id: String,
    #[serde(rename = "tagName", default)]
    pub tag_name: Option<String>,
    #[serde(rename = "taskId")]
    pub task_id: String,
}

#[derive(Deserialize)]
pub struct GoalsPush {
    #[serde(default)]
    pub goals: Vec<GoalPush>,
    #[serde(rename = "goalProgressEntries", default)]
    pub goal_progress_entries: Vec<GoalProgressEntryPush>,
    #[serde(rename = "goalTags", default)]
    pub goal_tags: Vec<GoalTagPush>,
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Deserialize)]
pub struct GoalPush {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    #[serde(rename = "startDate")]
    pub start_date: i64,
    #[serde(rename = "endDate")]
    pub end_date: Option<i64>,
    pub status: String,
    #[serde(rename = "targetType")]
    pub target_type: String,
    #[serde(rename = "targetValue")]
    pub target_value: Option<f64>,
    #[serde(rename = "baselineValue")]
    pub baseline_value: Option<f64>,
    pub unit: Option<String>,
    #[serde(rename = "reminderEnabled")]
    pub reminder_enabled: bool,
    #[serde(rename = "reminderTimeMinutes")]
    pub reminder_time_minutes: i64,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "updatedAt")]
    pub updated_at: i64,
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

#[derive(Deserialize)]
pub struct GoalProgressEntryPush {
    pub id: String,
    #[serde(rename = "goalId")]
    pub goal_id: String,
    #[serde(rename = "recordedAt")]
    pub recorded_at: i64,
    pub value: f64,
    pub note: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

#[derive(Deserialize)]
pub struct GoalTagPush {
    #[serde(rename = "tagId")]
    pub tag_id: String,
    #[serde(rename = "tagName", default)]
    pub tag_name: Option<String>,
    #[serde(rename = "goalId")]
    pub goal_id: String,
}

pub async fn push_notes(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let content_type = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let server_time = db::server_time_ms();
    if content_type.starts_with("multipart/") {
        let boundary = content_type
            .split("boundary=")
            .nth(1)
            .unwrap_or("")
            .trim_matches('"')
            .trim()
            .to_string();
        if boundary.is_empty() {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"message":"missing boundary"})),
            )
                .into_response();
        }
        let (note_audio_opt, audio_bytes) = parse_multipart_note_audio(&body, &boundary);
        let note_audio: NoteAudioPush = if let Some(s) = note_audio_opt {
            match serde_json::from_str(&s) {
                Ok(v) => v,
                Err(e) => {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(serde_json::json!({"message": e.to_string()})),
                    )
                        .into_response();
                }
            }
        } else {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"message":"missing noteAudio field"})),
            )
                .into_response();
        };
        let conn = state.db.get().unwrap();
        if let Some(bytes) = audio_bytes {
            let base = state
                .config
                .db_path
                .parent()
                .unwrap_or(std::path::Path::new("/tmp"));
            let dir = base.join("note_audio");
            let _ = std::fs::create_dir_all(&dir);
            let path = dir.join(format!("{}.mp3", note_audio.id));
            let _ = std::fs::write(&path, &bytes);
            let stored_path = path.to_string_lossy().to_string();
            conn.execute(
                "INSERT INTO note_audio (id, note_id, audio_path, duration_ms, position, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) ON CONFLICT(id) DO UPDATE SET note_id=excluded.note_id, audio_path=excluded.audio_path, duration_ms=excluded.duration_ms, position=excluded.position, created_at=excluded.created_at, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
                rusqlite::params![note_audio.id, note_audio.note_id, stored_path, note_audio.duration_ms, note_audio.position, note_audio.created_at, server_time, note_audio.deleted_at],
            ).unwrap();
        } else {
            conn.execute(
                "INSERT INTO note_audio (id, note_id, audio_path, duration_ms, position, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) ON CONFLICT(id) DO UPDATE SET note_id=excluded.note_id, audio_path=excluded.audio_path, duration_ms=excluded.duration_ms, position=excluded.position, created_at=excluded.created_at, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
                rusqlite::params![note_audio.id, note_audio.note_id, note_audio.audio_path, note_audio.duration_ms, note_audio.position, note_audio.created_at, server_time, note_audio.deleted_at],
            ).unwrap();
        }
        return (
            StatusCode::OK,
            Json(serde_json::json!({"server_time": server_time})),
        )
            .into_response();
    }
    let payload: NotesPush = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"message": e.to_string()})),
            )
                .into_response();
        }
    };
    let conn = state.db.get().unwrap();
    let tx = conn.unchecked_transaction().unwrap();
    let note_ids: Vec<String> = payload.notes.iter().map(|n| n.id.clone()).collect();
    for n in payload.notes {
        tx.execute(
            "INSERT INTO notes (id, title, body, updated_at, created_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT(id) DO UPDATE SET title=excluded.title, body=excluded.body, updated_at=excluded.updated_at, created_at=excluded.created_at, deleted_at=excluded.deleted_at",
            rusqlite::params![n.id, n.title, n.body, n.updated_at, n.created_at, n.deleted_at],
        )
        .unwrap();
    }
    // Full-state push: the links below are the complete set for these notes.
    for note_id in &note_ids {
        let _ = tx.execute(
            "DELETE FROM note_tags WHERE note_id=?1",
            rusqlite::params![note_id],
        );
    }
    for nt in payload.note_tags {
        ensure_tag(&tx, &nt.tag_id, nt.tag_name.as_deref(), server_time);
        tx.execute(
            "INSERT OR IGNORE INTO note_tags (tag_id, note_id) VALUES (?1, ?2)",
            rusqlite::params![nt.tag_id, nt.note_id],
        )
        .unwrap();
    }
    for na in payload.note_audio {
        tx.execute(
            "INSERT INTO note_audio (id, note_id, audio_path, duration_ms, position, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) ON CONFLICT(id) DO UPDATE SET note_id=excluded.note_id, audio_path=excluded.audio_path, duration_ms=excluded.duration_ms, position=excluded.position, created_at=excluded.created_at, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
            rusqlite::params![na.id, na.note_id, na.audio_path, na.duration_ms, na.position, na.created_at, server_time, na.deleted_at],
        )
        .unwrap();
    }
    for id in payload.deleted {
        let _ = tx.execute(
            "UPDATE notes SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
        let _ = tx.execute(
            "UPDATE note_audio SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
        let _ = tx.execute(
            "DELETE FROM note_tags WHERE tag_id=?1 OR note_id=?1",
            rusqlite::params![id],
        );
    }
    tx.commit().unwrap();
    if let Some(notes_dir) = &state.config.notes_dir {
        // Keeps the directory current without a phone ever connecting: a
        // push from the phone is itself a "local" change as far as the
        // mirror is concerned, and the live watcher has no filesystem event
        // to wake it up for a change that originated over HTTP.
        if let Err(e) = crate::notes_mirror::reconcile(&conn, notes_dir, &state.notes_signatures) {
            tracing::warn!(error = %e, "notes mirror: failed to reconcile after push");
        }
    }
    (
        StatusCode::OK,
        Json(serde_json::json!({"server_time": server_time})),
    )
        .into_response()
}

fn parse_multipart_note_audio(body: &[u8], boundary: &str) -> (Option<String>, Option<Vec<u8>>) {
    let boundary_bytes = format!("--{boundary}").into_bytes();
    let parts = split_bytes(body, &boundary_bytes);
    let mut note_audio_opt = None;
    let mut audio_opt = None;
    for part in parts {
        let text = String::from_utf8_lossy(part);
        if text.contains("name=\"noteAudio\"") || text.contains("name=noteAudio") {
            if let Some(start) = find_double_crlf(part) {
                let json_bytes = &part[start..];
                let end = find_boundary_end(json_bytes);
                let s = String::from_utf8_lossy(&json_bytes[..end])
                    .trim()
                    .trim_matches('\r')
                    .trim_matches('\n')
                    .to_string();
                if !s.is_empty() {
                    note_audio_opt = Some(s);
                }
            }
        } else if text.contains("name=\"audio\"") || text.contains("name=audio") {
            if let Some(start) = find_double_crlf(part) {
                let pic_bytes = &part[start..];
                let end = find_boundary_end(pic_bytes);
                audio_opt = Some(pic_bytes[..end].to_vec());
            }
        }
    }
    (note_audio_opt, audio_opt)
}
fn split_bytes<'a>(data: &'a [u8], pattern: &[u8]) -> Vec<&'a [u8]> {
    let mut res = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i + pattern.len() <= data.len() {
        if &data[i..i + pattern.len()] == pattern {
            res.push(&data[start..i]);
            i += pattern.len();
            start = i;
        } else {
            i += 1;
        }
    }
    if start < data.len() {
        res.push(&data[start..]);
    }
    res
}
fn find_double_crlf(data: &[u8]) -> Option<usize> {
    data.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|p| p + 4)
        .or_else(|| data.windows(2).position(|w| w == b"\n\n").map(|p| p + 2))
}
/// `split_bytes` already consumed the `--boundary` marker itself, so a part
/// that runs up to the *next* boundary never has `\r\n--` left inside it to
/// find — only the bare `\r\n` that used to precede those dashes. Without
/// stripping that, every part parsed this way (in practice: whichever part
/// is last, most often `audio`) gets two trailing bytes that belong to the
/// multipart framing, not the content.
fn find_boundary_end(data: &[u8]) -> usize {
    if let Some(pos) = data.windows(4).position(|w| w == b"\r\n--") {
        pos
    } else if let Some(pos) = data.windows(2).position(|w| w == b"\n-") {
        pos
    } else if data.ends_with(b"\r\n") {
        data.len() - 2
    } else if data.ends_with(b"\n") {
        data.len() - 1
    } else {
        data.len()
    }
}

pub async fn push_tasks(
    State(state): State<AppState>,
    Json(payload): Json<TasksPush>,
) -> impl IntoResponse {
    let server_time = db::server_time_ms();
    let conn = state.db.get().unwrap();
    // Immediate: it reads before it writes, and must not lose the lock between.
    let tx = rusqlite::Transaction::new_unchecked(&conn, rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let mut task_ids: Vec<String> = Vec::new();
    // Deleted on the desktop, though this phone still has them.
    let mut deleted_here = std::collections::HashSet::new();
    for t in payload.tasks {
        let id = t.id.clone();
        let Some(t) = super::tasks::merge_push(&tx, t).unwrap() else {
            deleted_here.insert(id);
            continue;
        };
        task_ids.push(id);
        tx.execute(
            "INSERT INTO tasks (id, date, title, done, task_status, carry_over, sort_order, due_date, due_time_minutes, start_time_minutes, end_time_minutes, notes, workout_id, workout_template_id, recurrence, series_id, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19) ON CONFLICT(id) DO UPDATE SET date=excluded.date, title=excluded.title, done=excluded.done, task_status=excluded.task_status, carry_over=excluded.carry_over, sort_order=excluded.sort_order, due_date=excluded.due_date, due_time_minutes=excluded.due_time_minutes, start_time_minutes=excluded.start_time_minutes, end_time_minutes=excluded.end_time_minutes, notes=excluded.notes, workout_id=excluded.workout_id, workout_template_id=excluded.workout_template_id, recurrence=excluded.recurrence, series_id=excluded.series_id, created_at=excluded.created_at, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
            rusqlite::params![t.id, t.date, t.title, t.done, t.task_status, if t.carry_over {1} else {0}, t.sort_order, t.due_date, t.due_time_minutes, t.start_time_minutes, t.end_time_minutes, t.notes, t.workout_id, t.workout_template_id, t.recurrence, t.series_id, t.created_at, server_time, t.deleted_at],
        ).unwrap();
    }
    // The phone pushes its complete task set, so the tag links in this payload
    // are the whole truth for these tasks. Inserting without clearing left an
    // unlinked tag on the server, which the next pull then resurrected.
    for task_id in &task_ids {
        let _ = tx.execute(
            "DELETE FROM task_tags WHERE task_id=?1",
            rusqlite::params![task_id],
        );
    }
    for tt in payload.task_tags {
        if deleted_here.contains(&tt.task_id) {
            continue;
        }
        ensure_tag(&tx, &tt.tag_id, tt.tag_name.as_deref(), server_time);
        tx.execute(
            "INSERT OR IGNORE INTO task_tags (tag_id, task_id) VALUES (?1, ?2)",
            rusqlite::params![tt.tag_id, tt.task_id],
        )
        .unwrap();
    }
    for id in payload.deleted {
        let _ = tx.execute(
            "UPDATE tasks SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
        let _ = tx.execute(
            "DELETE FROM task_tags WHERE tag_id=?1 OR task_id=?1",
            rusqlite::params![id],
        );
    }
    tx.commit().unwrap();
    Json(SyncAck { server_time })
}

pub async fn push_goals(
    State(state): State<AppState>,
    Json(payload): Json<GoalsPush>,
) -> impl IntoResponse {
    let server_time = db::server_time_ms();
    let conn = state.db.get().unwrap();
    let tx = conn.unchecked_transaction().unwrap();
    let goal_ids: Vec<String> = payload.goals.iter().map(|g| g.id.clone()).collect();
    for g in payload.goals {
        tx.execute(
            "INSERT INTO goals (id, title, description, start_date, end_date, status, target_type, target_value, baseline_value, unit, reminder_enabled, reminder_time_minutes, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15) ON CONFLICT(id) DO UPDATE SET title=excluded.title, description=excluded.description, start_date=excluded.start_date, end_date=excluded.end_date, status=excluded.status, target_type=excluded.target_type, target_value=excluded.target_value, baseline_value=excluded.baseline_value, unit=excluded.unit, reminder_enabled=excluded.reminder_enabled, reminder_time_minutes=excluded.reminder_time_minutes, created_at=excluded.created_at, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
            rusqlite::params![g.id, g.title, g.description, g.start_date, g.end_date, g.status, g.target_type, g.target_value, g.baseline_value, g.unit, if g.reminder_enabled {1} else {0}, g.reminder_time_minutes, g.created_at, g.updated_at, g.deleted_at],
        ).unwrap();
    }
    // Full-state push: replace this goal's children rather than merging into
    // whatever the server had. A removed progress entry or tag link otherwise
    // survived and came back on the next pull.
    for goal_id in &goal_ids {
        let _ = tx.execute(
            "DELETE FROM goal_tags WHERE goal_id=?1",
            rusqlite::params![goal_id],
        );
        let _ = tx.execute(
            "DELETE FROM goal_progress_entries WHERE goal_id=?1",
            rusqlite::params![goal_id],
        );
    }
    for e in payload.goal_progress_entries {
        tx.execute(
            "INSERT INTO goal_progress_entries (id, goal_id, recorded_at, value, note, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) ON CONFLICT(id) DO UPDATE SET goal_id=excluded.goal_id, recorded_at=excluded.recorded_at, value=excluded.value, note=excluded.note, created_at=excluded.created_at, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
            rusqlite::params![e.id, e.goal_id, e.recorded_at, e.value, e.note, e.created_at, server_time, e.deleted_at],
        ).unwrap();
    }
    for gt in payload.goal_tags {
        ensure_tag(&tx, &gt.tag_id, gt.tag_name.as_deref(), server_time);
        tx.execute(
            "INSERT OR IGNORE INTO goal_tags (tag_id, goal_id) VALUES (?1, ?2)",
            rusqlite::params![gt.tag_id, gt.goal_id],
        )
        .unwrap();
    }
    for id in payload.deleted {
        let _ = tx.execute(
            "UPDATE goals SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
        let _ = tx.execute(
            "UPDATE goal_progress_entries SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
        let _ = tx.execute(
            "DELETE FROM goal_tags WHERE tag_id=?1 OR goal_id=?1",
            rusqlite::params![id],
        );
    }
    tx.commit().unwrap();
    Json(SyncAck { server_time })
}

#[derive(Deserialize)]
pub struct MealsPush {
    #[serde(default)]
    pub meals: Vec<MealPush>,
    #[serde(rename = "mealFoods", default)]
    pub meal_foods: Vec<MealFoodPush>,
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Deserialize)]
pub struct MealPush {
    pub id: String,
    pub name: String,
    #[serde(rename = "eatenAt")]
    pub eaten_at: i64,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

/// A food logged in a meal.
///
/// The macro fields are a **portion snapshot** the client resolved and froze at
/// log time, not a per-100g profile the server should recompute: the whole
/// reason a meal can be read without walking the ingredient graph, and the
/// reason editing an ingredient later cannot restate it. The server stores what
/// it is given.
#[derive(Deserialize)]
pub struct MealFoodPush {
    pub id: String,
    #[serde(rename = "mealId")]
    pub meal_id: String,
    #[serde(rename = "foodId")]
    pub food_id: String,
    pub amount: f64,
    pub calories: f64,
    pub protein: f64,
    pub carbs: f64,
    pub fat: f64,
    #[serde(default)]
    pub sodium: Option<f64>,
    #[serde(default)]
    pub fiber: Option<f64>,
    #[serde(default)]
    pub sugar: Option<f64>,
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

#[derive(Deserialize)]
pub struct TransactionsPush {
    #[serde(default)]
    pub transactions: Vec<TransactionPush>,
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Deserialize)]
pub struct TransactionPush {
    pub id: String,
    #[serde(rename = "type")]
    pub type_: String,
    pub amount: f64,
    #[serde(rename = "currencyCode")]
    pub currency_code: String,
    #[serde(rename = "amountBase")]
    pub amount_base: f64,
    #[serde(rename = "rateUsed")]
    pub rate_used: f64,
    #[serde(rename = "accountId")]
    pub account_id: Option<String>,
    #[serde(rename = "toAccountId")]
    pub to_account_id: Option<String>,
    pub category: Option<String>,
    pub date: i64,
    pub note: Option<String>,
    #[serde(rename = "receiptId")]
    pub receipt_id: Option<String>,
    #[serde(rename = "isDraft")]
    pub is_draft: bool,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

#[derive(Deserialize)]
pub struct BudgetAccountsPush {
    #[serde(default)]
    pub accounts: Vec<AccountPush>,
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Deserialize)]
pub struct AccountPush {
    pub id: String,
    pub name: String,
    /// The account's type, if the push carries one.
    ///
    /// Optional because the type is the server's to decide: the pull sends it
    /// down, and a push that carries one the server does not know — a phone
    /// with the old vocabulary — is ignored rather than applied.
    #[serde(rename = "type", default)]
    pub type_: Option<String>,
    #[serde(rename = "openingBalance")]
    pub opening_balance: f64,
    pub note: Option<String>,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

/// The types the server knows. A push that names another one is ignored: the
/// vocabulary is the server's, and a client with a stale one must not be able
/// to revert the rename.
const ACCOUNT_TYPES: [&str; 3] = ["cash", "savings", "securities"];

pub async fn push_meals(
    State(state): State<AppState>,
    Json(payload): Json<MealsPush>,
) -> impl IntoResponse {
    let server_time = db::server_time_ms();
    let conn = state.db.get().unwrap();
    let tx = conn.unchecked_transaction().unwrap();
    let meal_ids: Vec<String> = payload.meals.iter().map(|m| m.id.clone()).collect();
    for m in payload.meals {
        tx.execute(
            "INSERT INTO meals (id, name, eaten_at, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT(id) DO UPDATE SET name=excluded.name, eaten_at=excluded.eaten_at, created_at=excluded.created_at, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
            rusqlite::params![m.id, m.name, m.eaten_at, m.created_at, server_time, m.deleted_at],
        )
        .unwrap();
    }
    // Full-state push: each meal's logged foods are replaced wholesale, so a
    // food removed on the phone cannot linger here and be pulled back.
    for meal_id in &meal_ids {
        let _ = tx.execute(
            "DELETE FROM meal_foods WHERE meal_id=?1",
            rusqlite::params![meal_id],
        );
    }
    // Every logged food must resolve to a `foods` row (the FK is enforced).
    // A plain ingredient is logged through its 1:1 wrapper `i:<ingredientId>`,
    // which phones never push, so it is created here from the ingredient.
    // Anything still unknown rejects the whole push: skipping the row used to
    // drop its calories silently, and the next pull then deleted it from the
    // phone as well.
    let mut missing: Vec<String> = Vec::new();
    for mf in &payload.meal_foods {
        if !ensure_food(&tx, &mf.food_id, server_time) && !missing.contains(&mf.food_id) {
            missing.push(mf.food_id.clone());
        }
    }
    if !missing.is_empty() {
        // Dropping `tx` uncommitted rolls the meal rows back too.
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            format!(
                "unknown foods {}: push ingredients and foods before meals",
                missing.join(", ")
            ),
        )
        .into_response();
    }
    for mf in payload.meal_foods {
        tx.execute(
            "INSERT INTO meal_foods (id, meal_id, food_id, amount, calories, protein, carbs, fat, sodium, fiber, sugar, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13) ON CONFLICT(id) DO UPDATE SET meal_id=excluded.meal_id, food_id=excluded.food_id, amount=excluded.amount, calories=excluded.calories, protein=excluded.protein, carbs=excluded.carbs, fat=excluded.fat, sodium=excluded.sodium, fiber=excluded.fiber, sugar=excluded.sugar, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
            rusqlite::params![
                mf.id,
                mf.meal_id,
                mf.food_id,
                mf.amount,
                mf.calories,
                mf.protein,
                mf.carbs,
                mf.fat,
                mf.sodium.unwrap_or(0.0),
                mf.fiber.unwrap_or(0.0),
                mf.sugar.unwrap_or(0.0),
                server_time,
                mf.deleted_at
            ],
        )
        .unwrap();
    }
    for id in payload.deleted {
        let _ = tx.execute(
            "UPDATE meals SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
        let _ = tx.execute(
            "UPDATE meal_foods SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
    }
    tx.commit().unwrap();
    Json(SyncAck { server_time }).into_response()
}

/// Prefix of the auto-created 1:1 food every ingredient has on the phone
/// (`i:<ingredientId>`): how a meal logs an ingredient directly. Kept out of
/// the recipe lists, which is where the phone keeps it out too.
pub const DERIVED_FOOD_PREFIX: &str = "i:";

/// Whether `food_id` names a food the server has, creating an ingredient's
/// derived wrapper on demand. Tombstoned rows count: the FK only needs the row,
/// and a logged snapshot keeps its food after the recipe is deleted.
///
/// The wrapper mirrors the phone's: the ingredient's name and one 100 g
/// component, so `pricing` resolves it like any other recipe.
fn ensure_food(tx: &rusqlite::Connection, food_id: &str, server_time: i64) -> bool {
    let exists = tx
        .query_row("SELECT 1 FROM foods WHERE id=?1", [food_id], |_| Ok(()))
        .optional()
        .unwrap()
        .is_some();
    if exists {
        return true;
    }
    let Some(ingredient_id) = food_id.strip_prefix(DERIVED_FOOD_PREFIX) else {
        return false;
    };
    let name: Option<String> = tx
        .query_row(
            "SELECT name FROM ingredients WHERE id=?1",
            [ingredient_id],
            |r| r.get(0),
        )
        .optional()
        .unwrap();
    let Some(name) = name else {
        return false;
    };
    tx.execute(
        "INSERT INTO foods (id, name, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
        rusqlite::params![food_id, name, server_time],
    )
    .unwrap();
    tx.execute(
        "INSERT INTO food_ingredients (food_id, ingredient_id, amount, updated_at) VALUES (?1, ?2, 100, ?3)",
        rusqlite::params![food_id, ingredient_id, server_time],
    )
    .unwrap();
    true
}

pub async fn push_transactions(
    State(state): State<AppState>,
    Json(payload): Json<TransactionsPush>,
) -> impl IntoResponse {
    let server_time = db::server_time_ms();
    let conn = state.db.get().unwrap();
    let tx = conn.unchecked_transaction().unwrap();
    // The receipt link is the server's (`crate::receipt_links`): a push can fill
    // an empty `receipt_id` but never clears or replaces one.
    for t in payload.transactions {
        tx.execute(
            "INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, account_id, to_account_id, category, date, note, receipt_id, is_draft, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16) ON CONFLICT(id) DO UPDATE SET type=excluded.type, amount=excluded.amount, currency_code=excluded.currency_code, amount_base=excluded.amount_base, rate_used=excluded.rate_used, account_id=excluded.account_id, to_account_id=excluded.to_account_id, category=excluded.category, date=excluded.date, note=excluded.note, receipt_id=COALESCE(transactions.receipt_id, excluded.receipt_id), is_draft=excluded.is_draft, created_at=excluded.created_at, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
            rusqlite::params![t.id, t.type_, t.amount, t.currency_code, t.amount_base, t.rate_used, t.account_id, t.to_account_id, t.category, t.date, t.note, t.receipt_id, if t.is_draft {1} else {0}, t.created_at, server_time, t.deleted_at],
        ).unwrap();
    }
    for id in payload.deleted {
        let _ = tx.execute(
            "UPDATE transactions SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
    }
    tx.commit().unwrap();
    Json(SyncAck { server_time })
}

pub async fn push_budget_accounts(
    State(state): State<AppState>,
    Json(payload): Json<BudgetAccountsPush>,
) -> impl IntoResponse {
    let server_time = db::server_time_ms();
    let conn = state.db.get().unwrap();
    let tx = conn.unchecked_transaction().unwrap();
    for a in payload.accounts {
        // The type is applied only when the push carries one the server knows.
        // The phone does not push it at all — the pull sends it down — and a
        // phone that still carries the old vocabulary must not be able to
        // revert the rename.
        let type_ = a.type_.as_deref().filter(|t| ACCOUNT_TYPES.contains(t));
        tx.execute(
            "INSERT INTO accounts (id, name, type, opening_balance, note, created_at, updated_at, deleted_at) VALUES (?1, ?2, COALESCE(?3, 'cash'), ?4, ?5, ?6, ?7, ?8) ON CONFLICT(id) DO UPDATE SET name=excluded.name, type=COALESCE(?3, accounts.type), opening_balance=excluded.opening_balance, note=excluded.note, created_at=excluded.created_at, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
            rusqlite::params![a.id, a.name, type_, a.opening_balance, a.note, a.created_at, server_time, a.deleted_at],
        ).unwrap();
    }
    for id in payload.deleted {
        let _ = tx.execute(
            "UPDATE accounts SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
    }
    tx.commit().unwrap();
    Json(SyncAck { server_time })
}

#[derive(Deserialize)]
pub struct BodyMetricsPush {
    #[serde(rename = "bodyMetrics", default)]
    pub body_metrics: Vec<BodyMetricPush>,
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Deserialize)]
pub struct BodyMetricPush {
    pub id: String,
    pub date: i64,
    #[serde(rename = "weightKg")]
    pub weight_kg: Option<f64>,
    #[serde(rename = "heightCm")]
    pub height_cm: Option<f64>,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "deletedAt", default)]
    pub deleted_at: Option<i64>,
}

pub async fn push_body_metrics(
    State(state): State<AppState>,
    Json(payload): Json<BodyMetricsPush>,
) -> impl IntoResponse {
    let server_time = db::server_time_ms();
    let conn = state.db.get().unwrap();
    let tx = conn.unchecked_transaction().unwrap();
    for m in payload.body_metrics {
        tx.execute(
            "INSERT INTO body_metrics (id, date, weight_kg, height_cm, created_at, updated_at, deleted_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT(id) DO UPDATE SET date=excluded.date, weight_kg=excluded.weight_kg, height_cm=excluded.height_cm, created_at=excluded.created_at, updated_at=excluded.updated_at, deleted_at=excluded.deleted_at",
            rusqlite::params![m.id, m.date, m.weight_kg, m.height_cm, m.created_at, server_time, m.deleted_at],
        ).unwrap();
    }
    for id in payload.deleted {
        let _ = tx.execute(
            "UPDATE body_metrics SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
    }
    tx.commit().unwrap();
    Json(SyncAck { server_time })
}

/// Exercises owned by the phone (rows the shared catalog does not know).
///
/// Insert-if-absent: the catalog is authoritative for exercises it already
/// ships, so a push never overwrites an existing row — it only fills in an id
/// the server is missing and revives one that was tombstoned. That is what lets
/// a workout referencing a custom exercise land without tripping the server's
/// foreign keys. Client-local media paths are deliberately ignored: media is
/// served by the server, never uploaded here.
#[derive(Deserialize)]
pub struct ExercisesPush {
    #[serde(default)]
    pub exercises: Vec<ExercisePush>,
    #[serde(default)]
    pub deleted: Vec<String>,
}

#[derive(Deserialize)]
pub struct ExercisePush {
    pub id: String,
    pub name: String,
    #[serde(rename = "exerciseType")]
    pub exercise_type: String,
    #[serde(rename = "bodyPart")]
    pub body_part: Option<String>,
    pub equipment: Option<String>,
    #[serde(rename = "primaryMuscle")]
    pub primary_muscle: Option<String>,
    #[serde(rename = "secondaryMuscle")]
    pub secondary_muscle: Option<String>,
    /// JSON-encoded string arrays, matching the column format.
    pub instructions: Option<String>,
    pub tips: Option<String>,
    pub faqs: Option<String>,
    pub keywords: Option<String>,
    #[serde(rename = "similarTo")]
    pub similar_to: Option<String>,
    pub tags: Option<String>,
    #[serde(rename = "isCanonical", default = "default_true")]
    pub is_canonical: bool,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    /// Energy cost (MET). Optional: clients that predate it send nothing.
    #[serde(default)]
    pub met: Option<f64>,
}

fn default_true() -> bool {
    true
}

pub async fn push_exercises(
    State(state): State<AppState>,
    Json(payload): Json<ExercisesPush>,
) -> impl IntoResponse {
    let server_time = db::server_time_ms();
    let conn = state.db.get().unwrap();
    let tx = conn.unchecked_transaction().unwrap();
    for e in payload.exercises {
        tx.execute(
            "INSERT INTO exercises (id, name, exercise_type, body_part, equipment, primary_muscle, secondary_muscle, instructions, tips, faqs, keywords, similar_to, tags, is_canonical, created_at, updated_at, deleted_at, met)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, NULL, ?17)
             ON CONFLICT(id) DO UPDATE SET deleted_at=NULL, updated_at=excluded.updated_at,
                 met=CASE WHEN COALESCE(exercises.body_part, '') = ''
                          THEN COALESCE(excluded.met, exercises.met)
                          ELSE COALESCE(exercises.met, excluded.met) END",
            rusqlite::params![
                e.id,
                e.name,
                e.exercise_type,
                e.body_part,
                e.equipment,
                e.primary_muscle,
                e.secondary_muscle,
                e.instructions,
                e.tips,
                e.faqs,
                e.keywords,
                e.similar_to,
                e.tags,
                if e.is_canonical { 1 } else { 0 },
                e.created_at,
                server_time,
                e.met
            ],
        )
        .unwrap();
    }
    for id in payload.deleted {
        let _ = tx.execute(
            "UPDATE exercises SET deleted_at=?1, updated_at=?1 WHERE id=?2",
            rusqlite::params![server_time, id],
        );
    }
    tx.commit().unwrap();
    Json(SyncAck { server_time })
}

// ---------------------------------------------------------------------------
// Receipt line-item -> ingredient price matching (T02)
//
// Desktop-only: the receipt detail view lets a user match one parsed line
// item to an existing ingredient. This is always manual -- there is no
// fuzzy auto-matching and nothing here can create an ingredient -- and it is
// the one write in the price-tracking feature that cannot be a plain upsert
// of client-supplied rows, because the store is identified by *name*
// (the receipt's merchant), not by an id the client already knows.
// ---------------------------------------------------------------------------

/// Request to record a price observation by matching one parsed receipt line
/// item to an existing ingredient.
#[derive(Deserialize)]
pub struct MatchReceiptItemRequest {
    #[serde(rename = "ingredientId")]
    pub ingredient_id: String,
    /// The receipt's merchant name. The store is found by a case-insensitive
    /// match on this and created under a fresh id if the merchant has never
    /// been matched before.
    pub merchant: String,
    pub price: f64,
    #[serde(rename = "currencyCode")]
    pub currency_code: String,
    /// Entered by hand at match time -- the receipt OCR never parses a
    /// package weight (see `receipt_ocr::ParsedItem`).
    #[serde(rename = "packageGrams")]
    pub package_grams: Option<f64>,
    /// The receipt's own date, epoch milliseconds -- not "now".
    #[serde(rename = "recordedAt")]
    pub recorded_at: i64,
    /// Where the price was seen, if the user pastes a link. Never fetched.
    #[serde(rename = "sourceUrl", default)]
    pub source_url: Option<String>,
}

#[derive(Serialize)]
pub struct MatchReceiptItemResponse {
    pub id: String,
    #[serde(rename = "storeId")]
    pub store_id: String,
    #[serde(rename = "storeName")]
    pub store_name: String,
}

/// `POST /ingredient-prices/match`.
///
/// Re-matching the same ingredient at the same store on the same day
/// overwrites the previous observation: `ingredient_prices` already enforces
/// one row per `(ingredient_id, store_id, recorded_at)`, the same constraint
/// mobile's price sheet has always upserted against, carried over here rather
/// than re-decided.
pub async fn match_receipt_item(
    State(state): State<AppState>,
    Json(req): Json<MatchReceiptItemRequest>,
) -> impl IntoResponse {
    if !(req.price > 0.0) {
        return error_response(StatusCode::BAD_REQUEST, "price must be positive").into_response();
    }
    let merchant = req.merchant.trim();
    if merchant.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "merchant must not be empty")
            .into_response();
    }

    let conn = state.db.get().unwrap();

    let ingredient_exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM ingredients WHERE id = ?1 AND deleted_at IS NULL",
            rusqlite::params![req.ingredient_id],
            |r| r.get(0),
        )
        .optional()
        .unwrap();
    if ingredient_exists.is_none() {
        return error_response(
            StatusCode::NOT_FOUND,
            format!("ingredient {} not found", req.ingredient_id),
        )
        .into_response();
    }

    let server_time = db::server_time_ms();
    let tx = conn.unchecked_transaction().unwrap();

    let existing_store: Option<(String, String)> = tx
        .query_row(
            "SELECT id, name FROM stores WHERE deleted_at IS NULL AND lower(name) = lower(?1) LIMIT 1",
            rusqlite::params![merchant],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .unwrap();
    let (store_id, store_name) = match existing_store {
        Some(found) => found,
        None => {
            let id = uuid::Uuid::now_v7().to_string();
            tx.execute(
                "INSERT INTO stores (id, name, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
                rusqlite::params![id, merchant, server_time],
            )
            .unwrap();
            (id, merchant.to_string())
        }
    };

    tx.execute(
        "INSERT INTO ingredient_prices
            (id, ingredient_id, store_id, price, currency_code, package_grams, recorded_at, source_url, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, NULL)
         ON CONFLICT(ingredient_id, store_id, recorded_at) DO UPDATE SET
            price=excluded.price,
            currency_code=excluded.currency_code,
            package_grams=excluded.package_grams,
            source_url=excluded.source_url,
            updated_at=excluded.updated_at,
            deleted_at=NULL",
        rusqlite::params![
            uuid::Uuid::now_v7().to_string(),
            req.ingredient_id,
            store_id,
            req.price,
            req.currency_code,
            req.package_grams,
            req.recorded_at,
            req.source_url,
            server_time,
        ],
    )
    .unwrap();

    // The freshly generated id above is only used when there is no conflict;
    // on a same-day re-match it is the *existing* row's id that stays live.
    // Read it back rather than assuming which one won.
    let final_id: String = tx
        .query_row(
            "SELECT id FROM ingredient_prices WHERE ingredient_id=?1 AND store_id=?2 AND recorded_at=?3",
            rusqlite::params![req.ingredient_id, store_id, req.recorded_at],
            |r| r.get(0),
        )
        .unwrap();

    tx.commit().unwrap();

    Json(MatchReceiptItemResponse {
        id: final_id,
        store_id,
        store_name,
    })
    .into_response()
}

/// The phone's body profile: the self-reported half of what it works out BMR
/// and TDEE from (weight and height come from `body_metrics`). One row,
/// replaced whole by every push; a field the phone has not set is null.
#[derive(Deserialize)]
pub struct ProfilePush {
    pub profile: ProfileFields,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProfileFields {
    pub age: Option<i64>,
    /// When the age was entered, so it can grow older with the user.
    pub age_set_at: Option<i64>,
    /// `male` or `female`, the phone's `Gender`.
    pub sex: Option<String>,
    pub body_fat_percent: Option<f64>,
    #[serde(default)]
    pub track_body_fat: bool,
    /// The phone's `ActivityLevel` name: `sedentary`, `light`, `moderate`,
    /// `active` or `veryActive`.
    pub activity_level: Option<String>,
}

const SEXES: [&str; 2] = ["male", "female"];
const ACTIVITY_LEVELS: [&str; 5] = ["sedentary", "light", "moderate", "active", "veryActive"];

/// What is wrong with a pushed profile, if anything.
fn profile_problem(p: &ProfileFields) -> Option<String> {
    if let Some(age) = p.age.filter(|a| !(1..=120).contains(a)) {
        return Some(format!("age {age} is not between 1 and 120"));
    }
    if let Some(sex) = p.sex.as_deref().filter(|s| !SEXES.contains(s)) {
        return Some(format!("sex {sex:?} is not male or female"));
    }
    if let Some(level) = p
        .activity_level
        .as_deref()
        .filter(|l| !ACTIVITY_LEVELS.contains(l))
    {
        return Some(format!("activity level {level:?} is not one the phone has"));
    }
    if let Some(fat) = p.body_fat_percent.filter(|f| !(1.0..=70.0).contains(f)) {
        return Some(format!("body fat {fat}% is not between 1 and 70"));
    }
    None
}

pub async fn push_profile(
    State(state): State<AppState>,
    Json(payload): Json<ProfilePush>,
) -> axum::response::Response {
    let p = payload.profile;
    if let Some(problem) = profile_problem(&p) {
        return error_response(StatusCode::BAD_REQUEST, problem).into_response();
    }
    let server_time = db::server_time_ms();
    let conn = state.db.get().unwrap();
    conn.execute(
        "INSERT INTO profile (id, age, age_set_at, sex, body_fat_percent, track_body_fat, activity_level, updated_at) \
         VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7) \
         ON CONFLICT(id) DO UPDATE SET age=excluded.age, age_set_at=excluded.age_set_at, sex=excluded.sex, \
           body_fat_percent=excluded.body_fat_percent, track_body_fat=excluded.track_body_fat, \
           activity_level=excluded.activity_level, updated_at=excluded.updated_at",
        rusqlite::params![p.age, p.age_set_at, p.sex, p.body_fat_percent, p.track_body_fat, p.activity_level, server_time],
    )
    .unwrap();
    Json(SyncAck { server_time }).into_response()
}
