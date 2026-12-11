//! Accounts, transactions, positions and FX rates.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::rows::table_exists;
use crate::trades;

/// The live accounts by name, each with its current balance.
pub fn accounts(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, type, opening_balance, note, created_at, source, external_id, root_id
         FROM accounts WHERE deleted_at IS NULL ORDER BY name",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let id: String = r.get(0)?;
            // The balance is computed per account with the same
            // opening-plus-net rule the Insights chart uses, so the list view
            // and the charts cannot disagree about what an account is worth.
            let balance = current_balance(conn, &id)
                .ok()
                .flatten()
                .unwrap_or(f64::NAN);
            Ok(json!({
                "id": id,
                "name": r.get::<_, String>(1)?,
                "type": r.get::<_, String>(2)?,
                "openingBalance": r.get::<_, f64>(3)?,
                "note": r.get::<_, Option<String>>(4)?,
                "createdAt": r.get::<_, i64>(5)?,
                // Accounts created by a statement import carry their provider
                // identity; hand-created ones have neither.
                "source": r.get::<_, Option<String>>(6)?,
                "externalId": r.get::<_, Option<String>>(7)?,
                // The root it hangs under: the institution it belongs to.
                "rootId": r.get::<_, Option<String>>(8)?,
                "balance": balance,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// What an edit of an account has to carry over from the stored row.
#[derive(Clone, Debug)]
pub struct AccountFacts {
    pub account_type: String,
    pub created_at: i64,
    pub deleted_at: Option<i64>,
}

/// The stored facts of an account, deleted or not.
pub fn account_facts(conn: &Connection, id: &str) -> rusqlite::Result<Option<AccountFacts>> {
    conn.query_row(
        "SELECT type, created_at, deleted_at FROM accounts WHERE id = ?1",
        params![id],
        |r| {
            Ok(AccountFacts {
                account_type: r.get(0)?,
                created_at: r.get(1)?,
                deleted_at: r.get(2)?,
            })
        },
    )
    .optional()
}

/// The account roots: the institutions the accounts belong under.
///
/// Roots are server-only state — the phone neither sees them nor pushes them.
pub fn account_roots(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, kind, source FROM account_roots
         WHERE deleted_at IS NULL ORDER BY name",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "kind": r.get::<_, String>(2)?,
                // The provider the root's leaves come from; null for a root
                // the user made.
                "source": r.get::<_, Option<String>>(3)?,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// Every live transaction, newest first, both sides named and any trade attached.
pub fn transactions(conn: &Connection) -> rusqlite::Result<Vec<Value>> {
    // Both sides are named straight from the join: a transfer without its
    // account names ("transfer 500") told the reader nothing about where the
    // money moved, and a spend without the account it left is equally blind.
    //
    // A trade is a transfer with a `trades` row saying what it bought or
    // sold. The table is the server's (migration v14); a database from before
    // it simply has no trades, so the join is left out rather than failing.
    let has_trades = table_exists(conn, "trades");
    let trade_columns = if has_trades {
        "tr.side, tr.symbol, tr.quantity, tr.price"
    } else {
        "NULL, NULL, NULL, NULL"
    };
    let trade_join = if has_trades {
        "LEFT JOIN trades tr ON tr.transaction_id = t.id"
    } else {
        ""
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT t.id, t.type, t.amount, t.currency_code, t.amount_base, t.rate_used,
                t.category, t.date, t.note, t.receipt_id, t.is_draft,
                t.account_id, t.to_account_id, a.name, b.name, {trade_columns}
         FROM transactions t
         LEFT JOIN accounts a ON t.account_id = a.id
         LEFT JOIN accounts b ON t.to_account_id = b.id
         {trade_join}
         WHERE t.deleted_at IS NULL
         ORDER BY t.date DESC"
    ))?;
    let rows = stmt
        .query_map([], |r| {
            let side: Option<String> = r.get(15)?;
            let trade = match side {
                Some(side) => json!({
                    "side": side,
                    "symbol": r.get::<_, Option<String>>(16)?.unwrap_or_default(),
                    "quantity": r.get::<_, Option<f64>>(17)?,
                    "price": r.get::<_, Option<f64>>(18)?,
                }),
                None => Value::Null,
            };
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "type": r.get::<_, String>(1)?,
                "amount": r.get::<_, f64>(2)?,
                "currencyCode": r.get::<_, String>(3)?,
                "amountBase": r.get::<_, f64>(4)?,
                "rateUsed": r.get::<_, f64>(5)?,
                "category": r.get::<_, Option<String>>(6)?,
                "date": r.get::<_, i64>(7)?,
                "note": r.get::<_, Option<String>>(8)?,
                "receiptId": r.get::<_, Option<String>>(9)?,
                "isDraft": r.get::<_, i64>(10)? != 0,
                "accountId": r.get::<_, Option<String>>(11)?,
                "toAccountId": r.get::<_, Option<String>>(12)?,
                "accountName": r.get::<_, Option<String>>(13)?,
                "toAccountName": r.get::<_, Option<String>>(14)?,
                "trade": trade,
            }))
        })?
        .filter_map(|r| r.ok())
        .collect();
    Ok(rows)
}

/// The opening balance of a live account.
pub(crate) fn opening_balance(
    conn: &Connection,
    account_id: &str,
) -> rusqlite::Result<Option<f64>> {
    conn.query_row(
        "SELECT opening_balance FROM accounts WHERE id = ?1 AND deleted_at IS NULL",
        params![account_id],
        |r| r.get(0),
    )
    .optional()
}

/// Current balance of one live account: its opening balance plus the net
/// effect of every live transaction that touches it — the same accounting as
/// the Insights running balance, collapsed to the last value.
///
/// A standalone fold (rather than the series) so a list of accounts can be
/// priced without building every chart bucket.
pub fn current_balance(conn: &Connection, account_id: &str) -> rusqlite::Result<Option<f64>> {
    let Some(opening) = opening_balance(conn, account_id)? else {
        return Ok(None);
    };
    Ok(Some(opening + net_effect(conn, account_id)?))
}

/// The net effect of every live transaction that touches one account —
/// income and inbound transfers add, expenses and outbound transfers
/// subtract, each at `amount_base`. The shared accounting between the list
/// view's balances and re-basing an account on its *current* balance: the
/// distance from opening, both directions.
pub fn net_effect(conn: &Connection, account_id: &str) -> rusqlite::Result<f64> {
    let mut stmt = conn.prepare(
        "SELECT type, amount_base, account_id, to_account_id FROM transactions \
         WHERE deleted_at IS NULL AND (account_id = ?1 OR to_account_id = ?1)",
    )?;
    let mut net = 0.0;
    let mut rows = stmt.query(params![account_id])?;
    while let Some(row) = rows.next()? {
        let type_: String = row.get(0)?;
        let amount_base: f64 = row.get(1)?;
        let from: Option<String> = row.get(2)?;
        let to: Option<String> = row.get(3)?;
        net += signed_effect(
            &type_,
            amount_base,
            from.as_deref(),
            to.as_deref(),
            account_id,
        );
    }
    Ok(net)
}

/// What one transaction does to `account_id`'s balance.
///
/// `amount`/`amount_base` are always stored as a positive magnitude, so the
/// sign has to come from `type` and from which side of a transfer this account
/// is on: `account_id` is the transfer's source (debit) and `to_account_id` is
/// its destination (credit).
pub(crate) fn signed_effect(
    type_: &str,
    amount_base: f64,
    from: Option<&str>,
    to: Option<&str>,
    account_id: &str,
) -> f64 {
    match type_ {
        "income" if from == Some(account_id) => amount_base,
        "expense" if from == Some(account_id) => -amount_base,
        "transfer" => {
            let mut effect = 0.0;
            if from == Some(account_id) {
                effect -= amount_base;
            }
            if to == Some(account_id) {
                effect += amount_base;
            }
            effect
        }
        _ => 0.0,
    }
}

/// Every holding of every securities account, derived from the booked trades
/// and the opening positions.
///
/// A database from before the trades (v14) or the opening positions (v15)
/// has no holdings to show, so it answers an empty list rather than failing.
pub fn positions(conn: &Connection) -> rusqlite::Result<Vec<trades::Position>> {
    if !(table_exists(conn, "trades") && table_exists(conn, "opening_positions")) {
        return Ok(Vec::new());
    }
    trades::positions(conn)
}

/// One page of the FX rates history. Rates only ever exist against the
/// deployment's base currency (the server fetches into it), so the base is not
/// a filter. Every field is optional; a missing date bound leaves that side
/// of the range open.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FxRateFilter {
    pub code: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    /// "manual" or "auto"; anything else means both.
    pub source: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

const FX_PAGE_DEFAULT: i64 = 100;
const FX_PAGE_MAX: i64 = 500;

/// Returns `(rows, has_more)`, newest date first. Asks for one row past the
/// page to learn whether another page exists without a separate COUNT.
pub fn fx_rates(
    conn: &Connection,
    base: &str,
    f: &FxRateFilter,
) -> rusqlite::Result<(Vec<Value>, bool)> {
    let mut sql = String::from(
        "SELECT code, base_code, rate_date, rate_to_base, updated_at, manual FROM fx_rates \
         WHERE base_code = ? AND deleted_at IS NULL",
    );
    let mut args: Vec<rusqlite::types::Value> = vec![base.to_string().into()];
    let present = |o: &Option<String>| {
        o.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    if let Some(code) = present(&f.code) {
        sql.push_str(" AND code = ?");
        args.push(code.to_uppercase().into());
    }
    if let Some(from) = present(&f.from) {
        sql.push_str(" AND rate_date >= ?");
        args.push(from.into());
    }
    if let Some(to) = present(&f.to) {
        sql.push_str(" AND rate_date <= ?");
        args.push(to.into());
    }
    match f.source.as_deref() {
        Some("manual") => sql.push_str(" AND manual = 1"),
        Some("auto") => sql.push_str(" AND manual = 0"),
        _ => {}
    }
    let limit = f.limit.unwrap_or(FX_PAGE_DEFAULT).clamp(1, FX_PAGE_MAX);
    let offset = f.offset.unwrap_or(0).max(0);
    sql.push_str(" ORDER BY rate_date DESC, code ASC LIMIT ? OFFSET ?");
    args.push((limit + 1).into());
    args.push(offset.into());

    let mut stmt = conn.prepare(&sql)?;
    let mut rows: Vec<Value> = stmt
        .query_map(rusqlite::params_from_iter(args), |r| {
            Ok(json!({
                "code": r.get::<_, String>(0)?,
                "baseCode": r.get::<_, String>(1)?,
                "rateDate": r.get::<_, String>(2)?,
                "rateToBase": r.get::<_, f64>(3)?,
                "updatedAt": r.get::<_, i64>(4)?,
                "manual": r.get::<_, i64>(5)? != 0,
            }))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let has_more = rows.len() as i64 > limit;
    rows.truncate(limit as usize);
    Ok((rows, has_more))
}

/// The currencies that have rates against `base`, with how many rows each,
/// for the rates page's currency filter.
pub fn fx_rate_codes(conn: &Connection, base: &str) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT code, COUNT(*), MAX(rate_date) FROM fx_rates \
         WHERE base_code = ?1 AND deleted_at IS NULL GROUP BY code ORDER BY code",
    )?;
    let rows = stmt
        .query_map(params![base], |r| {
            Ok(json!({
                "code": r.get::<_, String>(0)?,
                "count": r.get::<_, i64>(1)?,
                "latestDate": r.get::<_, String>(2)?,
            }))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fx_rate(conn: &Connection, code: &str, base: &str, date: &str, manual: bool, deleted: bool) {
        conn.execute(
            "INSERT INTO fx_rates (code, base_code, rate_date, rate_to_base, updated_at, manual, deleted_at)
             VALUES (?1, ?2, ?3, 1.1, 1000, ?4, ?5)",
            params![code, base, date, manual as i64, deleted.then_some(2000i64)],
        )
        .unwrap();
    }

    fn fx_dates(rows: &[Value]) -> Vec<String> {
        rows.iter()
            .map(|r| {
                format!(
                    "{}@{}",
                    r["code"].as_str().unwrap(),
                    r["rateDate"].as_str().unwrap()
                )
            })
            .collect()
    }

    #[test]
    fn fx_rates_filter_by_code_range_and_source() {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        fx_rate(&conn, "USD", "EUR", "2026-01-05", false, false);
        fx_rate(&conn, "USD", "EUR", "2026-01-06", true, false);
        fx_rate(&conn, "USD", "EUR", "2026-01-07", false, true); // deleted
        fx_rate(&conn, "GBP", "EUR", "2026-01-06", false, false);
        fx_rate(&conn, "EUR", "USD", "2026-01-06", false, false); // other base

        let all = fx_rates(&conn, "EUR", &FxRateFilter::default()).unwrap();
        assert_eq!(
            fx_dates(&all.0),
            ["GBP@2026-01-06", "USD@2026-01-06", "USD@2026-01-05"]
        );
        assert!(!all.1);

        let usd = FxRateFilter {
            code: Some("usd".into()),
            ..Default::default()
        };
        assert_eq!(
            fx_dates(&fx_rates(&conn, "EUR", &usd).unwrap().0),
            ["USD@2026-01-06", "USD@2026-01-05"]
        );

        let range = FxRateFilter {
            from: Some("2026-01-06".into()),
            to: Some("2026-01-06".into()),
            ..Default::default()
        };
        assert_eq!(
            fx_dates(&fx_rates(&conn, "EUR", &range).unwrap().0),
            ["GBP@2026-01-06", "USD@2026-01-06"]
        );

        let open_end = FxRateFilter {
            to: Some("2026-01-05".into()),
            ..Default::default()
        };
        assert_eq!(
            fx_dates(&fx_rates(&conn, "EUR", &open_end).unwrap().0),
            ["USD@2026-01-05"]
        );

        let manual = FxRateFilter {
            source: Some("manual".into()),
            ..Default::default()
        };
        assert_eq!(
            fx_dates(&fx_rates(&conn, "EUR", &manual).unwrap().0),
            ["USD@2026-01-06"]
        );
        let auto = FxRateFilter {
            source: Some("auto".into()),
            ..Default::default()
        };
        assert_eq!(fx_rates(&conn, "EUR", &auto).unwrap().0.len(), 2);

        let codes = fx_rate_codes(&conn, "EUR").unwrap();
        assert_eq!(codes.len(), 2);
        assert_eq!(codes[1]["code"], "USD");
        assert_eq!(codes[1]["count"], 2, "the deleted row does not count");
        assert_eq!(codes[1]["latestDate"], "2026-01-06");
    }

    #[test]
    fn fx_rates_page_through_with_has_more() {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        for day in 1..=5 {
            fx_rate(
                &conn,
                "USD",
                "EUR",
                &format!("2026-02-0{day}"),
                false,
                false,
            );
        }
        let page = |offset| FxRateFilter {
            limit: Some(2),
            offset: Some(offset),
            ..Default::default()
        };
        let (p1, more1) = fx_rates(&conn, "EUR", &page(0)).unwrap();
        assert_eq!(fx_dates(&p1), ["USD@2026-02-05", "USD@2026-02-04"]);
        assert!(more1);
        let (p3, more3) = fx_rates(&conn, "EUR", &page(4)).unwrap();
        assert_eq!(fx_dates(&p3), ["USD@2026-02-01"]);
        assert!(!more3);
        let (exact, more_exact) = fx_rates(&conn, "EUR", &page(3)).unwrap();
        assert_eq!(exact.len(), 2);
        assert!(!more_exact, "a full last page has nothing after it");
    }
}
