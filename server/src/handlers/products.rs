//! `/products`: what shops sell, as receipts print it, and the user's
//! enrichment of it. The rules are in [`crate::matching::catalog`].
//! See `context/receipts/products.md`.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::matching::{ApiError, decided_by, error, internal};
use crate::{
    db,
    matching::catalog::{self, Fields, Refused},
    openfoodfacts,
    server::AppState,
};

fn refused(e: Refused) -> ApiError {
    match e {
        Refused::NotFound => error(StatusCode::NOT_FOUND, "no such product"),
        Refused::Invalid(why) => error(StatusCode::BAD_REQUEST, why),
        Refused::Db(e) => internal(e),
    }
}

/// `GET /products`: every product, with the categories a product can have.
pub async fn list_products(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let products = catalog::list(&conn).map_err(internal)?;
    Ok(Json(
        json!({ "products": products, "categories": catalog::CATEGORIES }),
    ))
}

fn page(conn: &rusqlite::Connection, id: &str) -> Result<Value, ApiError> {
    let product = catalog::get(conn, id)
        .map_err(internal)?
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "no such product"))?;
    Ok(json!({
        "product": product,
        "facts": catalog::facts(conn, id).map_err(internal)?,
        "sightings": catalog::sightings(conn, id).map_err(internal)?,
        "keys": catalog::keys(conn, id).map_err(internal)?,
        "categories": catalog::CATEGORIES,
    }))
}

/// `GET /products/:id`: the product, every value it was given and by whom,
/// the lines it was seen on, and how it is printed.
pub async fn get_product(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    Ok(Json(page(&conn, &id)?))
}

/// Runs a change in one transaction and answers with the product's page, plus
/// `priced` when the change priced lines.
fn change<F>(state: &AppState, id: &str, action: F) -> Result<Json<Value>, ApiError>
where
    F: FnOnce(&rusqlite::Connection, i64) -> Result<Option<usize>, Refused>,
{
    let conn = state.db.get().map_err(internal)?;
    let tx = conn.unchecked_transaction().map_err(internal)?;
    let priced = action(&tx, db::server_time_ms()).map_err(refused)?;
    tx.commit().map_err(internal)?;
    let mut body = page(&conn, id)?;
    if let Some(n) = priced {
        body["priced"] = json!(n);
    }
    Ok(Json(body))
}

/// `PUT /products/:id`: the user's values. Absent fields stay, null clears.
pub async fn put_product(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(fields): Json<Fields>,
) -> Result<Json<Value>, ApiError> {
    change(&state, &id, |conn, now| {
        catalog::set_fields(conn, &id, &fields, catalog::FROM_USER, None, now).map(|_| None)
    })
}

#[derive(Deserialize, Default)]
pub struct Lookup {
    /// A barcode to look up instead of the product's own.
    pub barcode: Option<String>,
}

/// `POST /products/:id/lookup`: Open Food Facts by barcode. Its name, brand and
/// the barcode become facts from `openfoodfacts` with the product's URL. The
/// nutrition comes back as `draft`, for making an ingredient from it.
pub async fn lookup_product(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<Lookup>>,
) -> Result<Json<Value>, ApiError> {
    let given = body
        .and_then(|Json(b)| b.barcode)
        .map(|b| b.trim().to_string())
        .filter(|b| !b.is_empty());
    let barcode = match given {
        Some(b) => b,
        None => {
            let conn = state.db.get().map_err(internal)?;
            let product = catalog::get(&conn, &id)
                .map_err(internal)?
                .ok_or_else(|| error(StatusCode::NOT_FOUND, "no such product"))?;
            product.barcode.ok_or_else(|| {
                error(
                    StatusCode::BAD_REQUEST,
                    "the product has no barcode; type one in",
                )
            })?
        }
    };
    if !openfoodfacts::valid_barcode(&barcode) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            format!("“{barcode}” is not a barcode: 8 to 14 digits"),
        ));
    }
    let draft = openfoodfacts::fetch_product(&barcode)
        .await
        .map_err(|e| {
            error(
                StatusCode::BAD_GATEWAY,
                format!("Open Food Facts did not answer: {e}"),
            )
        })?
        .ok_or_else(|| {
            error(
                StatusCode::NOT_FOUND,
                format!("Open Food Facts does not know {barcode}"),
            )
        })?;
    let url = openfoodfacts::openfood_url(&barcode);
    let fields = Fields {
        name: Some(Some(draft.name.clone())),
        brand: draft.brand.clone().map(|b| Some(Some(b))).unwrap_or(None),
        barcode: Some(Some(barcode.clone())),
        ..Default::default()
    };
    let mut body = change(&state, &id, |conn, now| {
        catalog::set_fields(
            conn,
            &id,
            &fields,
            catalog::FROM_OPENFOODFACTS,
            Some(&url),
            now,
        )
        .map(|_| None)
    })?;
    body["draft"] = serde_json::to_value(&draft).map_err(internal)?;
    body["openfoodUrl"] = json!(url);
    Ok(body)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub ingredient_id: String,
    pub source: Option<String>,
}

/// `PUT /products/:id/ingredient`: what the product is; every line it was seen
/// on is priced, confirmed receipts included.
pub async fn put_product_ingredient(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Link>,
) -> Result<Json<Value>, ApiError> {
    let source = decided_by(body.source.as_deref())?;
    change(&state, &id, |conn, now| {
        catalog::link(conn, &id, body.ingredient_id.trim(), source, now).map(Some)
    })
}

/// `DELETE /products/:id/ingredient`: the product is no ingredient after all;
/// the prices its lines recorded go, except ones edited since.
pub async fn delete_product_ingredient(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    change(&state, &id, |conn, now| {
        catalog::unlink(conn, &id, now).map(|_| None)
    })
}

/// `POST /products/:id/ignore`: not worth identifying; no longer open.
pub async fn ignore_product(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    change(&state, &id, |conn, now| {
        catalog::ignore(conn, &id, true, now).map(|_| None)
    })
}

/// `POST /products/:id/unignore`.
pub async fn unignore_product(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    change(&state, &id, |conn, now| {
        catalog::ignore(conn, &id, false, now).map(|_| None)
    })
}

#[derive(Deserialize)]
pub struct Merge {
    pub into: String,
}

/// `POST /products/:id/merge {into}`: the same product printed another way.
/// Answers with the page of the product kept.
pub async fn merge_product(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Merge>,
) -> Result<Json<Value>, ApiError> {
    let into = body.into.trim().to_string();
    change(&state, &into.clone(), |conn, now| {
        catalog::merge(conn, &id, &into, now).map(Some)
    })
}
