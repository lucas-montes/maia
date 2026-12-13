//! Instruments: finding the security a row names, and the writes around it.
//!
//! The identifiers' rules and the reads live in `maia_read::instruments`;
//! this module adds [`resolve`], which may create an instrument or fill its
//! missing keys, and the writes the endpoints make (edit, merge).

use rusqlite::{Connection, params};

pub use maia_read::instruments::*;

/// What [`resolve`] found for one row.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolution {
    pub instrument_id: String,
    /// The instrument's ticker after resolving: a row with none takes it.
    pub symbol: Option<String>,
    pub created: bool,
    /// A key of the row that contradicts the instrument's (another ISIN, a
    /// ticker this source already uses for another instrument). Never
    /// written; said so the user can merge or correct.
    pub conflicts: Vec<String>,
}

/// The instrument `row` names for `source`, created when nothing matches.
/// `None` when the row names no security (no ticker, ISIN or CUSIP).
///
/// Found the way [`lookup`] finds it. What the row knows and the instrument
/// does not is filled in; a key that contradicts the instrument's is
/// reported, never written.
pub fn resolve(
    conn: &Connection,
    source: &str,
    row: &SecurityRef,
    now: i64,
) -> rusqlite::Result<Option<Resolution>> {
    let row = row.normalized();
    if row.is_empty() {
        return Ok(None);
    }
    let mut conflicts = Vec::new();
    let (instrument, created) = match lookup(conn, source, &row)? {
        Some(instrument) => {
            fill(conn, &instrument, &row, &mut conflicts, now)?;
            (get(conn, &instrument.id)?.unwrap_or(instrument), false)
        }
        None => (create(conn, &row, &mut conflicts, now)?, true),
    };

    if let Some(symbol) = &row.symbol {
        match aliased(conn, source, symbol)? {
            None => {
                conn.execute(
                    "INSERT INTO instrument_aliases (source, symbol, instrument_id) VALUES (?1, ?2, ?3)",
                    params![source, symbol, instrument.id],
                )?;
            }
            Some(other) if other != instrument.id => conflicts.push(format!(
                "{source} prints {symbol} for another instrument; this row's ISIN or CUSIP names {}",
                instrument.label()
            )),
            Some(_) => {}
        }
    }
    for conflict in &conflicts {
        tracing::warn!(instrument = %instrument.id, "{conflict}");
    }
    Ok(Some(Resolution {
        symbol: instrument.symbol.clone(),
        instrument_id: instrument.id,
        created,
        conflicts,
    }))
}

/// A guess at the kind from the name; the user corrects it on the page.
fn kind_from_name(name: Option<&str>) -> &'static str {
    let upper = name.unwrap_or("").to_uppercase();
    if upper
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w == "ETF" || w == "UCITS")
    {
        "etf"
    } else {
        "other"
    }
}

/// An ISIN or CUSIP another instrument already has cannot be given to this
/// one: it is reported instead.
fn key_free(
    conn: &Connection,
    column: &str,
    value: &str,
    id: Option<&str>,
) -> rusqlite::Result<bool> {
    Ok(by_key(conn, column, value)?.is_none_or(|other| Some(other.id.as_str()) == id))
}

fn create(
    conn: &Connection,
    row: &SecurityRef,
    conflicts: &mut Vec<String>,
    now: i64,
) -> rusqlite::Result<Instrument> {
    let id = uuid::Uuid::now_v7().to_string();
    let mut isin = row.isin.clone();
    let mut cusip = row.cusip.clone();
    for (column, value) in [("isin", &mut isin), ("cusip", &mut cusip)] {
        if let Some(v) = value.clone()
            && !key_free(conn, column, &v, None)?
        {
            conflicts.push(format!(
                "{} {v} already names another instrument",
                column.to_uppercase()
            ));
            *value = None;
        }
    }
    conn.execute(
        "INSERT INTO instruments (id, symbol, isin, cusip, name, currency_code, kind, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
        params![
            id,
            row.symbol,
            isin,
            cusip,
            row.name,
            row.currency_code,
            kind_from_name(row.name.as_deref()),
            now
        ],
    )?;
    Ok(get(conn, &id)?.expect("just inserted"))
}

fn fill(
    conn: &Connection,
    instrument: &Instrument,
    row: &SecurityRef,
    conflicts: &mut Vec<String>,
    now: i64,
) -> rusqlite::Result<()> {
    let mut changed = false;
    let mut set =
        |column: &str, have: &Option<String>, given: &Option<String>| -> rusqlite::Result<()> {
            match (have, given) {
                (None, Some(value)) => {
                    if matches!(column, "isin" | "cusip")
                        && !key_free(conn, column, value, Some(&instrument.id))?
                    {
                        conflicts.push(format!(
                            "{} {value} already names another instrument than {}",
                            column.to_uppercase(),
                            instrument.label()
                        ));
                        return Ok(());
                    }
                    // `column` is one of the literals below.
                    conn.execute(
                        &format!("UPDATE instruments SET {column} = ?1 WHERE id = ?2"),
                        params![value, instrument.id],
                    )?;
                    changed = true;
                }
                (Some(a), Some(b)) if a != b && matches!(column, "isin" | "cusip") => {
                    conflicts.push(format!(
                        "{} has {} {a}; a row gives {b}",
                        instrument.label(),
                        column.to_uppercase()
                    ));
                }
                _ => {}
            }
            Ok(())
        };
    set("isin", &instrument.isin, &row.isin)?;
    set("cusip", &instrument.cusip, &row.cusip)?;
    set("symbol", &instrument.symbol, &row.symbol)?;
    set("name", &instrument.name, &row.name)?;
    set(
        "currency_code",
        &instrument.currency_code,
        &row.currency_code,
    )?;
    if changed {
        conn.execute(
            "UPDATE instruments SET updated_at = ?1 WHERE id = ?2",
            params![now, instrument.id],
        )?;
        if instrument.kind == "other" && instrument.name.is_none() {
            conn.execute(
                "UPDATE instruments SET kind = ?1 WHERE id = ?2",
                params![kind_from_name(row.name.as_deref()), instrument.id],
            )?;
        }
    }
    Ok(())
}

/// The currency a source's line says the instrument trades in. Firstrade
/// prices in the account's currency, so its line currency is the
/// instrument's; Trading 212 books in the account's currency whatever the
/// instrument trades in, so its lines say nothing about that.
pub fn source_currency<'a>(source: &str, line_currency: &'a str) -> Option<&'a str> {
    (source == "firstrade").then_some(line_currency)
}

/// The security a booked line that is not a trade is income or tax about: a
/// dividend naming one, or interest, a fee or another line naming one by
/// ticker or ISIN. Interest naming only a CUSIP is the broker's cash sweep
/// (Firstrade's `00099A109`), not a holding.
pub fn income_security(
    line_kind: &str,
    metadata: &serde_json::Value,
    currency: Option<&str>,
) -> Option<SecurityRef> {
    let security = SecurityRef::from_metadata(metadata, currency);
    let printed_isin = metadata
        .get("isin")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    match line_kind {
        "dividend" if !security.is_empty() => Some(security),
        "interest" | "fee" | "other" if security.symbol.is_some() || printed_isin => Some(security),
        _ => None,
    }
}

/// What [`backfill`] did.
#[derive(Debug, Default, PartialEq)]
pub struct Backfill {
    pub trades: usize,
    pub openings: usize,
    pub income: usize,
    pub conflicts: Vec<String>,
}

/// Resolves what was booked before instruments existed: every trade and
/// opening position with no instrument, and every booked income line not
/// yet tied. Idempotent. A trade is read from the statement line it was
/// booked from; one with no line (or a line staged before trades kept
/// their details) resolves from its own ticker. Rows that print a ticker go
/// first, so a row naming only a CUSIP finds the instrument a holding or
/// another row has already given that CUSIP.
pub fn backfill(conn: &Connection, now: i64) -> rusqlite::Result<Backfill> {
    let mut report = Backfill::default();

    // (transaction, source, metadata, currency, trade's own symbol)
    type TradeRow = (String, Option<String>, Option<String>, String, String);
    let mut stmt = conn.prepare(
        "SELECT tr.transaction_id,
                COALESCE(b.source, a.source),
                l.metadata_json, t.currency_code, tr.symbol
         FROM trades tr
         JOIN transactions t ON t.id = tr.transaction_id
         LEFT JOIN accounts a ON a.id =
             CASE tr.side WHEN 'buy' THEN t.to_account_id ELSE t.account_id END
         LEFT JOIN bank_statement_lines l ON l.id = (
             SELECT id FROM bank_statement_lines WHERE transaction_id = tr.transaction_id
             ORDER BY created_at LIMIT 1)
         LEFT JOIN bank_statements b ON b.id = l.statement_id
         WHERE tr.instrument_id IS NULL
         ORDER BY t.date, tr.transaction_id",
    )?;
    let rows: Vec<TradeRow> = stmt
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut refs: Vec<(String, String, SecurityRef)> = rows
        .into_iter()
        .map(|(id, source, metadata, currency, symbol)| {
            let source = source.unwrap_or_default();
            let metadata: serde_json::Value = metadata
                .and_then(|m| serde_json::from_str(&m).ok())
                .unwrap_or(serde_json::Value::Null);
            let mut security =
                SecurityRef::from_metadata(&metadata, source_currency(&source, &currency));
            if security.symbol.is_none() && !symbol.trim().is_empty() {
                security.symbol = Some(symbol.trim().to_uppercase());
            }
            (id, source, security)
        })
        .collect();
    refs.sort_by_key(|(_, _, security)| security.symbol.is_none());
    for (transaction_id, source, security) in refs {
        let Some(found) = resolve(conn, &source, &security, now)? else {
            continue;
        };
        conn.execute(
            "UPDATE trades SET instrument_id = ?1,
                 symbol = CASE WHEN TRIM(symbol) = '' THEN COALESCE(?2, symbol) ELSE symbol END
             WHERE transaction_id = ?3",
            params![found.instrument_id, found.symbol, transaction_id],
        )?;
        report.trades += 1;
        report.conflicts.extend(found.conflicts);
    }

    let mut stmt = conn.prepare(
        "SELECT o.account_id, o.symbol, COALESCE(a.source, '')
         FROM opening_positions o JOIN accounts a ON a.id = o.account_id
         WHERE o.instrument_id IS NULL",
    )?;
    let openings: Vec<(String, String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (account_id, symbol, source) in openings {
        let security = SecurityRef {
            symbol: Some(symbol.clone()),
            ..Default::default()
        };
        if let Some(found) = resolve(conn, &source, &security, now)? {
            conn.execute(
                "UPDATE opening_positions SET instrument_id = ?1 WHERE account_id = ?2 AND symbol = ?3",
                params![found.instrument_id, account_id, symbol],
            )?;
            report.openings += 1;
            report.conflicts.extend(found.conflicts);
        }
    }

    let mut stmt = conn.prepare(
        "SELECT l.transaction_id, b.source, l.line_kind, l.metadata_json, l.currency_code
         FROM bank_statement_lines l
         JOIN bank_statements b ON b.id = l.statement_id
         JOIN transactions t ON t.id = l.transaction_id
         WHERE l.status = 'imported' AND l.line_kind <> 'trade'
           AND l.metadata_json IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM trades WHERE transaction_id = l.transaction_id)
           AND NOT EXISTS (SELECT 1 FROM transaction_instruments ti
                           WHERE ti.transaction_id = l.transaction_id)
         ORDER BY l.posted_at, l.id",
    )?;
    type IncomeRow = (String, String, String, String, String);
    let lines: Vec<IncomeRow> = stmt
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut income: Vec<(String, String, SecurityRef)> = lines
        .into_iter()
        .filter_map(|(transaction_id, source, kind, metadata, currency)| {
            let metadata: serde_json::Value = serde_json::from_str(&metadata).ok()?;
            let security = income_security(&kind, &metadata, source_currency(&source, &currency))?;
            Some((transaction_id, source, security))
        })
        .collect();
    income.sort_by_key(|(_, _, security)| security.symbol.is_none());
    for (transaction_id, source, security) in income {
        if let Some(found) = resolve(conn, &source, &security, now)? {
            tie_transaction(conn, &transaction_id, &found.instrument_id)?;
            report.income += 1;
            report.conflicts.extend(found.conflicts);
        }
    }
    Ok(report)
}

/// Ties a booked dividend, interest or tax line to the security it is about.
pub fn tie_transaction(
    conn: &Connection,
    transaction_id: &str,
    instrument_id: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO transaction_instruments (transaction_id, instrument_id) VALUES (?1, ?2)
         ON CONFLICT(transaction_id) DO UPDATE SET instrument_id = excluded.instrument_id",
        params![transaction_id, instrument_id],
    )?;
    Ok(())
}

/// What the user may change on an instrument. ISIN and CUSIP only fill an
/// empty one: a key once set is what finds the instrument, and changing it
/// would move rows between securities.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edit {
    pub symbol: Option<String>,
    pub name: Option<String>,
    pub kind: Option<String>,
    pub currency_code: Option<String>,
    pub isin: Option<String>,
    pub cusip: Option<String>,
}

/// Why an edit or a merge was refused.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    NotFound,
    Invalid(String),
    Conflict(String),
}

impl From<rusqlite::Error> for Refusal {
    fn from(e: rusqlite::Error) -> Self {
        Self::Invalid(e.to_string())
    }
}

pub fn edit(conn: &Connection, id: &str, edit: &Edit, now: i64) -> Result<Instrument, Refusal> {
    let instrument = get(conn, id)?.ok_or(Refusal::NotFound)?;
    let blank_to_none = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .map(|v| (!v.is_empty()).then(|| v.to_string()))
    };
    if let Some(kind) = &edit.kind
        && !KINDS.contains(&kind.as_str())
    {
        return Err(Refusal::Invalid(format!(
            "kind is one of {}",
            KINDS.join(", ")
        )));
    }
    let mut keys = Vec::new();
    for (column, given, have, valid) in [
        (
            "isin",
            &edit.isin,
            &instrument.isin,
            valid_isin as fn(&str) -> Option<String>,
        ),
        ("cusip", &edit.cusip, &instrument.cusip, valid_cusip),
    ] {
        let Some(given) = given.as_deref().map(str::trim).filter(|v| !v.is_empty()) else {
            continue;
        };
        let value = valid(given).ok_or_else(|| {
            Refusal::Invalid(format!("{given} is not a valid {}", column.to_uppercase()))
        })?;
        match have {
            Some(have) if *have == value => continue,
            Some(have) => {
                return Err(Refusal::Conflict(format!(
                    "the {} is already {have}; merge the instruments instead",
                    column.to_uppercase()
                )));
            }
            None => {}
        }
        if let Some(other) = by_key(conn, column, &value)? {
            return Err(Refusal::Conflict(format!(
                "{} {value} is {}'s; merge the instruments instead",
                column.to_uppercase(),
                other.label()
            )));
        }
        keys.push((column, value));
    }
    // Each key gives the other, as for a row: filled when empty and free.
    let derived: Vec<(&str, Option<String>)> = keys
        .iter()
        .map(|(column, value)| match *column {
            "isin" => ("cusip", cusip_from_isin(value)),
            _ => ("isin", isin_from_cusip(value)),
        })
        .collect();
    for (column, value) in derived {
        let have = if column == "isin" {
            &instrument.isin
        } else {
            &instrument.cusip
        };
        if let Some(value) = value
            && have.is_none()
            && !keys.iter().any(|(c, _)| *c == column)
            && by_key(conn, column, &value)?.is_none()
        {
            keys.push((column, value));
        }
    }
    for (column, value) in keys {
        // `column` is one of the two literals above.
        conn.execute(
            &format!("UPDATE instruments SET {column} = ?1 WHERE id = ?2"),
            params![value, id],
        )?;
    }
    if let Some(symbol) = blank_to_none(&edit.symbol) {
        conn.execute(
            "UPDATE instruments SET symbol = ?1 WHERE id = ?2",
            params![symbol.map(|s| s.to_uppercase()), id],
        )?;
    }
    if let Some(name) = blank_to_none(&edit.name) {
        conn.execute(
            "UPDATE instruments SET name = ?1 WHERE id = ?2",
            params![name, id],
        )?;
    }
    if let Some(currency) = blank_to_none(&edit.currency_code) {
        conn.execute(
            "UPDATE instruments SET currency_code = ?1 WHERE id = ?2",
            params![currency.map(|c| c.to_uppercase()), id],
        )?;
    }
    if let Some(kind) = &edit.kind {
        conn.execute(
            "UPDATE instruments SET kind = ?1 WHERE id = ?2",
            params![kind, id],
        )?;
    }
    conn.execute(
        "UPDATE instruments SET updated_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    get(conn, id)?.ok_or(Refusal::NotFound)
}

/// What merging one instrument into another moves.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePlan {
    pub from: Option<Instrument>,
    pub into: Option<Instrument>,
    pub trades: usize,
    pub income: usize,
    pub aliases: usize,
    pub openings: usize,
    /// Keys `into` lacks and takes from `from`.
    pub fills: Vec<String>,
}

fn count(conn: &Connection, sql: &str, id: &str) -> rusqlite::Result<usize> {
    conn.query_row(sql, params![id], |r| r.get::<_, i64>(0))
        .map(|n| n as usize)
}

/// What merging `from` into `into` would move, and whether it can: two
/// ISINs (or CUSIPs) that differ are two securities, and one account
/// with an opening position for each would hold two openings of one.
pub fn merge_plan(conn: &Connection, from_id: &str, into_id: &str) -> Result<MergePlan, Refusal> {
    if from_id == into_id {
        return Err(Refusal::Invalid(
            "an instrument cannot be merged into itself".into(),
        ));
    }
    let from = get(conn, from_id)?.ok_or(Refusal::NotFound)?;
    let into = get(conn, into_id)?.ok_or(Refusal::NotFound)?;
    // A key one lacks is read from the other's: a CUSIP is the middle of a
    // North American ISIN, so VOO's CUSIP and an Irish ISIN still clash.
    let isin = |i: &Instrument| {
        i.isin
            .clone()
            .or_else(|| i.cusip.as_deref().and_then(isin_from_cusip))
    };
    let cusip = |i: &Instrument| {
        i.cusip
            .clone()
            .or_else(|| i.isin.as_deref().and_then(cusip_from_isin))
    };
    let (from_isin, into_isin, from_cusip, into_cusip) =
        (isin(&from), isin(&into), cusip(&from), cusip(&into));
    for (column, a, b) in [
        ("ISIN", &from_isin, &into_isin),
        ("CUSIP", &from_cusip, &into_cusip),
    ] {
        if let (Some(a), Some(b)) = (a, b)
            && a != b
        {
            return Err(Refusal::Conflict(format!(
                "{} and {} have different {column}s ({a}, {b}): they are different securities",
                from.label(),
                into.label()
            )));
        }
    }
    let both: i64 = conn.query_row(
        "SELECT COUNT(*) FROM opening_positions a JOIN opening_positions b
             ON a.account_id = b.account_id
         WHERE a.instrument_id = ?1 AND b.instrument_id = ?2",
        params![from_id, into_id],
        |r| r.get(0),
    )?;
    if both > 0 {
        return Err(Refusal::Conflict(
            "both have an opening position in the same account; remove one first".into(),
        ));
    }
    let mut fills = Vec::new();
    for (column, have, given) in [
        ("symbol", &into.symbol, &from.symbol),
        ("isin", &into.isin, &from.isin),
        ("cusip", &into.cusip, &from.cusip),
        ("name", &into.name, &from.name),
        ("currency_code", &into.currency_code, &from.currency_code),
    ] {
        if have.is_none() && given.is_some() {
            fills.push(column.to_string());
        }
    }
    Ok(MergePlan {
        trades: count(
            conn,
            "SELECT COUNT(*) FROM trades WHERE instrument_id = ?1",
            from_id,
        )?,
        income: count(
            conn,
            "SELECT COUNT(*) FROM transaction_instruments WHERE instrument_id = ?1",
            from_id,
        )?,
        aliases: count(
            conn,
            "SELECT COUNT(*) FROM instrument_aliases WHERE instrument_id = ?1",
            from_id,
        )?,
        openings: count(
            conn,
            "SELECT COUNT(*) FROM opening_positions WHERE instrument_id = ?1",
            from_id,
        )?,
        fills,
        from: Some(from),
        into: Some(into),
    })
}

/// Merges `from` into `into`: its trades, income, aliases and opening
/// positions move, `into` takes the keys it lacks, and `from` is removed.
/// Run inside a transaction.
pub fn merge(
    conn: &Connection,
    from_id: &str,
    into_id: &str,
    now: i64,
) -> Result<MergePlan, Refusal> {
    let plan = merge_plan(conn, from_id, into_id)?;
    let from = plan.from.clone().ok_or(Refusal::NotFound)?;
    for (table, column) in [
        ("trades", "instrument_id"),
        ("transaction_instruments", "instrument_id"),
        ("instrument_aliases", "instrument_id"),
        ("opening_positions", "instrument_id"),
    ] {
        // Literals from the list above.
        conn.execute(
            &format!("UPDATE {table} SET {column} = ?1 WHERE {column} = ?2"),
            params![into_id, from_id],
        )?;
    }
    // The keys move before `from` goes: ISIN and CUSIP are unique.
    conn.execute("DELETE FROM instruments WHERE id = ?1", params![from_id])?;
    for column in &plan.fills {
        let value = match column.as_str() {
            "symbol" => &from.symbol,
            "isin" => &from.isin,
            "cusip" => &from.cusip,
            "name" => &from.name,
            _ => &from.currency_code,
        };
        // `column` is one of the literals `merge_plan` lists.
        conn.execute(
            &format!("UPDATE instruments SET {column} = ?1 WHERE id = ?2"),
            params![value, into_id],
        )?;
    }
    conn.execute(
        "UPDATE instruments SET updated_at = ?1 WHERE id = ?2",
        params![now, into_id],
    )?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn row(symbol: Option<&str>, isin: Option<&str>, cusip: Option<&str>) -> SecurityRef {
        SecurityRef {
            symbol: symbol.map(str::to_owned),
            isin: isin.map(str::to_owned),
            cusip: cusip.map(str::to_owned),
            ..Default::default()
        }
    }

    fn count(conn: &Connection) -> i64 {
        conn.query_row("SELECT COUNT(*) FROM instruments", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn a_cusip_and_an_isin_naming_other_securities_are_never_merged() {
        let pool = db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        conn.execute_batch(
            "INSERT INTO instruments (id, symbol, cusip, created_at, updated_at) VALUES ('voo', 'VOO', '922908363', 1, 1);
             INSERT INTO instruments (id, symbol, isin, created_at, updated_at) VALUES ('vuaa', 'VUAA', 'IE00BFMXXD54', 1, 1);
             INSERT INTO instruments (id, symbol, isin, created_at, updated_at) VALUES ('us', NULL, 'US9229083632', 1, 1);",
        )
        .unwrap();
        assert!(matches!(
            merge_plan(&conn, "voo", "vuaa"),
            Err(Refusal::Conflict(_))
        ));
        assert!(matches!(
            merge_plan(&conn, "vuaa", "voo"),
            Err(Refusal::Conflict(_))
        ));
        // The ISIN the CUSIP gives is the same security.
        let plan = merge_plan(&conn, "us", "voo").unwrap();
        assert_eq!(plan.fills, vec!["isin".to_string()]);
    }

    #[test]
    fn each_key_alone_finds_the_instrument() {
        let pool = db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        let voo = resolve(
            &conn,
            "firstrade",
            &row(Some("VOO"), None, Some("922908363")),
            1,
        )
        .unwrap()
        .unwrap();
        assert!(voo.created);
        let by_isin = resolve(
            &conn,
            "trading212",
            &row(None, Some("US9229083632"), None),
            2,
        )
        .unwrap()
        .unwrap();
        let by_cusip = resolve(&conn, "firstrade", &row(None, None, Some("922908363")), 3)
            .unwrap()
            .unwrap();
        let by_alias = resolve(&conn, "firstrade", &row(Some("voo"), None, None), 4)
            .unwrap()
            .unwrap();
        let by_ticker = resolve(&conn, "trading212", &row(Some("VOO"), None, None), 5)
            .unwrap()
            .unwrap();
        for found in [&by_isin, &by_cusip, &by_alias, &by_ticker] {
            assert_eq!(found.instrument_id, voo.instrument_id);
            assert!(!found.created);
        }
        // A row with no ticker takes the instrument's: the VOO buy is VOO.
        assert_eq!(by_cusip.symbol.as_deref(), Some("VOO"));
        assert_eq!(count(&conn), 1);
    }

    #[test]
    fn a_missing_key_is_filled_and_a_spelling_becomes_an_alias() {
        let pool = db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        let first = resolve(&conn, "firstrade", &row(None, None, Some("922908363")), 1)
            .unwrap()
            .unwrap();
        assert_eq!(first.symbol, None);
        let named = SecurityRef {
            name: Some("VANGUARD S&P 500 ETF".into()),
            ..row(Some("VOO"), Some("US9229083632"), None)
        };
        let again = resolve(&conn, "firstrade", &named, 2).unwrap().unwrap();
        assert_eq!(again.instrument_id, first.instrument_id);
        let voo = get(&conn, &first.instrument_id).unwrap().unwrap();
        assert_eq!(voo.symbol.as_deref(), Some("VOO"));
        assert_eq!(voo.name.as_deref(), Some("VANGUARD S&P 500 ETF"));
        assert_eq!(voo.kind, "etf");

        // Another spelling of the same fund, found by its ISIN.
        let t212 = resolve(
            &conn,
            "trading212",
            &row(Some("VWCE"), Some("IE00BK5BQT80"), None),
            3,
        )
        .unwrap()
        .unwrap();
        let d_eq = resolve(
            &conn,
            "trading212",
            &row(Some("VWCEd_EQ"), Some("IE00BK5BQT80"), None),
            4,
        )
        .unwrap()
        .unwrap();
        assert_eq!(t212.instrument_id, d_eq.instrument_id);
        let spellings: Vec<String> = aliases(&conn, &t212.instrument_id)
            .unwrap()
            .into_iter()
            .map(|a| a.symbol)
            .collect();
        assert_eq!(spellings, ["VWCE", "VWCED_EQ"]);
    }

    #[test]
    fn a_contradicting_key_makes_no_merge() {
        let pool = db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        let a = resolve(&conn, "x", &row(Some("ABC"), Some("IE00BK5BQT80"), None), 1)
            .unwrap()
            .unwrap();
        // The same ticker with another ISIN: another security on another market.
        let b = resolve(&conn, "y", &row(Some("ABC"), Some("US9229083632"), None), 2)
            .unwrap()
            .unwrap();
        assert_ne!(a.instrument_id, b.instrument_id);
        assert!(b.created);
        // Source x already uses ABC for the first: a row of x with the second's
        // ISIN finds the second and reports the clash rather than moving the alias.
        let c = resolve(&conn, "x", &row(Some("ABC"), Some("US9229083632"), None), 3)
            .unwrap()
            .unwrap();
        assert_eq!(c.instrument_id, b.instrument_id);
        assert_eq!(c.conflicts.len(), 1, "{:?}", c.conflicts);
        let first = get(&conn, &a.instrument_id).unwrap().unwrap();
        assert_eq!(
            first.isin.as_deref(),
            Some("IE00BK5BQT80"),
            "never overwritten"
        );
        // A bare ticker that fits both is ambiguous: a new instrument, not a guess.
        assert!(
            resolve(&conn, "z", &row(Some("ABC"), None, None), 4)
                .unwrap()
                .unwrap()
                .created
        );
    }

    #[test]
    fn a_row_naming_nothing_resolves_to_nothing() {
        let pool = db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        assert_eq!(
            resolve(&conn, "x", &row(Some(" "), Some("US9229083631"), None), 1).unwrap(),
            None
        );
    }
}
