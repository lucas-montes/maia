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
    /// The identifiers and name the source printed beside the ticker, kept so
    /// the trade can be tied to its instrument. Absent from lines staged
    /// before they were kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cusip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl TradeDetails {
    /// A trade naming its security by ticker only.
    pub fn new(
        side: TradeSide,
        symbol: impl Into<String>,
        quantity: Option<f64>,
        price: Option<f64>,
    ) -> Self {
        Self {
            side,
            symbol: symbol.into(),
            quantity,
            price,
            isin: None,
            cusip: None,
            name: None,
        }
    }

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
            Ok(
                TradeSide::parse(&side)
                    .map(|side| TradeDetails::new(side, symbol, quantity, price)),
            )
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

/// An amount in one currency.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Money {
    pub currency_code: String,
    pub amount: f64,
}

/// One holding of one securities account, derived from its trades at
/// average cost.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    pub account_id: String,
    pub account_name: String,
    /// The instrument held; `None` for trades booked before instruments that
    /// none could be resolved for, which are held by their ticker.
    pub instrument_id: Option<String>,
    /// The instrument's ticker, else the trades' own.
    pub symbol: String,
    pub name: Option<String>,
    pub isin: Option<String>,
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
    /// Dividends and other income tied to the instrument and booked at the
    /// same institution, net of tax tied to it, per currency.
    pub income: Vec<Money>,
}

/// Below this a quantity is zero: share counts come from floats, and a
/// position sold out must not show 1e-15 shares at an absurd average price.
const EPSILON: f64 = 1e-9;

/// Every position of every live securities account, from the live trades
/// and the opening positions. Ordered by account, then symbol.
pub fn positions(conn: &Connection) -> rusqlite::Result<Vec<Position>> {
    positions_until(conn, None)
}

/// What a position is keyed by: its account and its instrument, or its
/// ticker for a trade no instrument was resolved for.
type Key = (String, String);

fn key(account_id: &str, instrument_id: &Option<String>, symbol: &str) -> Key {
    (
        account_id.to_string(),
        match instrument_id {
            Some(id) => format!("i:{id}"),
            None => format!("s:{symbol}"),
        },
    )
}

/// The positions as they stood at the end of `until` (epoch ms), counting
/// only the trades dated up to it; every trade when `None`.
///
/// Average cost: a buy adds its cash to the cost; a sale takes the average
/// cost of the shares it sold off the cost, and the difference between that
/// and its proceeds is the realised gain. A trade's cash is the transfer's
/// amount, so fees are in the cost of a buy and out of the proceeds of a
/// sale.
pub fn positions_until(conn: &Connection, until: Option<i64>) -> rusqlite::Result<Vec<Position>> {
    use std::collections::BTreeMap;

    let mut by_key: BTreeMap<Key, Position> = BTreeMap::new();
    // The institution each securities account is under, for its income.
    let mut roots: BTreeMap<String, Option<String>> = BTreeMap::new();
    let new_position = |account_id: String,
                        account_name: String,
                        instrument_id: Option<String>,
                        symbol: String,
                        name: Option<String>,
                        isin: Option<String>| Position {
        account_id,
        account_name,
        instrument_id,
        symbol,
        name,
        isin,
        currency_code: None,
        quantity: 0.0,
        cost_basis: Some(0.0),
        average_price: None,
        realised_gain: Some(0.0),
        trades: 0,
        opening: None,
        income: Vec::new(),
    };

    let mut stmt = conn.prepare(
        "SELECT o.account_id, a.name, a.root_id, o.instrument_id,
                COALESCE(i.symbol, o.symbol), i.name, i.isin,
                o.quantity, o.cost_basis, o.as_of
         FROM opening_positions o JOIN accounts a ON a.id = o.account_id
         LEFT JOIN instruments i ON i.id = o.instrument_id
         WHERE a.deleted_at IS NULL",
    )?;
    let openings = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, Option<String>>(6)?,
            OpeningPosition {
                quantity: r.get(7)?,
                cost_basis: r.get(8)?,
                as_of: r.get(9)?,
            },
        ))
    })?;
    for opening in openings {
        let (account_id, account_name, root_id, instrument_id, symbol, name, isin, opening) =
            opening?;
        if until.is_some_and(|until| opening.as_of > end_of_day(until)) {
            continue;
        }
        roots.insert(account_id.clone(), root_id);
        let position = by_key
            .entry(key(&account_id, &instrument_id, &symbol))
            .or_insert_with(|| {
                new_position(account_id, account_name, instrument_id, symbol, name, isin)
            });
        position.quantity = opening.quantity;
        position.cost_basis = Some(opening.cost_basis);
        position.opening = Some(opening);
    }

    // The securities account is the side the shares are in: where a buy's
    // cash went, where a sale's came from. A buy before a sale on the same
    // day, so a day's round trip does not sell shares it has not bought yet.
    let mut stmt = conn.prepare(
        "SELECT a.id, a.name, a.root_id, tr.instrument_id,
                COALESCE(i.symbol, NULLIF(tr.symbol, ''), tr.symbol), i.name, i.isin,
                tr.side, tr.quantity, t.amount, t.currency_code, t.date
         FROM trades tr
         JOIN transactions t ON t.id = tr.transaction_id
         JOIN accounts a ON a.id =
             CASE tr.side WHEN 'buy' THEN t.to_account_id ELSE t.account_id END
         LEFT JOIN instruments i ON i.id = tr.instrument_id
         WHERE t.deleted_at IS NULL AND a.deleted_at IS NULL
           AND (?1 IS NULL OR t.date <= ?1)
         ORDER BY t.date, tr.side = 'sell', t.id",
    )?;
    let trades = stmt.query_map([until.map(end_of_day)], |r| {
        Ok((
            (
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
            ),
            r.get::<_, String>(7)?,
            r.get::<_, Option<f64>>(8)?,
            r.get::<_, f64>(9)?,
            r.get::<_, String>(10)?,
            r.get::<_, i64>(11)?,
        ))
    })?;
    for trade in trades {
        let (held, side, quantity, cash, currency, date) = trade?;
        let (account_id, account_name, root_id, instrument_id, symbol, name, isin) = held;
        roots.insert(account_id.clone(), root_id);
        let position = by_key
            .entry(key(&account_id, &instrument_id, &symbol))
            .or_insert_with(|| {
                new_position(account_id, account_name, instrument_id, symbol, name, isin)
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

    // Income tied to an instrument counts on the institution's positions in
    // it: a dividend is booked on the cash account, the shares sit beside it.
    let mut stmt = conn.prepare(
        "SELECT ti.instrument_id, a.root_id, t.currency_code,
                SUM(CASE t.type WHEN 'expense' THEN -t.amount ELSE t.amount END)
         FROM transaction_instruments ti
         JOIN transactions t ON t.id = ti.transaction_id
         JOIN accounts a ON a.id = t.account_id
         WHERE t.deleted_at IS NULL AND (?1 IS NULL OR t.date <= ?1)
         GROUP BY ti.instrument_id, a.root_id, t.currency_code
         ORDER BY t.currency_code",
    )?;
    let income: Vec<(String, Option<String>, Money)> = stmt
        .query_map([until.map(end_of_day)], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                Money {
                    currency_code: r.get(2)?,
                    amount: r.get(3)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    for position in by_key.values_mut() {
        let Some(instrument_id) = &position.instrument_id else {
            continue;
        };
        let root = roots.get(&position.account_id).cloned().flatten();
        position.income = income
            .iter()
            .filter(|(id, income_root, _)| id == instrument_id && *income_root == root)
            .map(|(_, _, money)| money.clone())
            .collect();
    }

    let mut positions: Vec<Position> = by_key
        .into_values()
        .map(|mut position| {
            position.average_price = match position.cost_basis {
                Some(cost) if position.quantity > EPSILON => Some(cost / position.quantity),
                _ => None,
            };
            position
        })
        .collect();
    positions.sort_by(|a, b| {
        (&a.account_id, &a.symbol, &a.instrument_id).cmp(&(
            &b.account_id,
            &b.symbol,
            &b.instrument_id,
        ))
    });
    Ok(positions)
}

/// The last millisecond of the UTC day `ms` falls in: an opening position is
/// the holding at the end of its day.
fn end_of_day(ms: i64) -> i64 {
    const DAY: i64 = 86_400_000;
    ms.div_euclid(DAY) * DAY + DAY - 1
}
