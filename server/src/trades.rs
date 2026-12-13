//! Trades: what a booked transfer between a broker's cash and securities
//! accounts bought or sold.
//!
//! The transfer is an ordinary transaction, at the cash the trade moved; the
//! trade's details live beside it in the server-only `trades` table, keyed by
//! the transaction. A transaction with no row here is a movement. Positions
//! are derived from these rows, never stored.
//!
//! The read side (the types, [`trade_of`] and [`positions`]) lives in
//! `maia_read::trades` so the desktop can derive positions too; this module
//! adds the writes, which only the server does.

use rusqlite::{Connection, params};

pub use maia_read::trades::*;

/// Records what `transaction_id` traded. Booking the same line again rewrites
/// the row rather than failing, the way the booked transaction itself is
/// rewritten.
pub fn record_trade(
    conn: &Connection,
    transaction_id: &str,
    trade: &TradeDetails,
    instrument_id: Option<&str>,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO trades
            (transaction_id, side, symbol, quantity, price, instrument_id, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
         ON CONFLICT(transaction_id) DO UPDATE SET
            side=excluded.side, symbol=excluded.symbol,
            quantity=excluded.quantity, price=excluded.price,
            instrument_id=excluded.instrument_id, updated_at=excluded.updated_at",
        params![
            transaction_id,
            trade.side.as_str(),
            trade.symbol,
            trade.quantity,
            trade.price,
            instrument_id,
            now
        ],
    )?;
    Ok(())
}

/// States what a securities account held of `symbol` before its trades,
/// replacing what was stated before.
pub fn set_opening_position(
    conn: &Connection,
    account_id: &str,
    symbol: &str,
    instrument_id: Option<&str>,
    opening: &OpeningPosition,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO opening_positions
            (account_id, symbol, instrument_id, quantity, cost_basis, as_of, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
         ON CONFLICT(account_id, symbol) DO UPDATE SET
            instrument_id=excluded.instrument_id,
            quantity=excluded.quantity, cost_basis=excluded.cost_basis,
            as_of=excluded.as_of, updated_at=excluded.updated_at",
        params![
            account_id,
            symbol,
            instrument_id,
            opening.quantity,
            opening.cost_basis,
            opening.as_of,
            now
        ],
    )?;
    Ok(())
}

/// Removes a stated opening position; returns whether there was one.
pub fn clear_opening_position(
    conn: &Connection,
    account_id: &str,
    symbol: &str,
) -> rusqlite::Result<bool> {
    let removed = conn.execute(
        "DELETE FROM opening_positions WHERE account_id=?1 AND symbol=?2",
        params![account_id, symbol],
    )?;
    Ok(removed > 0)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    const DAY: i64 = 86_400_000;

    /// A broker with a cash and a securities account.
    fn broker(conn: &Connection) {
        for (id, name, type_) in [
            ("cash", "Firstrade", "cash"),
            ("sec", "Firstrade Securities", "securities"),
        ] {
            conn.execute(
                "INSERT INTO accounts (id, name, type, opening_balance, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 0.0, 1, 1)",
                params![id, name, type_],
            )
            .unwrap();
        }
    }

    /// Books a trade the way the import does: a transfer between the two
    /// accounts at the cash it moved, with its details beside it.
    fn book(
        conn: &Connection,
        id: &str,
        day: i64,
        side: TradeSide,
        symbol: &str,
        quantity: f64,
        cash: f64,
    ) {
        let (from, to) = match side {
            TradeSide::Buy => ("cash", "sec"),
            TradeSide::Sell => ("sec", "cash"),
        };
        conn.execute(
            "INSERT INTO transactions
                (id, type, amount, currency_code, amount_base, rate_used, account_id,
                 to_account_id, date, created_at)
             VALUES (?1, 'transfer', ?2, 'USD', ?2, 1.0, ?3, ?4, ?5, 1)",
            params![id, cash, from, to, day * DAY],
        )
        .unwrap();
        let trade = TradeDetails::new(
            side,
            symbol.to_string(),
            Some(quantity),
            Some(cash / quantity),
        );
        record_trade(conn, id, &trade, None, 1).unwrap();
    }

    fn close(a: Option<f64>, b: f64) -> bool {
        a.is_some_and(|a| (a - b).abs() < 1e-6)
    }

    #[test]
    fn a_position_is_held_at_average_cost_and_a_sale_realises_against_it() {
        let pool = db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        broker(&conn);
        book(&conn, "b1", 1, TradeSide::Buy, "VOO", 2.0, 200.0);
        book(&conn, "b2", 2, TradeSide::Buy, "VOO", 1.0, 130.0);
        book(&conn, "s1", 3, TradeSide::Sell, "VOO", 1.0, 150.0);

        let positions = positions(&conn).unwrap();
        assert_eq!(positions.len(), 1);
        let voo = &positions[0];
        assert_eq!(voo.account_name, "Firstrade Securities");
        assert_eq!(voo.quantity, 2.0);
        assert!(close(voo.cost_basis, 220.0), "{voo:?}");
        assert!(close(voo.average_price, 110.0), "{voo:?}");
        assert!(close(voo.realised_gain, 40.0), "{voo:?}");
        assert_eq!(voo.trades, 3);
        assert_eq!(voo.currency_code.as_deref(), Some("USD"));
    }

    /// A position sold out keeps its gain and shows no shares, not float dust
    /// at an absurd average price.
    #[test]
    fn a_position_sold_out_shows_its_gain_and_nothing_held() {
        let pool = db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        broker(&conn);
        book(&conn, "b1", 1, TradeSide::Buy, "NVDA", 3.0, 355.23);
        book(&conn, "s1", 2, TradeSide::Sell, "NVDA", 3.0, 359.75);
        let nvda = &positions(&conn).unwrap()[0];
        assert_eq!(nvda.quantity, 0.0);
        assert_eq!(nvda.cost_basis, Some(0.0));
        assert_eq!(nvda.average_price, None);
        assert!(close(nvda.realised_gain, 4.52), "{nvda:?}");
    }

    /// The export starts after the first purchase, so a sale takes shares no
    /// trade bought: what they cost is unknown, and says so, rather than a
    /// gain computed from nothing.
    #[test]
    fn selling_shares_no_trade_bought_leaves_the_cost_unknown() {
        let pool = db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        broker(&conn);
        book(&conn, "s1", 1, TradeSide::Sell, "INTC", 60.0, 2_636.47);
        book(&conn, "b1", 2, TradeSide::Buy, "INTC", 25.0, 533.20);
        let intc = &positions(&conn).unwrap()[0];
        assert_eq!(intc.quantity, -35.0);
        assert_eq!(intc.cost_basis, None);
        assert_eq!(intc.realised_gain, None);
        assert_eq!(intc.average_price, None);
    }

    /// An opening position says what was there: the sale realises against it,
    /// and the trades on or before its day are already in it.
    #[test]
    fn an_opening_position_supplies_what_the_trades_do_not() {
        let pool = db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        broker(&conn);
        book(&conn, "old", 1, TradeSide::Buy, "INTC", 100.0, 2_000.0);
        book(&conn, "s1", 3, TradeSide::Sell, "INTC", 60.0, 2_636.47);
        book(&conn, "b1", 4, TradeSide::Buy, "INTC", 25.0, 533.20);
        let opening = OpeningPosition {
            quantity: 100.0,
            cost_basis: 2_000.0,
            as_of: DAY + 5,
        };
        set_opening_position(&conn, "sec", "INTC", None, &opening, 1).unwrap();

        let intc = &positions(&conn).unwrap()[0];
        assert_eq!(intc.trades, 2, "the buy on the opening's day is in it");
        assert_eq!(intc.quantity, 65.0);
        assert!(close(intc.realised_gain, 2_636.47 - 1_200.0), "{intc:?}");
        assert!(close(intc.cost_basis, 800.0 + 533.20), "{intc:?}");
        assert_eq!(intc.opening, Some(opening));

        assert!(clear_opening_position(&conn, "sec", "INTC").unwrap());
        assert_eq!(positions(&conn).unwrap()[0].opening, None);
        assert!(!clear_opening_position(&conn, "sec", "INTC").unwrap());
    }

    /// Two spellings of one fund are one instrument, so one position, named
    /// by the instrument; a dividend tied to it is its income.
    #[test]
    fn a_position_is_held_by_instrument_with_its_income() {
        let pool = db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        broker(&conn);
        book(&conn, "b1", 1, TradeSide::Buy, "VWCE", 1.0, 100.0);
        book(&conn, "b2", 2, TradeSide::Buy, "VWCEd_EQ", 1.0, 110.0);
        let fund = crate::instruments::SecurityRef {
            isin: Some("IE00BK5BQT80".into()),
            name: Some("Vanguard FTSE All-World (Acc)".into()),
            ..Default::default()
        };
        let id = crate::instruments::resolve(&conn, "t212", &fund, 1)
            .unwrap()
            .unwrap()
            .instrument_id;
        conn.execute("UPDATE trades SET instrument_id = ?1", [&id])
            .unwrap();
        conn.execute(
            "INSERT INTO transactions
                (id, type, amount, currency_code, amount_base, rate_used, account_id, date, created_at)
             VALUES ('d1', 'income', 3.5, 'USD', 3.5, 1.0, 'cash', ?1, 1)",
            [3 * DAY],
        )
        .unwrap();
        crate::instruments::tie_transaction(&conn, "d1", &id).unwrap();

        let all = positions(&conn).unwrap();
        assert_eq!(all.len(), 1, "{all:?}");
        let fund = &all[0];
        assert_eq!(fund.quantity, 2.0);
        assert_eq!(fund.name.as_deref(), Some("Vanguard FTSE All-World (Acc)"));
        assert_eq!(fund.isin.as_deref(), Some("IE00BK5BQT80"));
        assert_eq!(
            fund.income,
            [Money {
                currency_code: "USD".into(),
                amount: 3.5
            }]
        );
        // As the statement of day 1 saw it: one share, no income yet.
        let then = positions_until(&conn, Some(DAY)).unwrap();
        assert_eq!(then[0].quantity, 1.0);
        assert!(then[0].income.is_empty());
    }

    /// A trade the user deleted is not money that moved.
    #[test]
    fn a_deleted_trade_is_not_counted() {
        let pool = db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        broker(&conn);
        book(&conn, "b1", 1, TradeSide::Buy, "VOO", 1.0, 500.0);
        book(&conn, "b2", 2, TradeSide::Buy, "VOO", 1.0, 520.0);
        conn.execute("UPDATE transactions SET deleted_at=5 WHERE id='b2'", [])
            .unwrap();
        let voo = &positions(&conn).unwrap()[0];
        assert_eq!(voo.quantity, 1.0);
        assert_eq!(voo.trades, 1);
    }
    fn transaction(conn: &Connection, id: &str) {
        conn.execute(
            "INSERT INTO transactions
                (id, type, amount, currency_code, amount_base, rate_used, date, created_at)
             VALUES (?1, 'transfer', 696.72, 'USD', 696.72, 1.0, 1, 1)",
            params![id],
        )
        .unwrap();
    }

    fn voo() -> TradeDetails {
        TradeDetails::new(TradeSide::Buy, "VOO".to_string(), Some(1.0), Some(696.7199))
    }

    #[test]
    fn a_transaction_with_no_trade_is_a_movement() {
        let pool = db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        transaction(&conn, "t1");
        assert_eq!(trade_of(&conn, "t1").unwrap(), None);
    }

    #[test]
    fn a_recorded_trade_is_read_back_and_rewritten_on_rebooking() {
        let pool = db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        transaction(&conn, "t1");
        record_trade(&conn, "t1", &voo(), None, 10).unwrap();
        assert_eq!(trade_of(&conn, "t1").unwrap(), Some(voo()));

        let corrected = TradeDetails {
            quantity: Some(2.0),
            ..voo()
        };
        record_trade(&conn, "t1", &corrected, None, 20).unwrap();
        assert_eq!(trade_of(&conn, "t1").unwrap(), Some(corrected));
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM trades", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1);
    }

    /// The trade belongs to its transaction: removing the transaction removes
    /// it, so no trade is left describing money that is not there.
    #[test]
    fn a_trade_goes_with_its_transaction() {
        let pool = db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        transaction(&conn, "t1");
        record_trade(&conn, "t1", &voo(), None, 10).unwrap();
        conn.execute("DELETE FROM transactions WHERE id='t1'", [])
            .unwrap();
        assert_eq!(trade_of(&conn, "t1").unwrap(), None);
    }

    /// A trade cannot describe a transaction that does not exist, nor a side
    /// the positions would not know how to count.
    #[test]
    fn the_table_refuses_an_orphan_or_an_unknown_side() {
        let pool = db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        assert!(record_trade(&conn, "missing", &voo(), None, 10).is_err());
        transaction(&conn, "t1");
        assert!(
            conn.execute(
                "INSERT INTO trades (transaction_id, side, symbol, created_at)
                 VALUES ('t1', 'short', 'VOO', 1)",
                [],
            )
            .is_err()
        );
    }
}
