//! Instruments: the securities a broker holds, as their own records.
//!
//! A trade names its security as the source printed it (`VWCE`, `VWCEd_EQ`, a
//! Firstrade PDF row with only a CUSIP). An instrument is what that names: one
//! row with a ticker, an ISIN and a CUSIP, any of which finds it. A US ISIN is
//! `US` + the CUSIP + a check digit, so each gives the other.
//!
//! This module holds the identifiers' rules and the reads. Resolving a row to
//! an instrument writes, so it lives in the server (`maia::instruments`).

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// The value a character has in an ISIN or CUSIP check: a digit itself,
/// a letter 10 (A) to 35 (Z).
fn char_value(c: char) -> Option<u32> {
    match c {
        '0'..='9' => c.to_digit(10),
        'A'..='Z' => Some(c as u32 - 'A' as u32 + 10),
        _ => None,
    }
}

/// The check digit of an ISIN's first eleven characters: the letters become
/// their values (A = 10 … Z = 35), and the Luhn check runs over the digits.
pub fn isin_check_digit(body: &str) -> Option<char> {
    if body.len() != 11 || !body[..2].chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    let mut digits = Vec::new();
    for c in body.chars() {
        let value = char_value(c)?;
        if value >= 10 {
            digits.push(value / 10);
        }
        digits.push(value % 10);
    }
    // Luhn: double every second digit counting from the right, the rightmost
    // first, because the check digit will sit to its right.
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &d)| {
            if i % 2 == 0 {
                let doubled = d * 2;
                doubled / 10 + doubled % 10
            } else {
                d
            }
        })
        .sum();
    char::from_digit((10 - sum % 10) % 10, 10)
}

/// The check digit of a CUSIP's first eight characters.
pub fn cusip_check_digit(body: &str) -> Option<char> {
    if body.len() != 8 {
        return None;
    }
    let mut sum = 0;
    for (i, c) in body.chars().enumerate() {
        let mut value = match c {
            '*' => 36,
            '@' => 37,
            '#' => 38,
            _ => char_value(c)?,
        };
        if i % 2 == 1 {
            value *= 2;
        }
        sum += value / 10 + value % 10;
    }
    char::from_digit((10 - sum % 10) % 10, 10)
}

/// The ISIN in canonical form (trimmed, upper case) when its check digit is
/// right; `None` for anything else.
pub fn valid_isin(raw: &str) -> Option<String> {
    let isin = raw.trim().to_uppercase();
    (isin.len() == 12
        && isin.is_ascii()
        && isin_check_digit(&isin[..11]) == isin[11..].chars().next())
    .then_some(isin)
}

/// The CUSIP in canonical form when its check digit is right.
pub fn valid_cusip(raw: &str) -> Option<String> {
    let cusip = raw.trim().to_uppercase();
    (cusip.len() == 9
        && cusip.is_ascii()
        && cusip_check_digit(&cusip[..8]) == cusip[8..].chars().next())
    .then_some(cusip)
}

/// The US ISIN a CUSIP gives: `US` + the CUSIP + its check digit.
pub fn isin_from_cusip(cusip: &str) -> Option<String> {
    let cusip = valid_cusip(cusip)?;
    let body = format!("US{cusip}");
    let check = isin_check_digit(&body)?;
    Some(format!("{body}{check}"))
}

/// The CUSIP inside a US or Canadian ISIN.
pub fn cusip_from_isin(isin: &str) -> Option<String> {
    let isin = valid_isin(isin)?;
    if !(isin.starts_with("US") || isin.starts_with("CA")) {
        return None;
    }
    valid_cusip(&isin[2..11])
}

/// What one row says about its security: whatever the source printed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SecurityRef {
    pub symbol: Option<String>,
    pub isin: Option<String>,
    pub cusip: Option<String>,
    pub name: Option<String>,
    pub currency_code: Option<String>,
}

impl SecurityRef {
    /// The row's keys in canonical form: a blank ticker is none, an ISIN or
    /// CUSIP with a bad check digit is dropped (a misread is not a key), and
    /// each of ISIN and CUSIP is filled from the other when it can be.
    pub fn normalized(&self) -> Self {
        let text = |value: &Option<String>| {
            value
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
        };
        let symbol = text(&self.symbol).map(|s| s.to_uppercase());
        let mut isin = text(&self.isin).and_then(|v| valid_isin(&v));
        let mut cusip = text(&self.cusip).and_then(|v| valid_cusip(&v));
        if isin.is_none() {
            isin = cusip.as_deref().and_then(isin_from_cusip);
        }
        if cusip.is_none() {
            cusip = isin.as_deref().and_then(cusip_from_isin);
        }
        Self {
            symbol,
            isin,
            cusip,
            name: text(&self.name),
            currency_code: text(&self.currency_code).map(|c| c.to_uppercase()),
        }
    }

    /// Whether the row names a security at all.
    pub fn is_empty(&self) -> bool {
        self.symbol.is_none() && self.isin.is_none() && self.cusip.is_none()
    }

    /// The security a stored statement line names, from its `metadata_json`,
    /// whatever source wrote it: the trade's details first, then the keys the
    /// parsers keep beside them (`symbol`/`ticker`, `isin`, `cusip`,
    /// `instrument` for the name).
    pub fn from_metadata(metadata: &serde_json::Value, currency_code: Option<&str>) -> Self {
        let get = |object: Option<&serde_json::Value>, key: &str| {
            object
                .and_then(|o| o.get(key))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
        };
        let trade = metadata.get("trade");
        let top = Some(metadata);
        Self {
            symbol: get(trade, "symbol")
                .or_else(|| get(top, "symbol"))
                .or_else(|| get(top, "ticker")),
            isin: get(trade, "isin").or_else(|| get(top, "isin")),
            cusip: get(trade, "cusip").or_else(|| get(top, "cusip")),
            name: get(trade, "name").or_else(|| get(top, "instrument")),
            currency_code: currency_code.map(str::to_owned),
        }
        .normalized()
    }
}

/// One security.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instrument {
    pub id: String,
    /// The ticker shown; `None` when no source has given one yet.
    pub symbol: Option<String>,
    pub isin: Option<String>,
    pub cusip: Option<String>,
    pub name: Option<String>,
    pub currency_code: Option<String>,
    pub kind: String,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Instrument {
    /// What to call it: the ticker, else the name, else an identifier.
    pub fn label(&self) -> String {
        self.symbol
            .clone()
            .or_else(|| self.name.clone())
            .or_else(|| self.isin.clone())
            .or_else(|| self.cusip.clone())
            .unwrap_or_else(|| self.id.clone())
    }
}

/// The kinds an instrument can be.
pub const KINDS: [&str; 5] = ["etf", "stock", "fund", "bond", "other"];

pub const COLUMNS: &str =
    "id, symbol, isin, cusip, name, currency_code, kind, created_at, updated_at";

pub fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Instrument> {
    Ok(Instrument {
        id: r.get(0)?,
        symbol: r.get(1)?,
        isin: r.get(2)?,
        cusip: r.get(3)?,
        name: r.get(4)?,
        currency_code: r.get(5)?,
        kind: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<Instrument>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM instruments WHERE id = ?1"),
        params![id],
        from_row,
    )
    .optional()
}

/// Every instrument, by what it is called.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Instrument>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM instruments
         ORDER BY COALESCE(symbol, name, isin, cusip) COLLATE NOCASE, id"
    ))?;
    stmt.query_map([], from_row)?.collect()
}

fn find(conn: &Connection, column: &str, value: &str) -> rusqlite::Result<Option<Instrument>> {
    // `column` is one of the literals in [`lookup`], never input.
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM instruments WHERE {column} = ?1"),
        params![value],
        from_row,
    )
    .optional()
}

/// The instrument with this ISIN or CUSIP.
pub fn by_key(
    conn: &Connection,
    column: &str,
    value: &str,
) -> rusqlite::Result<Option<Instrument>> {
    match column {
        "isin" | "cusip" => find(conn, column, value),
        _ => Ok(None),
    }
}

/// Whether the row's ISIN or CUSIP differs from one the instrument has.
pub fn contradicts(instrument: &Instrument, row: &SecurityRef) -> bool {
    let differs = |have: &Option<String>, given: &Option<String>| matches!((have, given), (Some(a), Some(b)) if a != b);
    differs(&instrument.isin, &row.isin) || differs(&instrument.cusip, &row.cusip)
}

/// The instrument an alias of `source` names.
pub fn aliased(conn: &Connection, source: &str, symbol: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT instrument_id FROM instrument_aliases WHERE source = ?1 AND symbol = ?2",
        params![source, symbol],
        |r| r.get(0),
    )
    .optional()
}

/// The instrument a row names for `source`, without writing anything; `None`
/// when none matches. Most certain key first: the ISIN (or the one the
/// CUSIP gives), the CUSIP, the source's alias for the ticker, then the one
/// instrument with that ticker whose ISIN and CUSIP do not contradict the
/// row's. Two that fit is a ticker that alone cannot say which: none.
pub fn lookup(
    conn: &Connection,
    source: &str,
    row: &SecurityRef,
) -> rusqlite::Result<Option<Instrument>> {
    let row = row.normalized();
    if let Some(isin) = &row.isin
        && let Some(found) = find(conn, "isin", isin)?
    {
        return Ok(Some(found));
    }
    if let Some(cusip) = &row.cusip
        && let Some(found) = find(conn, "cusip", cusip)?
    {
        return Ok(Some(found));
    }
    let Some(symbol) = &row.symbol else {
        return Ok(None);
    };
    if let Some(id) = aliased(conn, source, symbol)?
        && let Some(found) = get(conn, &id)?.filter(|i| !contradicts(i, &row))
    {
        return Ok(Some(found));
    }
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM instruments WHERE symbol = ?1 ORDER BY created_at, id"
    ))?;
    let fitting: Vec<Instrument> = stmt
        .query_map(params![symbol], from_row)?
        .filter(|i| i.as_ref().map_or(true, |i| !contradicts(i, &row)))
        .collect::<rusqlite::Result<_>>()?;
    Ok(if fitting.len() == 1 {
        fitting.into_iter().next()
    } else {
        None
    })
}

/// A ticker as one source prints it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Alias {
    pub source: String,
    pub symbol: String,
}

pub fn aliases(conn: &Connection, instrument_id: &str) -> rusqlite::Result<Vec<Alias>> {
    let mut stmt = conn.prepare(
        "SELECT source, symbol FROM instrument_aliases WHERE instrument_id = ?1
         ORDER BY source, symbol",
    )?;
    stmt.query_map(params![instrument_id], |r| {
        Ok(Alias {
            source: r.get(0)?,
            symbol: r.get(1)?,
        })
    })?
    .collect()
}

/// A share count as a statement prints it: no trailing zeros.
fn shares(quantity: f64) -> String {
    let text = format!("{quantity:.6}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The statement's holdings against the positions its institution's trades
/// make at its period end: one warning per security that differs ("VOO: the
/// statement holds 6, the trades make 5"), and per position the trades make
/// that the statement does not list. Nothing for a statement with no
/// holdings (a CSV, a PDF read before holdings were) or no account yet.
pub fn holdings_check(conn: &Connection, statement_id: &str) -> rusqlite::Result<Vec<String>> {
    let Some((source, parsed, period_end, root_id)) = conn
        .query_row(
            "SELECT s.source, s.parsed_json, s.period_end, a.root_id
             FROM bank_statements s LEFT JOIN accounts a ON a.id = s.account_id
             WHERE s.id = ?1",
            params![statement_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(Vec::new());
    };
    let holdings: Vec<serde_json::Value> = parsed
        .and_then(|p| serde_json::from_str::<serde_json::Value>(&p).ok())
        .and_then(|p| p.get("holdings").and_then(|h| h.as_array()).cloned())
        .unwrap_or_default();
    let (Some(root_id), Some(end)) = (
        root_id,
        period_end.and_then(|d| chrono::NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok()),
    ) else {
        return Ok(Vec::new());
    };
    if holdings.is_empty() {
        return Ok(Vec::new());
    }
    let until = end
        .and_hms_opt(0, 0, 0)
        .map(|t| t.and_utc().timestamp_millis());
    let mut stmt = conn.prepare("SELECT id FROM accounts WHERE root_id = ?1")?;
    let accounts: Vec<String> = stmt
        .query_map(params![root_id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let positions: Vec<crate::trades::Position> = crate::trades::positions_until(conn, until)?
        .into_iter()
        .filter(|p| accounts.contains(&p.account_id))
        .collect();

    let mut warnings = Vec::new();
    let mut checked = Vec::new();
    for holding in &holdings {
        let text = |key: &str| holding.get(key).and_then(|v| v.as_str()).map(str::to_owned);
        let Some(printed) = holding.get("quantity").and_then(|v| v.as_f64()) else {
            continue;
        };
        let row = SecurityRef {
            symbol: text("symbol"),
            isin: text("isin"),
            cusip: text("cusip"),
            name: text("name"),
            currency_code: None,
        };
        let instrument = lookup(conn, &source, &row)?;
        let label = instrument
            .as_ref()
            .map(Instrument::label)
            .or(row.normalized().symbol)
            .or(row.name.clone())
            .unwrap_or_default();
        let made: f64 = match &instrument {
            Some(instrument) => {
                checked.push(instrument.id.clone());
                positions
                    .iter()
                    .filter(|p| p.instrument_id.as_deref() == Some(instrument.id.as_str()))
                    .map(|p| p.quantity)
                    .sum()
            }
            None => 0.0,
        };
        if (made - printed).abs() > 1e-6 {
            warnings.push(format!(
                "{label}: the statement holds {}, the trades make {}",
                shares(printed),
                shares(made)
            ));
        }
    }
    for position in &positions {
        let listed = position
            .instrument_id
            .as_ref()
            .is_some_and(|id| checked.contains(id));
        if !listed && position.quantity.abs() > 1e-6 {
            warnings.push(format!(
                "{}: the statement holds none, the trades make {}",
                position.symbol,
                shares(position.quantity)
            ));
        }
    }
    Ok(warnings)
}

/// One instrument with what is held of it, for the Instruments list.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstrumentSummary {
    #[serde(flatten)]
    pub instrument: Instrument,
    /// Its positions, one per securities account that traded it.
    pub positions: Vec<crate::trades::Position>,
    pub trades: usize,
}

/// Every instrument with its positions.
pub fn overview(conn: &Connection) -> rusqlite::Result<Vec<InstrumentSummary>> {
    let positions = crate::trades::positions(conn)?;
    list(conn)?
        .into_iter()
        .map(|instrument| {
            let trades = conn.query_row(
                "SELECT COUNT(*) FROM trades tr JOIN transactions t ON t.id = tr.transaction_id
                 WHERE tr.instrument_id = ?1 AND t.deleted_at IS NULL",
                params![instrument.id],
                |r| r.get::<_, i64>(0),
            )? as usize;
            let positions = positions
                .iter()
                .filter(|p| p.instrument_id.as_deref() == Some(instrument.id.as_str()))
                .cloned()
                .collect();
            Ok(InstrumentSummary {
                instrument,
                positions,
                trades,
            })
        })
        .collect()
}

/// One trade of an instrument, for its page.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstrumentTrade {
    pub transaction_id: String,
    pub date: i64,
    pub side: String,
    /// The ticker as the trade's source printed it.
    pub symbol: String,
    pub quantity: Option<f64>,
    pub price: Option<f64>,
    pub amount: f64,
    pub currency_code: String,
    pub account_id: String,
    pub account_name: String,
}

/// A dividend, interest or tax line tied to an instrument.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstrumentIncome {
    pub transaction_id: String,
    pub date: i64,
    #[serde(rename = "type")]
    pub type_: String,
    pub amount: f64,
    pub currency_code: String,
    pub description: Option<String>,
    pub account_name: String,
}

/// An opening position stated for an instrument.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstrumentOpening {
    pub account_id: String,
    pub account_name: String,
    pub symbol: String,
    #[serde(flatten)]
    pub opening: crate::trades::OpeningPosition,
}

/// Everything about one instrument, for its page.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstrumentDetail {
    #[serde(flatten)]
    pub instrument: Instrument,
    pub aliases: Vec<Alias>,
    pub positions: Vec<crate::trades::Position>,
    /// Newest first.
    pub trades: Vec<InstrumentTrade>,
    /// Newest first.
    pub income: Vec<InstrumentIncome>,
    pub openings: Vec<InstrumentOpening>,
}

pub fn detail(conn: &Connection, id: &str) -> rusqlite::Result<Option<InstrumentDetail>> {
    let Some(instrument) = get(conn, id)? else {
        return Ok(None);
    };
    let positions = crate::trades::positions(conn)?
        .into_iter()
        .filter(|p| p.instrument_id.as_deref() == Some(id))
        .collect();
    let mut stmt = conn.prepare(
        "SELECT t.id, t.date, tr.side, tr.symbol, tr.quantity, tr.price, t.amount,
                t.currency_code, a.id, a.name
         FROM trades tr
         JOIN transactions t ON t.id = tr.transaction_id
         JOIN accounts a ON a.id =
             CASE tr.side WHEN 'buy' THEN t.to_account_id ELSE t.account_id END
         WHERE tr.instrument_id = ?1 AND t.deleted_at IS NULL
         ORDER BY t.date DESC, t.id",
    )?;
    let trades = stmt
        .query_map(params![id], |r| {
            Ok(InstrumentTrade {
                transaction_id: r.get(0)?,
                date: r.get(1)?,
                side: r.get(2)?,
                symbol: r.get(3)?,
                quantity: r.get(4)?,
                price: r.get(5)?,
                amount: r.get(6)?,
                currency_code: r.get(7)?,
                account_id: r.get(8)?,
                account_name: r.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut stmt = conn.prepare(
        "SELECT t.id, t.date, t.type, t.amount, t.currency_code, t.note, a.name
         FROM transaction_instruments ti
         JOIN transactions t ON t.id = ti.transaction_id
         JOIN accounts a ON a.id = t.account_id
         WHERE ti.instrument_id = ?1 AND t.deleted_at IS NULL
         ORDER BY t.date DESC, t.id",
    )?;
    let income = stmt
        .query_map(params![id], |r| {
            Ok(InstrumentIncome {
                transaction_id: r.get(0)?,
                date: r.get(1)?,
                type_: r.get(2)?,
                amount: r.get(3)?,
                currency_code: r.get(4)?,
                description: r.get(5)?,
                account_name: r.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut stmt = conn.prepare(
        "SELECT o.account_id, a.name, o.symbol, o.quantity, o.cost_basis, o.as_of
         FROM opening_positions o JOIN accounts a ON a.id = o.account_id
         WHERE o.instrument_id = ?1 AND a.deleted_at IS NULL
         ORDER BY a.name",
    )?;
    let openings = stmt
        .query_map(params![id], |r| {
            Ok(InstrumentOpening {
                account_id: r.get(0)?,
                account_name: r.get(1)?,
                symbol: r.get(2)?,
                opening: crate::trades::OpeningPosition {
                    quantity: r.get(3)?,
                    cost_basis: r.get(4)?,
                    as_of: r.get(5)?,
                },
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(InstrumentDetail {
        aliases: aliases(conn, id)?,
        instrument,
        positions,
        trades,
        income,
        openings,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_us_isin_is_built_from_its_cusip() {
        assert_eq!(
            isin_from_cusip("922908363").as_deref(),
            Some("US9229083632")
        );
        assert_eq!(
            isin_from_cusip("458140100").as_deref(),
            Some("US4581401001")
        );
        assert_eq!(
            cusip_from_isin("US9229083632").as_deref(),
            Some("922908363")
        );
    }

    #[test]
    fn check_digits_are_verified() {
        assert_eq!(valid_isin("IE00BK5BQT80").as_deref(), Some("IE00BK5BQT80"));
        assert_eq!(
            valid_isin(" ie00bk5bqt80 ").as_deref(),
            Some("IE00BK5BQT80")
        );
        assert_eq!(
            valid_isin("IE00BK5BQT81"),
            None,
            "a bad check digit is refused"
        );
        assert_eq!(valid_isin("IE00BK5BQT8"), None);
        assert_eq!(valid_cusip("922908363").as_deref(), Some("922908363"));
        assert_eq!(valid_cusip("922908364"), None);
        assert_eq!(valid_cusip("01609W102").as_deref(), Some("01609W102"));
        // A non-US ISIN has no CUSIP in it.
        assert_eq!(cusip_from_isin("IE00BK5BQT80"), None);
    }

    #[test]
    fn a_row_is_normalized_into_keys() {
        let row = SecurityRef {
            symbol: Some(" voo ".into()),
            cusip: Some("922908363".into()),
            isin: Some("".into()),
            ..Default::default()
        }
        .normalized();
        assert_eq!(row.symbol.as_deref(), Some("VOO"));
        assert_eq!(row.isin.as_deref(), Some("US9229083632"));
        let misread = SecurityRef {
            isin: Some("US9229083631".into()),
            ..Default::default()
        }
        .normalized();
        assert!(misread.is_empty(), "a misread ISIN is no key: {misread:?}");
    }

    #[test]
    fn every_sources_metadata_gives_its_security() {
        let t212: serde_json::Value = serde_json::json!({
            "ticker": "VWCE", "isin": "IE00BK5BQT80",
            "instrument": "Vanguard FTSE All-World (Acc)",
            "trade": {"side": "buy", "symbol": "VWCE", "quantity": 1.0, "price": 1.0}
        });
        let row = SecurityRef::from_metadata(&t212, Some("EUR"));
        assert_eq!(row.symbol.as_deref(), Some("VWCE"));
        assert_eq!(row.isin.as_deref(), Some("IE00BK5BQT80"));
        assert_eq!(row.name.as_deref(), Some("Vanguard FTSE All-World (Acc)"));
        let pdf = serde_json::json!({
            "symbol": "", "cusip": "922908363",
            "trade": {"side": "buy", "symbol": "", "quantity": 1.0, "price": null}
        });
        let row = SecurityRef::from_metadata(&pdf, Some("USD"));
        assert_eq!(row.symbol, None);
        assert_eq!(row.isin.as_deref(), Some("US9229083632"));
    }
}
