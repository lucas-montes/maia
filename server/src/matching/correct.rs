//! The user corrects a reading: what was matched from it follows.
//!
//! The reading decided a store, prices and perhaps a transaction, so a wrong
//! value may have left its mark on each. A correction redoes what depended on
//! what changed and leaves the rest:
//!
//! - a matched line stays matched to its ingredient, at its new place, and its
//!   price is recorded again when the line, the day or the store changed;
//! - what the old issuer taught a store is taken back, and the new one taught;
//! - an automatic link the corrected receipt no longer passes is dropped;
//! - then the rules run, as after any reading.
//!
//! A price the user edited by hand is theirs and is left alone. What the model
//! read is kept in `receipts.model_json`, so the two can be compared.

use rusqlite::{Connection, OptionalExtension, params};

use super::effects::{self, Effect, UndoError};
use super::products::{self, MatchInput};
use super::stores::{self, Issuer};
use super::transactions::{self, parse_day, receipt_day};
use super::{AUTO, reading, run, text::tax_key};
use crate::receipt_ocr::{
    ITEM_KINDS, PAYMENT_METHODS, ParsedItem, ParsedReceipt, TAX_ID_KINDS, UNITS,
};

/// More lines than any receipt has: where lines wait while they are renumbered.
const PARKED: i64 = 1_000_000;

/// Tidies a correction, or says what is wrong with it. `from` gives, for each
/// line, the line of the old reading it was, or `None` for a new one.
pub fn validate(
    new: &mut ParsedReceipt,
    from: &[Option<usize>],
    old_lines: usize,
) -> Result<(), String> {
    new.merchant = new.merchant.trim().to_string();
    new.currency = new.currency.trim().to_uppercase();
    if new.merchant.is_empty() {
        return Err("the shop's name is missing".into());
    }
    if new.currency.len() != 3 || !new.currency.chars().all(|c| c.is_ascii_uppercase()) {
        return Err("the currency must be a three-letter code, like EUR".into());
    }
    if parse_day(&new.date).is_none() {
        return Err(format!("“{}” is not a date", new.date));
    }
    let one_of = |value: &Option<String>, known: &[&str], what: &str| match value {
        Some(v) if !known.contains(&v.as_str()) => Err(format!("unknown {what} “{v}”")),
        _ => Ok(()),
    };
    one_of(&new.payment_method, &PAYMENT_METHODS, "payment method")?;
    one_of(&new.tax_id_kind, &TAX_ID_KINDS, "tax number kind")?;
    for item in &mut new.items {
        item.name = item.name.trim().to_string();
        if item.name.is_empty() {
            return Err("a line has no name".into());
        }
        if item.currency.trim().is_empty() {
            item.currency = new.currency.clone();
        }
        one_of(&item.unit, &UNITS, "unit")?;
        one_of(&item.kind, &ITEM_KINDS, "kind of line")?;
    }
    if from.len() != new.items.len() {
        return Err("every line must say which line it was".into());
    }
    let mut seen = std::collections::HashSet::new();
    if from
        .iter()
        .flatten()
        .any(|i| *i >= old_lines || !seen.insert(*i))
    {
        return Err("a line refers to one that does not exist, or twice to the same".into());
    }
    Ok(())
}

/// A line of the old reading that is matched, with the price it recorded.
struct Matched {
    old: usize,
    ingredient_id: String,
    source: String,
    effect: Option<Effect>,
}

/// Replaces the reading with a [`validate`]d correction. Runs in the caller's
/// transaction.
pub fn apply(
    conn: &Connection,
    receipt_id: &str,
    new: &ParsedReceipt,
    from: &[Option<usize>],
    now: i64,
) -> anyhow::Result<()> {
    let Some(old) = reading(conn, receipt_id)? else {
        anyhow::bail!("the receipt has not been read");
    };
    let identity =
        from.len() == old.items.len() && from.iter().enumerate().all(|(i, f)| *f == Some(i));
    if *new == old && identity {
        return Ok(());
    }
    let effects = effects::for_receipt(conn, receipt_id)?;
    let mut matched = Vec::new();
    for (i, item) in old.items.iter().enumerate() {
        if let Some(m) = products::current_match(conn, receipt_id, i, item)? {
            let effect = effects
                .iter()
                .rev()
                .find(|e| {
                    e.undone_at.is_none()
                        && e.kind == effects::PRICE_RECORDED
                        && e.line == Some(i as i64)
                })
                .cloned();
            matched.push(Matched {
                old: i,
                ingredient_id: m.ingredient_id,
                source: m.source,
                effect,
            });
        }
    }

    // Lines that are gone, or are no product any more, take their price along.
    let place = |old: usize| from.iter().position(|f| *f == Some(old));
    let (kept, dropped): (Vec<Matched>, Vec<Matched>) = matched
        .into_iter()
        .partition(|m| place(m.old).is_some_and(|n| new.items[n].kind() == "product"));
    for m in &dropped {
        drop_match(conn, receipt_id, m.old, m.effect.as_ref(), now)?;
    }
    if !identity {
        renumber(conn, receipt_id, from)?;
    }

    save(conn, receipt_id, &old, new, now)?;

    let store_before = stores::current(conn, receipt_id)?.and_then(|(store, _)| store);
    let issuer = Issuer::of(new);
    if Issuer::of(&old) != issuer {
        teach_again(conn, receipt_id, &old, &issuer, &effects, now)?;
    }
    let store = stores::current(conn, receipt_id)?.and_then(|(store, _)| store);

    let created_at: i64 = conn.query_row(
        "SELECT created_at FROM receipts WHERE id = ?1",
        params![receipt_id],
        |r| r.get(0),
    )?;
    let moved =
        store != store_before || receipt_day(&old, created_at) != receipt_day(new, created_at);
    for m in kept {
        let Some(line) = place(m.old) else { continue };
        let (was, is) = (&old.items[m.old], &new.items[line]);
        if !moved && !priced_differently(was, is, &old.currency, &new.currency) {
            continue;
        }
        let Some(effect) = &m.effect else { continue };
        if store.is_none() || !ingredient_is_live(conn, &m.ingredient_id)? {
            // A price needs both. The line is open again.
            drop_match(conn, receipt_id, line, Some(effect), now)?;
            continue;
        }
        let renamed = products::printed_key(was) != products::printed_key(is);
        conn.execute(
            "UPDATE receipt_line_matches SET printed = ?1 WHERE receipt_id = ?2 AND line = ?3",
            params![products::printed_key(is), receipt_id, line as i64],
        )?;
        let Some((price, source_url)) = recorded(conn, &effect.target_id)? else {
            continue;
        };
        let edited = effect
            .after
            .get("price")
            .and_then(|p| p.as_f64())
            .is_some_and(|p| (p - price).abs() > 1e-9);
        if edited {
            continue;
        }
        // The package the user gave; one the old line printed is read afresh.
        let package_grams = match products::price_of(was).1 {
            Some(_) => None,
            None => effect.after.get("packageGrams").and_then(|g| g.as_f64()),
        };
        products::match_line(
            conn,
            receipt_id,
            new,
            line,
            MatchInput {
                ingredient_id: &m.ingredient_id,
                package_grams,
                source_url: source_url.as_deref(),
                learn: m.source != AUTO && (renamed || store != store_before),
                source: &m.source,
            },
            now,
        )?;
    }

    drop_stale_link(conn, receipt_id, new, now)?;
    run(conn, receipt_id, now)?;
    Ok(())
}

/// Stores the correction, and what the model read beside it, or nothing beside
/// it when the correction brought the model's reading back.
fn save(
    conn: &Connection,
    receipt_id: &str,
    old: &ParsedReceipt,
    new: &ParsedReceipt,
    now: i64,
) -> anyhow::Result<()> {
    let by_model: Option<String> = conn.query_row(
        "SELECT model_json FROM receipts WHERE id = ?1",
        params![receipt_id],
        |r| r.get(0),
    )?;
    let by_model = match by_model {
        Some(json) => json,
        None => serde_json::to_string(old)?,
    };
    let same = serde_json::from_str::<ParsedReceipt>(&by_model).is_ok_and(|m| m == *new);
    conn.execute(
        "UPDATE receipts SET parsed_json = ?1, model_json = ?2, updated_at = ?3 WHERE id = ?4",
        params![
            serde_json::to_string(new)?,
            (!same).then_some(by_model),
            now,
            receipt_id
        ],
    )?;
    Ok(())
}

/// Moves everything filed under a line number to the line's new place.
fn renumber(conn: &Connection, receipt_id: &str, from: &[Option<usize>]) -> rusqlite::Result<()> {
    // Both names come from this list, never from input.
    for (table, only) in [
        ("receipt_line_matches", "1"),
        ("product_sightings", "1"),
        ("receipt_effects", "line IS NOT NULL"),
        ("receipt_rejections", "kind = 'ingredient' AND line >= 0"),
    ] {
        conn.execute(
            &format!("UPDATE {table} SET line = line + {PARKED} WHERE receipt_id = ?1 AND {only}"),
            params![receipt_id],
        )?;
        for (to, old) in from.iter().enumerate() {
            let Some(old) = old else { continue };
            conn.execute(
                &format!("UPDATE {table} SET line = ?1 WHERE receipt_id = ?2 AND line = ?3"),
                params![to as i64, receipt_id, *old as i64 + PARKED],
            )?;
        }
    }
    // What was filed under a line that is gone. An effect is history and stays.
    for sql in [
        "DELETE FROM receipt_line_matches WHERE receipt_id = ?1 AND line >= ?2",
        "DELETE FROM product_sightings WHERE receipt_id = ?1 AND line >= ?2",
        "DELETE FROM receipt_rejections WHERE receipt_id = ?1 AND line >= ?2",
        "UPDATE receipt_effects SET line = NULL WHERE receipt_id = ?1 AND line >= ?2",
    ] {
        conn.execute(sql, params![receipt_id, PARKED])?;
    }
    Ok(())
}

/// Ends a line's match and takes back its price, unless the user edited it.
fn drop_match(
    conn: &Connection,
    receipt_id: &str,
    line: usize,
    effect: Option<&Effect>,
    now: i64,
) -> anyhow::Result<()> {
    if let Some(effect) = effect {
        match products::undo_price_only(conn, effect, now) {
            Ok(()) => {}
            Err(UndoError::Changed(_)) => {
                conn.execute(
                    "UPDATE receipt_effects SET undone_at = ?1 WHERE id = ?2",
                    params![now, effect.id],
                )?;
            }
            Err(e) => return Err(e.into()),
        }
    }
    conn.execute(
        "DELETE FROM receipt_line_matches WHERE receipt_id = ?1 AND line = ?2",
        params![receipt_id, line as i64],
    )?;
    Ok(())
}

fn priced_differently(
    was: &ParsedItem,
    is: &ParsedItem,
    old_currency: &str,
    new_currency: &str,
) -> bool {
    let currency = |item: &ParsedItem, receipt: &str| {
        if item.currency.is_empty() {
            receipt.to_string()
        } else {
            item.currency.clone()
        }
    };
    products::price_of(was) != products::price_of(is)
        || products::printed_key(was) != products::printed_key(is)
        || currency(was, old_currency) != currency(is, new_currency)
}

fn ingredient_is_live(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM ingredients WHERE id = ?1 AND deleted_at IS NULL)",
        params![id],
        |r| r.get(0),
    )
}

fn recorded(conn: &Connection, price_id: &str) -> rusqlite::Result<Option<(f64, Option<String>)>> {
    conn.query_row(
        "SELECT price, source_url FROM ingredient_prices WHERE id = ?1 AND deleted_at IS NULL",
        params![price_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

/// Takes back what the misread issuer taught (a name, a tax number), then finds
/// the store again, or teaches the one the user chose.
fn teach_again(
    conn: &Connection,
    receipt_id: &str,
    old: &ParsedReceipt,
    issuer: &Issuer,
    effects: &[Effect],
    now: i64,
) -> anyhow::Result<()> {
    let live = |kind: &'static str| {
        effects
            .iter()
            .filter(move |e| e.undone_at.is_none() && e.kind == kind)
    };
    for effect in live(effects::STORE_FILLED).chain(live(effects::ALIAS_LEARNED)) {
        match effects::undo(conn, &effect.id, now) {
            // Edited since, so it is the user's.
            Ok(_) | Err(UndoError::Changed(_) | UndoError::AlreadyUndone) => {}
            Err(e) => return Err(e.into()),
        }
    }
    let Some((store, source)) = stores::current(conn, receipt_id)? else {
        return Ok(());
    };
    if let Some(store) = &store {
        // A store made from this receipt holds the misread values themselves.
        if live(effects::STORE_CREATED).any(|e| e.target_id == *store) {
            correct_store(conn, store, &Issuer::of(old), issuer)?;
        }
    }
    match (store, source) {
        (Some(store), Some(source)) if source != AUTO => {
            stores::assign(conn, receipt_id, &store, Some(issuer), &source, now)
        }
        _ => stores::resolve(
            conn,
            receipt_id,
            &reading(conn, receipt_id)?.unwrap_or_default(),
            now,
        )
        .map(|_| ()),
    }
}

/// Replaces the store's details that still hold what was misread.
fn correct_store(
    conn: &Connection,
    store_id: &str,
    old: &Issuer,
    new: &Issuer,
) -> rusqlite::Result<()> {
    for (column, was) in &old.details {
        let is = new
            .details
            .iter()
            .find(|(c, _)| c == column)
            .map(|(_, v)| v);
        if is == Some(was) {
            continue;
        }
        // The tax number is unique among live stores.
        if *column == "tax_id" {
            let taken: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM stores WHERE tax_id = ?1 AND id <> ?2 AND deleted_at IS NULL)",
                params![is.map(|v| tax_key(v)), store_id],
                |r| r.get(0),
            )?;
            if taken {
                continue;
            }
        }
        // `column` is one of the issuer's own, never input.
        conn.execute(
            &format!("UPDATE stores SET {column} = ?1 WHERE id = ?2 AND {column} = ?3"),
            params![is, store_id, was],
        )?;
    }
    Ok(())
}

/// Unlinks a transaction the rules chose for what was misread.
fn drop_stale_link(
    conn: &Connection,
    receipt_id: &str,
    new: &ParsedReceipt,
    now: i64,
) -> anyhow::Result<()> {
    let linked: Option<String> = conn
        .query_row(
            "SELECT transaction_id FROM receipts WHERE id = ?1 AND link_source = ?2",
            params![receipt_id, AUTO],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let Some(linked) = linked else { return Ok(()) };
    let passes = transactions::candidates(conn, receipt_id, new)?
        .iter()
        .any(|c| c.transaction_id == linked && c.passes);
    if !passes {
        crate::receipt_links::unlink_in(conn, receipt_id, now)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matching::{MANUAL, text::day_start_ms};
    use chrono::NaiveDate;

    type Conn = r2d2::PooledConnection<r2d2_sqlite::SqliteConnectionManager>;

    fn item(name: &str, price: f64) -> ParsedItem {
        ParsedItem {
            name: name.into(),
            price,
            currency: "EUR".into(),
            ..Default::default()
        }
    }

    fn misread() -> ParsedReceipt {
        ParsedReceipt {
            merchant: "LIDL HRVATSKA d.o.o.".into(),
            brand: Some("Lidl".into()),
            tax_id: Some("66089976423".into()),
            tax_id_kind: Some("oib".into()),
            date: "2026-11-01T10:00:00".into(),
            total: 7.49,
            currency: "EUR".into(),
            items: vec![
                item("SMECE", 1.0),
                item("BANANE", 1.59),
                item("MLIJEKO", 4.9),
            ],
            ..Default::default()
        }
    }

    /// A read receipt on a store it named, with two lines matched by hand.
    fn conn() -> Conn {
        let conn = crate::db::init_memory().unwrap().get().unwrap();
        conn.execute_batch(
            "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('lidl', 'Lidl', 1, 1);
             INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at)
                VALUES ('banana', 'Banana', 89, 1, 23, 0, 1, 1), ('milk', 'Milk', 60, 3, 5, 3, 1, 1);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO receipts (id, local_path, upload_status, parsed, parsed_json, created_at, updated_at) VALUES ('r', '', 2, 1, ?1, 1, 1)",
            params![serde_json::to_string(&misread()).unwrap()],
        )
        .unwrap();
        run(&conn, "r", 2).unwrap();
        products::match_manually(&conn, "r", 1, "banana", None, None, MANUAL, 3).unwrap();
        products::match_manually(&conn, "r", 2, "milk", Some(1000.0), None, MANUAL, 4).unwrap();
        conn
    }

    fn prices(conn: &Connection) -> Vec<(String, f64, Option<f64>)> {
        conn.prepare(
            "SELECT ingredient_id, price, package_grams FROM ingredient_prices WHERE deleted_at IS NULL ORDER BY ingredient_id",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
    }

    fn matches(conn: &Connection) -> Vec<Option<String>> {
        let reading = reading(conn, "r").unwrap().unwrap();
        products::lines(conn, "r", &reading)
            .unwrap()
            .into_iter()
            .map(|l| l.matched.map(|m| m.ingredient_id))
            .collect()
    }

    fn correct(conn: &Connection, mut new: ParsedReceipt, from: &[Option<usize>]) {
        let old = reading(conn, "r").unwrap().unwrap().items.len();
        validate(&mut new, from, old).unwrap();
        apply(conn, "r", &new, from, 9).unwrap();
    }

    const SAME: [Option<usize>; 3] = [Some(0), Some(1), Some(2)];

    #[test]
    fn a_corrected_line_keeps_its_match_and_records_the_right_price() {
        let conn = conn();
        let mut new = misread();
        new.items[2].price = 1.49;
        new.items[2].name = "MLIJEKO SVJEZE".into();
        correct(&conn, new, &SAME);
        assert_eq!(
            prices(&conn),
            [
                ("banana".into(), 1.59, None),
                ("milk".into(), 1.49, Some(1000.0))
            ]
        );
        assert_eq!(
            matches(&conn),
            [None, Some("banana".into()), Some("milk".into())]
        );
        let learned: bool = conn
            .query_row("SELECT EXISTS(SELECT 1 FROM product_keys k JOIN products p ON p.id = k.product_id WHERE k.key = 'mlijeko svjeze' AND p.ingredient_id = 'milk')", [], |r| r.get(0))
            .unwrap();
        assert!(learned, "the corrected name is the one to know");
    }

    #[test]
    fn lines_can_go_and_come_without_mixing_up_the_matches() {
        let conn = conn();
        let mut new = misread();
        // The first line was no line at all, and one was missed at the end.
        new.items = vec![
            new.items[2].clone(),
            item("KRUH", 1.0),
            new.items[1].clone(),
        ];
        correct(&conn, new.clone(), &[Some(2), None, Some(1)]);
        assert_eq!(
            matches(&conn),
            [Some("milk".into()), None, Some("banana".into())]
        );
        assert_eq!(prices(&conn).len(), 2);

        new.items.remove(0);
        correct(&conn, new, &[Some(1), Some(2)]);
        assert_eq!(matches(&conn), [None, Some("banana".into())]);
        assert_eq!(
            prices(&conn),
            [("banana".into(), 1.59, None)],
            "the price went with its line"
        );
    }

    #[test]
    fn a_corrected_date_moves_the_prices_to_that_day() {
        let conn = conn();
        let mut new = misread();
        new.date = "2026-10-31".into();
        correct(&conn, new, &SAME);
        let noon = day_start_ms(NaiveDate::from_ymd_opt(2026, 10, 31).unwrap()) + 12 * 3_600_000;
        let on_day: i64 = conn
            .query_row("SELECT count(*) FROM ingredient_prices WHERE deleted_at IS NULL AND recorded_at = ?1", params![noon], |r| r.get(0))
            .unwrap();
        assert_eq!((on_day, prices(&conn).len()), (2, 2));
    }

    #[test]
    fn a_price_edited_by_hand_is_left_alone() {
        let conn = conn();
        conn.execute(
            "UPDATE ingredient_prices SET price = 1.39 WHERE ingredient_id = 'milk'",
            [],
        )
        .unwrap();
        let mut new = misread();
        new.items[2].price = 1.49;
        correct(&conn, new, &SAME);
        assert_eq!(prices(&conn)[1].1, 1.39);
        assert_eq!(matches(&conn)[2].as_deref(), Some("milk"));
    }

    #[test]
    fn a_misread_tax_number_is_taken_back_from_the_store() {
        let conn = conn();
        let tax = || -> Option<String> {
            conn.query_row("SELECT tax_id FROM stores WHERE id = 'lidl'", [], |r| {
                r.get(0)
            })
            .unwrap()
        };
        assert_eq!(tax().as_deref(), Some("66089976423"));
        let mut new = misread();
        new.tax_id = Some("66089976432".into());
        correct(&conn, new, &SAME);
        assert_eq!(tax().as_deref(), Some("66089976432"));
        assert_eq!(prices(&conn).len(), 2);
    }

    #[test]
    fn an_automatic_link_follows_the_corrected_total() {
        let conn = conn();
        let day = day_start_ms(NaiveDate::from_ymd_opt(2026, 11, 2).unwrap());
        for (id, amount) in [("wrong", 7.49), ("right", 4.08)] {
            conn.execute(
                "INSERT INTO transactions (id, type, amount, currency_code, amount_base, rate_used, date, note, is_draft, created_at, updated_at)
                 VALUES (?1, 'expense', ?2, 'EUR', ?2, 1.0, ?3, 'LIDL', 0, 1, 1)",
                params![id, amount, day],
            )
            .unwrap();
        }
        let linked = || -> Option<String> {
            conn.query_row(
                "SELECT transaction_id FROM receipts WHERE id = 'r'",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        run(&conn, "r", 5).unwrap();
        assert_eq!(linked().as_deref(), Some("wrong"));
        let mut new = misread();
        new.total = 4.08;
        correct(&conn, new, &SAME);
        assert_eq!(linked().as_deref(), Some("right"));
        let freed: bool = conn
            .query_row(
                "SELECT receipt_id IS NULL FROM transactions WHERE id = 'wrong'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(freed);
    }

    #[test]
    fn what_the_model_read_is_kept_until_it_is_the_reading_again() {
        let conn = conn();
        let model = || -> Option<String> {
            conn.query_row("SELECT model_json FROM receipts WHERE id = 'r'", [], |r| {
                r.get(0)
            })
            .unwrap()
        };
        assert_eq!(model(), None);
        for total in [1.0, 2.0] {
            let mut new = misread();
            new.total = total;
            correct(&conn, new, &SAME);
            assert_eq!(
                serde_json::from_str::<ParsedReceipt>(&model().unwrap()).unwrap(),
                misread()
            );
        }
        correct(&conn, misread(), &SAME);
        assert_eq!(model(), None);
    }

    #[test]
    fn a_bad_correction_is_refused() {
        let refuse = |change: fn(&mut ParsedReceipt), from: &[Option<usize>]| {
            let mut new = misread();
            change(&mut new);
            validate(&mut new, from, 3).unwrap_err()
        };
        assert!(refuse(|r| r.merchant = " ".into(), &SAME).contains("name"));
        assert!(refuse(|r| r.date = "soon".into(), &SAME).contains("soon"));
        assert!(refuse(|r| r.currency = "euro".into(), &SAME).contains("EUR"));
        assert!(refuse(|r| r.items[0].unit = Some("box".into()), &SAME).contains("box"));
        refuse(|_| {}, &[Some(0), Some(0), Some(1)]);
        refuse(|_| {}, &[Some(0), Some(1), Some(7)]);
        refuse(|_| {}, &[Some(0)]);
    }
}
