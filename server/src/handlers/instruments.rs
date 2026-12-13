//! Desktop-only: the securities held, as their own records.
//!
//! An instrument is found or made when a trade is booked
//! ([`crate::instruments::resolve`]); here the user lists them, corrects one,
//! and merges two spellings of one security. Server-only state, like the
//! trades.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;

use crate::{
    db,
    error::ErrorBody,
    instruments::{self, Refusal},
    server::AppState,
};

type ApiError = (StatusCode, Json<ErrorBody>);

fn error(status: StatusCode, message: impl Into<String>) -> ApiError {
    (
        status,
        Json(ErrorBody {
            message: message.into(),
        }),
    )
}

fn internal(e: impl std::fmt::Display) -> ApiError {
    error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

fn refused(refusal: Refusal) -> ApiError {
    match refusal {
        Refusal::NotFound => error(StatusCode::NOT_FOUND, "instrument not found"),
        Refusal::Invalid(message) => error(StatusCode::BAD_REQUEST, message),
        Refusal::Conflict(message) => error(StatusCode::CONFLICT, message),
    }
}

/// `GET /instruments`: every instrument with its positions.
pub async fn list(State(state): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    let items = instruments::overview(&conn).map_err(internal)?;
    Ok(Json(serde_json::json!({ "items": items })))
}

/// `GET /instruments/:id`: one instrument with its spellings, positions,
/// trades, income and opening positions.
pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<instruments::InstrumentDetail>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    instruments::detail(&conn, &id)
        .map_err(internal)?
        .map(Json)
        .ok_or_else(|| refused(Refusal::NotFound))
}

/// `PUT /instruments/:id {symbol, name, kind, currencyCode, isin, cusip}`:
/// changes what is given. An ISIN or CUSIP only fills an empty one.
pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(edit): Json<instruments::Edit>,
) -> Result<Json<instruments::Instrument>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    instruments::edit(&conn, &id, &edit, db::server_time_ms())
        .map(Json)
        .map_err(refused)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeRequest {
    pub into: String,
    /// Without it, nothing changes: the answer says what would move.
    #[serde(default)]
    pub confirm: bool,
}

/// `POST /instruments/:id/merge {into, confirm}`: merges this instrument
/// into `into`. Without `confirm` it only says what would move (trades,
/// income, spellings, opening positions, the keys `into` would take).
pub async fn merge(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<MergeRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let conn = state.db.get().map_err(internal)?;
    if !request.confirm {
        let plan = instruments::merge_plan(&conn, &id, &request.into).map_err(refused)?;
        return Ok(Json(serde_json::json!({ "merged": false, "plan": plan })));
    }
    let tx = conn.unchecked_transaction().map_err(internal)?;
    let plan =
        instruments::merge(&tx, &id, &request.into, db::server_time_ms()).map_err(refused)?;
    tx.commit().map_err(internal)?;
    Ok(Json(serde_json::json!({ "merged": true, "plan": plan })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::instruments::SecurityRef;
    use crate::trades::{TradeDetails, TradeSide};

    /// A broker with VOO bought under two spellings no key ties together,
    /// a dividend on each and an opening position on one.
    fn state() -> (AppState, String, String) {
        let state = AppState::new(
            Config::from_parts(Default::default(), Default::default()),
            crate::db::init_memory().unwrap(),
        );
        let conn = state.db.get().unwrap();
        for (id, name, type_) in [
            ("cash", "Firstrade", "cash"),
            ("sec", "Firstrade Securities", "securities"),
        ] {
            conn.execute(
                "INSERT INTO accounts (id, name, type, opening_balance, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 0.0, 1, 1)",
                rusqlite::params![id, name, type_],
            )
            .unwrap();
        }
        let mut ids = Vec::new();
        for (n, (symbol, cusip)) in [("VOO", None), ("", Some("922908363"))]
            .into_iter()
            .enumerate()
        {
            let security = SecurityRef {
                symbol: Some(symbol.to_string()),
                cusip: cusip.map(str::to_owned),
                ..Default::default()
            };
            let id = crate::instruments::resolve(&conn, "firstrade", &security, 1)
                .unwrap()
                .unwrap()
                .instrument_id;
            for (kind, type_, from, to) in [
                ("t", "transfer", "cash", Some("sec")),
                ("d", "income", "cash", None),
            ] {
                let tx = format!("{kind}{n}");
                conn.execute(
                    "INSERT INTO transactions (id, type, amount, currency_code, amount_base,
                        rate_used, account_id, to_account_id, date, created_at)
                     VALUES (?1, ?2, 100, 'USD', 100, 1, ?3, ?4, ?5, 1)",
                    rusqlite::params![tx, type_, from, to, 86_400_000 * (n as i64 + 2)],
                )
                .unwrap();
                if kind == "t" {
                    let trade = TradeDetails::new(TradeSide::Buy, symbol, Some(1.0), Some(100.0));
                    crate::trades::record_trade(&conn, &tx, &trade, Some(&id), 1).unwrap();
                } else {
                    crate::instruments::tie_transaction(&conn, &tx, &id).unwrap();
                }
            }
            ids.push(id);
        }
        let opening = crate::trades::OpeningPosition {
            quantity: 3.0,
            cost_basis: 250.0,
            as_of: 0,
        };
        crate::trades::set_opening_position(&conn, "sec", "VOO", Some(&ids[0]), &opening, 1)
            .unwrap();
        drop(conn);
        let into = ids.remove(0);
        (state, ids.remove(0), into)
    }

    async fn merge_call(
        state: &AppState,
        from: &str,
        into: &str,
        confirm: bool,
    ) -> Result<Json<serde_json::Value>, ApiError> {
        merge(
            State(state.clone()),
            Path(from.to_string()),
            Json(MergeRequest {
                into: into.to_string(),
                confirm,
            }),
        )
        .await
    }

    #[tokio::test]
    async fn a_merge_says_what_it_moves_then_moves_it() {
        let (state, cusip_only, voo) = state();
        let before = {
            let conn = state.db.get().unwrap();
            crate::trades::positions(&conn).unwrap()
        };
        assert_eq!(before.len(), 2, "two instruments, two positions");

        let Json(preview) = merge_call(&state, &cusip_only, &voo, false).await.unwrap();
        assert_eq!(preview["merged"], false);
        assert_eq!(preview["plan"]["trades"], 1);
        assert_eq!(preview["plan"]["income"], 1);
        assert_eq!(
            preview["plan"]["fills"],
            serde_json::json!(["isin", "cusip"])
        );
        assert_eq!(
            list(State(state.clone())).await.unwrap().0["items"]
                .as_array()
                .unwrap()
                .len(),
            2,
            "a preview changes nothing"
        );

        let Json(done) = merge_call(&state, &cusip_only, &voo, true).await.unwrap();
        assert_eq!(done["merged"], true);
        let Json(detail) = get(State(state.clone()), Path(voo.clone())).await.unwrap();
        assert_eq!(detail.instrument.cusip.as_deref(), Some("922908363"));
        assert_eq!(detail.instrument.isin.as_deref(), Some("US9229083632"));
        assert_eq!(detail.trades.len(), 2);
        assert_eq!(detail.income.len(), 2);
        assert_eq!(detail.openings.len(), 1);
        // The positions still add up: the opening's 3 shares, then two buys.
        assert_eq!(detail.positions.len(), 1);
        assert_eq!(detail.positions[0].quantity, 5.0);
        assert_eq!(detail.positions[0].cost_basis, Some(450.0));
        assert_eq!(
            get(State(state.clone()), Path(cusip_only))
                .await
                .unwrap_err()
                .0,
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn different_keys_are_never_merged() {
        let (state, cusip_only, voo) = state();
        let _ = update(
            State(state.clone()),
            Path(voo.clone()),
            Json(instruments::Edit {
                isin: Some("IE00BK5BQT80".into()),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
        let refused = merge_call(&state, &cusip_only, &voo, false)
            .await
            .unwrap_err();
        assert_eq!(refused.0, StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn an_edit_fills_an_empty_key_and_refuses_to_change_one() {
        let (state, cusip_only, voo) = state();
        let edit = |id: &str, edit: instruments::Edit| {
            update(State(state.clone()), Path(id.to_string()), Json(edit))
        };
        let Json(named) = edit(
            &voo,
            instruments::Edit {
                name: Some("Vanguard S&P 500 ETF".into()),
                kind: Some("etf".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(named.kind, "etf");
        assert_eq!(named.name.as_deref(), Some("Vanguard S&P 500 ETF"));
        let bad = |isin: &str| instruments::Edit {
            isin: Some(isin.into()),
            ..Default::default()
        };
        assert_eq!(
            edit(&voo, bad("US9229083631")).await.unwrap_err().0,
            StatusCode::BAD_REQUEST,
            "a bad check digit"
        );
        assert_eq!(
            edit(&voo, bad("US9229083632")).await.unwrap_err().0,
            StatusCode::CONFLICT,
            "the other instrument has it: merge instead"
        );
        assert_eq!(
            edit(&cusip_only, bad("IE00BK5BQT80")).await.unwrap_err().0,
            StatusCode::CONFLICT,
            "a key once set stays"
        );
        assert_eq!(
            edit(
                &voo,
                instruments::Edit {
                    kind: Some("crypto".into()),
                    ..Default::default()
                }
            )
            .await
            .unwrap_err()
            .0,
            StatusCode::BAD_REQUEST
        );
        let Json(keyed) = edit(
            &voo,
            instruments::Edit {
                cusip: Some("037833100".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(
            keyed.isin.as_deref(),
            Some("US0378331005"),
            "the CUSIP gives the ISIN"
        );
    }
}
