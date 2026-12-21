//! What is wrong with a receipt, or still open on it: one list, worked out
//! here and shown the same by the desktop's list, page, filter and confirm
//! dialog. Computed from the reading and what it is matched to; only a
//! matching that failed is stored (`receipts.match_error`).
//! context/receipts/reading.md#issues.
//!
//! How the last read went is not an issue of the receipt: `reads::failure`.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate};
use rusqlite::{Connection, params};
use serde::Serialize;

use crate::matching::{catalog, transactions::parse_day};
use crate::receipt_checks::{self, Status};
use crate::receipt_completeness;
use crate::receipt_ocr::ParsedReceipt;

/// Worst first; issues are listed in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Nothing can be matched without it.
    Blocking,
    /// The server failed, not the receipt.
    Fault,
    /// The reading is probably wrong.
    Wrong,
    /// The user has something to decide.
    Open,
    /// Worth knowing; asks nothing of the user.
    Info,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    /// `merchant`, `date`, `total`, `currency`; `match_failed`; a check's name
    /// (`receipt_checks`); `store`, `transaction`, `lines`; `not_read`.
    pub code: String,
    pub severity: Severity,
    /// What does not agree, or the server's error; may be empty.
    pub detail: String,
    /// For `lines`: how many have no product.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    /// For `not_read`: the optional fields left empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
}

fn issue(code: &str, severity: Severity, detail: impl Into<String>) -> Issue {
    Issue {
        code: code.into(),
        severity,
        detail: detail.into(),
        count: None,
        fields: Vec::new(),
    }
}

/// What is wrong with the reading itself. [sent] is the day the picture came
/// in: a receipt is never from after it. Its age is no fault, since old
/// receipts are imported too.
fn of_reading(reading: &ParsedReceipt, sent: Option<NaiveDate>, today: NaiveDate) -> Vec<Issue> {
    let checks = receipt_checks::run(reading, today);
    let missing = receipt_completeness::assess(reading, &checks);
    let is_missing = |code: &str| missing.missing_key.iter().any(|k| k == code);
    let mut out: Vec<Issue> = missing
        .missing_key
        .iter()
        .map(|code| {
            let detail = checks
                .iter()
                .find(|c| c.name == *code && code == "date" && !reading.date.trim().is_empty())
                .map(|c| c.detail.clone());
            issue(code, Severity::Blocking, detail.unwrap_or_default())
        })
        .collect();
    for c in checks.iter().filter(|c| c.status == Status::Failed) {
        // Said already, as the field that is missing.
        if is_missing(&c.name) || (c.name == "lines_total" && is_missing("total")) {
            continue;
        }
        out.push(issue(&c.name, Severity::Wrong, c.detail.clone()));
    }
    if let (Some(day), Some(sent)) = (parse_day(&reading.date), sent) {
        let after = (day - sent).num_days();
        if after > 1 && !out.iter().any(|i| i.code == "date") {
            out.push(issue(
                "date",
                Severity::Wrong,
                format!("{day} is {after} days after it was sent"),
            ));
        }
    }
    if !missing.missing.is_empty() {
        out.push(Issue {
            fields: missing.missing,
            ..issue("not_read", Severity::Info, "")
        });
    }
    out
}

fn without_product(count: i64) -> Issue {
    Issue {
        count: Some(count),
        ..issue("lines", Severity::Open, "")
    }
}

/// The issues of every live receipt that was read, by receipt id; a receipt
/// without any has an empty list. A confirmed one keeps only what can still be
/// settled: its transaction and its lines' products.
pub fn all(conn: &Connection, today: NaiveDate) -> rusqlite::Result<BTreeMap<String, Vec<Issue>>> {
    list(conn, None, today)
}

/// [`all`] for one receipt; empty when it was not read.
pub fn of(conn: &Connection, id: &str, today: NaiveDate) -> rusqlite::Result<Vec<Issue>> {
    Ok(list(conn, Some(id), today)?.remove(id).unwrap_or_default())
}

struct Row {
    id: String,
    json: String,
    created_at: i64,
    has_store: bool,
    has_transaction: bool,
    confirmed: bool,
    match_error: Option<String>,
}

fn list(
    conn: &Connection,
    only: Option<&str>,
    today: NaiveDate,
) -> rusqlite::Result<BTreeMap<String, Vec<Issue>>> {
    let rows: Vec<Row> = conn
        .prepare(
            "SELECT id, parsed_json, created_at, store_id IS NOT NULL, transaction_id IS NOT NULL,
                    confirmed_at IS NOT NULL, match_error
               FROM receipts
              WHERE deleted_at IS NULL AND parsed = 1 AND parsed_json IS NOT NULL
                AND (?1 IS NULL OR id = ?1)",
        )?
        .query_map(params![only], |r| {
            Ok(Row {
                id: r.get(0)?,
                json: r.get(1)?,
                created_at: r.get(2)?,
                has_store: r.get(3)?,
                has_transaction: r.get(4)?,
                confirmed: r.get(5)?,
                match_error: r.get(6)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut still_open: BTreeMap<String, catalog::StillOpen> = if rows.iter().any(|r| r.confirmed) {
        catalog::still_open(conn)?.into_iter().collect()
    } else {
        BTreeMap::new()
    };
    let mut out = BTreeMap::new();
    for row in rows {
        if row.confirmed {
            let mut issues = Vec::new();
            if let Some(open) = still_open.remove(&row.id) {
                if open.transaction {
                    issues.push(issue("transaction", Severity::Open, ""));
                }
                if open.lines > 0 {
                    issues.push(without_product(open.lines));
                }
            }
            out.insert(row.id, issues);
            continue;
        }
        let Ok(reading) = serde_json::from_str::<ParsedReceipt>(&row.json) else {
            continue;
        };
        let sent = DateTime::from_timestamp_millis(row.created_at).map(|t| t.date_naive());
        let mut issues = of_reading(&reading, sent, today);
        if let Some(error) = row.match_error {
            // Nobody looked for the shop, payment and products, so they are
            // not called unknown.
            issues.push(issue("match_failed", Severity::Fault, error));
        } else {
            if !row.has_store {
                issues.push(issue("store", Severity::Open, ""));
            }
            if !row.has_transaction && reading.payment_method.as_deref() != Some("cash") {
                issues.push(issue("transaction", Severity::Open, ""));
            }
            let lines = catalog::lines_without_product(conn, &row.id, &reading)?;
            if lines > 0 {
                issues.push(without_product(lines as i64));
            }
        }
        // Stable: within a severity, the order above.
        issues.sort_by_key(|i| i.severity);
        out.insert(row.id, issues);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::receipt_ocr::ParsedItem;

    const DAY: i64 = 86_400_000;

    fn day(d: &str) -> NaiveDate {
        d.parse().unwrap()
    }

    fn reading() -> ParsedReceipt {
        ParsedReceipt {
            merchant: "Lidl".into(),
            date: "2026-12-01".into(),
            total: 2.0,
            currency: "EUR".into(),
            items: vec![ParsedItem {
                name: "Bread".into(),
                price: 2.0,
                currency: "EUR".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn codes(issues: &[Issue]) -> Vec<(&str, Severity)> {
        issues
            .iter()
            .map(|i| (i.code.as_str(), i.severity))
            .collect()
    }

    #[test]
    fn optional_fields_only_inform() {
        let issues = of_reading(&reading(), Some(day("2026-12-02")), day("2026-12-10"));
        assert_eq!(codes(&issues), [("not_read", Severity::Info)]);
        assert!(issues[0].fields.contains(&"tax_id".to_string()));
    }

    #[test]
    fn a_missing_field_is_said_once_and_a_wrong_one_with_why() {
        let r = ParsedReceipt {
            date: "soon".into(),
            total: 0.0,
            ..reading()
        };
        let issues = of_reading(&r, None, day("2026-12-10"));
        assert_eq!(
            codes(&issues)[..2],
            [("date", Severity::Blocking), ("total", Severity::Blocking)]
        );
        assert_eq!(issues[0].detail, "“soon” is not a date");
        assert_eq!(issues.len(), 3, "{issues:?}");
        let r = ParsedReceipt {
            total: 3.0,
            ..reading()
        };
        assert_eq!(
            of_reading(&r, None, day("2026-12-10"))[0].code,
            "lines_total"
        );
    }

    #[test]
    fn a_date_after_the_day_it_was_sent_is_wrong_and_an_old_one_is_not() {
        let at = |sent: &str| of_reading(&reading(), Some(day(sent)), day("2026-12-10"));
        assert_eq!(codes(&at("2026-11-20"))[0], ("date", Severity::Wrong));
        assert_eq!(codes(&at("2026-12-10")).len(), 1);
        let old = ParsedReceipt {
            date: "2016-12-01".into(),
            ..reading()
        };
        assert_eq!(
            of_reading(&old, Some(day("2026-12-02")), day("2026-12-10")).len(),
            1
        );
    }

    #[test]
    fn matching_that_failed_is_said_instead_of_what_it_did_not_find() {
        let conn = crate::db::init_memory().unwrap().get().unwrap();
        let sent = 20_790 * DAY; // 2026-12-03
        conn.execute(
            "INSERT INTO receipts (id, local_path, parsed, parsed_json, created_at, updated_at) VALUES ('r1', '', 1, ?1, ?2, 1), ('r2', '', 0, NULL, ?2, 1)",
            params![serde_json::to_string(&reading()).unwrap(), sent],
        )
        .unwrap();
        let today = day("2026-12-10");
        let issues = of(&conn, "r1", today).unwrap();
        assert_eq!(
            codes(&issues),
            [
                ("store", Severity::Open),
                ("transaction", Severity::Open),
                ("lines", Severity::Open),
                ("not_read", Severity::Info)
            ]
        );
        assert_eq!(issues[2].count, Some(1));
        conn.execute("UPDATE receipts SET match_error = 'boom'", [])
            .unwrap();
        let failed = of(&conn, "r1", today).unwrap();
        assert_eq!(
            codes(&failed),
            [
                ("match_failed", Severity::Fault),
                ("not_read", Severity::Info)
            ]
        );
        assert_eq!(all(&conn, today).unwrap().len(), 1, "only what was read");
        conn.execute(
            "UPDATE receipts SET confirmed_at = 5, match_error = NULL WHERE id = 'r1'",
            [],
        )
        .unwrap();
        assert_eq!(
            codes(&of(&conn, "r1", today).unwrap()),
            [("transaction", Severity::Open), ("lines", Severity::Open)]
        );
    }
}
