//! Trades: what a booked transfer between a broker's cash and securities
//! accounts bought or sold.
//!
//! The transfer is an ordinary transaction, at the cash the trade moved; the
//! trade's details live beside it in the server-only `trades` table, keyed by
//! the transaction. A transaction with no row here is a movement. Positions
//! are derived from these rows, never stored.


use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// Which way a trade went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TradeSide {
    Buy,
    Sell,
}

impl TradeSide {
    /// The side a broker's action names (`Bought`, `Market sell`, `BUY`,
    /// `Reinvest`...), or `None` when it names neither.
    pub fn from_action(action: &str) -> Option<Self> {
        let lower = action.to_lowercase();
        if lower.contains("sell") || lower.contains("sold") {
            Some(Self::Sell)
        } else if ["buy", "bought", "reinvest"]
            .iter()
            .any(|needle| lower.contains(needle))
        {
            Some(Self::Buy)
        } else {
            None
        }
    }

    /// The sign a cash amount has for this side: a buy spends, a sale receives.
    pub fn cash_sign(self) -> f64 {
        match self {
            Self::Buy => -1.0,
            Self::Sell => 1.0,
        }
    }
}

/// The structured part of a trade line, kept so the trade can be booked and
/// the positions derived without re-reading the provider's raw row. The store
/// writes it into the line's `metadata_json` under `"trade"`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TradeDetails {
    pub side: TradeSide,
    pub symbol: String,
    /// Always positive: the side says which way the shares went.
    pub quantity: Option<f64>,
    pub price: Option<f64>,
}

impl TradeDetails {
    /// The cash a trade moved, signed by its side: the broker's figure when it
    /// gives one, otherwise quantity × price, otherwise zero. The broker's own
    /// sign is not trusted -- exports disagree on it -- the side is.
    pub fn cash_amount(&self, reported: Option<f64>) -> f64 {
        let magnitude = match reported {
            Some(value) if value != 0.0 => value.abs(),
            _ => match (self.quantity, self.price) {
                (Some(quantity), Some(price)) => (quantity * price).abs(),
                _ => 0.0,
            },
        };
        self.side.cash_sign() * magnitude
    }
}

impl TradeSide {
    /// The value stored in `trades.side`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Buy => "buy",
            Self::Sell => "sell",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "buy" => Some(Self::Buy),
            "sell" => Some(Self::Sell),
            _ => None,
        }
    }
}


/// What `transaction_id` traded, or `None` when it is a movement.
pub fn trade_of(conn: &Connection, transaction_id: &str) -> rusqlite::Result<Option<TradeDetails>> {
    conn.query_row(
        "SELECT side, symbol, quantity, price FROM trades WHERE transaction_id=?1",
        params![transaction_id],
        |row| {
            let side: String = row.get(0)?;
            let symbol: String = row.get(1)?;
            let quantity: Option<f64> = row.get(2)?;
            let price: Option<f64> = row.get(3)?;
            // The table's CHECK keeps `side` to the two known values.
            Ok(TradeSide::parse(&side).map(|side| TradeDetails {
                side,
                symbol,
                quantity,
                price,
            }))
        },
    )
    .optional()
    .map(Option::flatten)
}

/// What a securities account held before the trades the statements show, as
/// the user stated it: the holding at the end of `as_of`, and what it cost.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpeningPosition {
    pub quantity: f64,
    /// The total paid for `quantity`, not a price per share.
    pub cost_basis: f64,
    /// Epoch milliseconds. Trades dated after this day count; the ones on or
    /// before it are already in the holding.
    pub as_of: i64,
}

/// One holding of one securities account, derived from its trades at
/// average cost.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    pub account_id: String,
    pub account_name: String,
    pub symbol: String,
    /// The currency of the trades' cash, when there were any.
    pub currency_code: Option<String>,
    /// Shares held now; zero for a position that was sold out, negative when
    /// the trades sold more than they and the opening position account for.
    pub quantity: f64,
    /// What the shares held now cost. `None` once a sale took shares nothing
    /// says the cost of -- more than were held, or a trade with no quantity --
    /// until an opening position says what was there.
    pub cost_basis: Option<f64>,
    pub average_price: Option<f64>,
    /// Proceeds of the sales less the average cost of the shares sold. Not
    /// income: it is shown beside the position, never booked.
    pub realised_gain: Option<f64>,
    /// The trades counted, which excludes those on or before the opening
    /// position's day.
    pub trades: usize,
    pub opening: Option<OpeningPosition>,
}

/// Below this a quantity is zero: share counts come from floats, and a
/// position sold out must not show 1e-15 shares at an absurd average price.
const EPSILON: f64 = 1e-9;

/// Every position of every live securities account, from the live trades
/// and the opening positions. Ordered by account, then symbol.
///
/// Average cost: a buy adds its cash to the cost; a sale takes the average
/// cost of the shares it sold off the cost, and the difference between that
/// and its proceeds is the realised gain. A trade's cash is the transfer's
/// amount, so fees are in the cost of a buy and out of the proceeds of a
/// sale.
pub fn positions(conn: &Connection) -> rusqlite::Result<Vec<Position>> {
    use std::collections::BTreeMap;

    let mut by_key: BTreeMap<(String, String), Position> = BTreeMap::new();

    let mut stmt = conn.prepare(
        "SELECT o.account_id, a.name, o.symbol, o.quantity, o.cost_basis, o.as_of
         FROM opening_positions o JOIN accounts a ON a.id = o.account_id
         WHERE a.deleted_at IS NULL",
    )?;
    let openings = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            OpeningPosition {
                quantity: r.get(3)?,
                cost_basis: r.get(4)?,
                as_of: r.get(5)?,
            },
        ))
    })?;
    for opening in openings {
        let (account_id, account_name, symbol, opening) = opening?;
        by_key.insert(
            (account_id.clone(), symbol.clone()),
            Position {
                account_id,
                account_name,
                symbol,
                currency_code: None,
                quantity: opening.quantity,
                cost_basis: Some(opening.cost_basis),
                average_price: None,
                realised_gain: Some(0.0),
                trades: 0,
                opening: Some(opening),
            },
        );
    }

    // The securities account is the side the shares are in: where a buy's
    // cash went, where a sale's came from. A buy before a sale on the same
    // day, so a day's round trip does not sell shares it has not bought yet.
    let mut stmt = conn.prepare(
        "SELECT a.id, a.name, tr.symbol, tr.side, tr.quantity, t.amount,
                t.currency_code, t.date
         FROM trades tr
         JOIN transactions t ON t.id = tr.transaction_id
         JOIN accounts a ON a.id =
             CASE tr.side WHEN 'buy' THEN t.to_account_id ELSE t.account_id END
         WHERE t.deleted_at IS NULL AND a.deleted_at IS NULL
         ORDER BY t.date, tr.side = 'sell', t.id",
    )?;
    let trades = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<f64>>(4)?,
            r.get::<_, f64>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, i64>(7)?,
        ))
    })?;
    for trade in trades {
        let (account_id, account_name, symbol, side, quantity, cash, currency, date) = trade?;
        let position = by_key
            .entry((account_id.clone(), symbol.clone()))
            .or_insert_with(|| Position {
                account_id,
                account_name,
                symbol,
                currency_code: None,
                quantity: 0.0,
                cost_basis: Some(0.0),
                average_price: None,
                realised_gain: Some(0.0),
                trades: 0,
                opening: None,
            });
        if position
            .opening
            .as_ref()
            .is_some_and(|o| date <= end_of_day(o.as_of))
        {
            continue;
        }
        position.trades += 1;
        position.currency_code.get_or_insert(currency);
        let cash = cash.abs();
        let Some(quantity) = quantity.map(f64::abs) else {
            // A trade with no share count: the holding is no longer known.
            position.cost_basis = None;
            position.realised_gain = None;
            continue;
        };
        match TradeSide::parse(&side) {
            Some(TradeSide::Buy) => {
                position.quantity += quantity;
                position.cost_basis = position.cost_basis.map(|cost| cost + cash);
            }
            Some(TradeSide::Sell) => {
                let held = position.quantity;
                match position.cost_basis {
                    Some(cost) if held + EPSILON >= quantity && held > EPSILON => {
                        let sold_cost = cost / held * quantity;
                        position.cost_basis = Some(cost - sold_cost);
                        position.realised_gain =
                            position.realised_gain.map(|gain| gain + cash - sold_cost);
                    }
                    // More shares sold than anything says were held: what the
                    // rest cost, and so what the sale gained, is unknown.
                    _ => {
                        position.cost_basis = None;
                        position.realised_gain = None;
                    }
                }
                position.quantity -= quantity;
            }
            None => {}
        }
        if position.quantity.abs() < EPSILON {
            position.quantity = 0.0;
            if position.cost_basis.is_some() {
                position.cost_basis = Some(0.0);
            }
        }
    }

    Ok(by_key
        .into_values()
        .map(|mut position| {
            position.average_price = match position.cost_basis {
                Some(cost) if position.quantity > EPSILON => Some(cost / position.quantity),
                _ => None,
            };
            position
        })
        .collect())
}

/// The last millisecond of the UTC day `ms` falls in: an opening position is
/// the holding at the end of its day.
fn end_of_day(ms: i64) -> i64 {
    const DAY: i64 = 86_400_000;
    ms.div_euclid(DAY) * DAY + DAY - 1
}
