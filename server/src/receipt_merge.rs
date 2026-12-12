//! One reading made of several, by per-field trust (Settings › Models &
//! pipelines › Field trust).
//!
//! A receipt's fields fall in five groups (`ai_setup::FIELD_GROUPS`). With
//! trust set, each group comes from the most trusted model whose reading has
//! a value for it that passes that group's checks; a group no trusted model
//! gives stays as the base reading (the most complete) has it. Lines are one
//! group: never merged line by line. context/receipts/reading.md.

use std::collections::BTreeMap;

use chrono::NaiveDate;

use crate::receipt_checks::{self, Status};
use crate::receipt_ocr::ParsedReceipt;

/// One model's latest reading of the receipt.
pub struct Candidate {
    pub reading_id: String,
    pub model_id: String,
    pub reading: ParsedReceipt,
}

/// The merged reading and, for each trusted group, the model and reading it
/// came from (the base's own included).
#[derive(Debug, PartialEq)]
pub struct Merged {
    pub reading: ParsedReceipt,
    pub base: String,
    /// group → (model id, reading id).
    pub sources: BTreeMap<String, (String, String)>,
}

impl Merged {
    /// Whether a group came from a reading other than the base: otherwise
    /// the base alone is the merge.
    pub fn needed(&self) -> bool {
        self.sources
            .values()
            .any(|(_, reading)| *reading != self.base)
    }
}

/// The checks whose failure means [group] of a reading is not to be trusted.
fn checks_of(group: &str) -> &'static [&'static str] {
    match group {
        "shop" => &["tax_id", "website", "vat_number"],
        "date" => &["date"],
        "totals" => &["lines_total"],
        "vat" => &["vat"],
        "lines" => &["lines_total", "line_prices"],
        _ => &[],
    }
}

/// Whether [r] has anything for [group].
fn has(r: &ParsedReceipt, group: &str) -> bool {
    match group {
        "shop" => !r.merchant.trim().is_empty(),
        "date" => !r.date.trim().is_empty(),
        "totals" => r.total > 0.0,
        "vat" => !r.vat.is_empty(),
        "lines" => !r.items.is_empty(),
        _ => false,
    }
}

/// Copies [group] from [from] into [to].
fn take(to: &mut ParsedReceipt, from: &ParsedReceipt, group: &str) {
    match group {
        "shop" => {
            to.merchant = from.merchant.clone();
            to.brand = from.brand.clone();
            to.tax_id = from.tax_id.clone();
            to.tax_id_kind = from.tax_id_kind.clone();
            to.vat_number = from.vat_number.clone();
            to.address = from.address.clone();
            to.city = from.city.clone();
            to.postcode = from.postcode.clone();
            to.country = from.country.clone();
            to.branch = from.branch.clone();
            to.website = from.website.clone();
            to.phone = from.phone.clone();
            to.loyalty = from.loyalty.clone();
        }
        "date" => to.date = from.date.clone(),
        "totals" => {
            to.total = from.total;
            to.subtotal = from.subtotal;
            to.currency = from.currency.clone();
            to.payment_method = from.payment_method.clone();
            to.card_last4 = from.card_last4.clone();
            to.receipt_number = from.receipt_number.clone();
        }
        "vat" => to.vat = from.vat.clone(),
        "lines" => {
            to.items = from.items.clone();
            to.discounts = from.discounts.clone();
        }
        _ => {}
    }
}

/// Merges [candidates] by [trust] (group → model ids, most trusted first).
/// `None` when there is nothing to merge: no candidates, or no trust set.
/// The base is the most complete candidate (the first of equals).
pub fn merge(
    candidates: &[Candidate],
    trust: &BTreeMap<String, Vec<String>>,
    today: NaiveDate,
) -> Option<Merged> {
    if trust.values().all(Vec::is_empty) {
        return None;
    }
    let assessed: Vec<_> = candidates
        .iter()
        .map(|c| {
            let checks = receipt_checks::run(&c.reading, today);
            let completeness = crate::receipt_completeness::assess(&c.reading, &checks);
            (c, checks, completeness)
        })
        .collect();
    let (base, _, _) = assessed.iter().reduce(|best, next| {
        if next.2.better_than(&best.2) {
            next
        } else {
            best
        }
    })?;
    let mut reading = base.reading.clone();
    let mut sources = BTreeMap::new();
    for (group, models) in trust {
        let passes = |checks: &[receipt_checks::Check]| {
            checks
                .iter()
                .filter(|c| checks_of(group).contains(&c.name.as_str()))
                .all(|c| c.status != Status::Failed)
        };
        let trusted = models.iter().find_map(|model| {
            assessed
                .iter()
                .find(|(c, checks, _)| {
                    &c.model_id == model && has(&c.reading, group) && passes(checks)
                })
                .map(|(c, _, _)| c)
        });
        if let Some(from) = trusted {
            if from.reading_id != base.reading_id {
                take(&mut reading, &from.reading, group);
            }
            sources.insert(
                group.clone(),
                (from.model_id.clone(), from.reading_id.clone()),
            );
        }
    }
    Some(Merged {
        reading,
        base: base.reading_id.clone(),
        sources,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::receipt_ocr::ParsedItem;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 11).unwrap()
    }

    fn reading(merchant: &str, date: &str, total: f64, lines: &[f64]) -> ParsedReceipt {
        ParsedReceipt {
            merchant: merchant.into(),
            date: date.into(),
            total,
            currency: "EUR".into(),
            items: lines
                .iter()
                .map(|p| ParsedItem {
                    name: "X".into(),
                    price: *p,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    fn candidate(id: &str, model: &str, reading: ParsedReceipt) -> Candidate {
        Candidate {
            reading_id: id.into(),
            model_id: model.into(),
            reading,
        }
    }

    fn trust(pairs: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
        pairs
            .iter()
            .map(|(g, ms)| (g.to_string(), ms.iter().map(|m| m.to_string()).collect()))
            .collect()
    }

    #[test]
    fn without_trust_nothing_is_merged() {
        let c = [candidate(
            "r1",
            "local",
            reading("Lidl", "2026-09-18", 3.5, &[3.5]),
        )];
        assert_eq!(merge(&c, &BTreeMap::new(), today()), None);
        assert_eq!(merge(&c, &trust(&[("date", &[])]), today()), None);
    }

    /// Gemini's reading is the base (local's date is impossible, so it misses
    /// a key field); the lines come from the trusted local reading, and the
    /// sources say so.
    #[test]
    fn each_group_comes_from_the_most_trusted_model_that_has_it() {
        let local = reading("Lidl", "1809-09-20", 4.5, &[3.5, 1.0]);
        let mut gemini = reading("LIDL", "2026-09-18T20:37:00", 4.5, &[4.5]);
        gemini.items[0].name = "ALL".into();
        let c = [
            candidate("r1", "local", local),
            candidate("r2", "gemini", gemini),
        ];
        let merged = merge(
            &c,
            &trust(&[("date", &["gemini", "local"]), ("lines", &["local"])]),
            today(),
        )
        .unwrap();
        assert_eq!(merged.reading.date, "2026-09-18T20:37:00");
        assert_eq!(merged.base, "r2");
        assert_eq!(merged.reading.items.len(), 2, "lines from local");
        assert_eq!(
            merged.sources.get("lines"),
            Some(&("local".to_string(), "r1".to_string()))
        );
        assert_eq!(
            merged.sources.get("date"),
            Some(&("gemini".to_string(), "r2".to_string())),
            "the base's own"
        );
        assert!(merged.needed());
    }

    /// A trusted model whose value fails its checks is passed over for the
    /// next one; with none left, the base keeps its own.
    #[test]
    fn a_failing_value_is_passed_over() {
        let base = reading("Lidl", "2026-09-18", 4.5, &[3.5, 1.0]);
        let bad_lines = reading("Lidl", "2026-09-18", 4.5, &[9.0]);
        let c = [
            candidate("r1", "local", base),
            candidate("r2", "gemini", bad_lines),
        ];
        let merged = merge(&c, &trust(&[("lines", &["gemini"])]), today()).unwrap();
        assert_eq!(merged.reading.items.len(), 2);
        assert!(merged.sources.is_empty());
        assert!(!merged.needed());
        assert_eq!(merged.base, "r1");
    }

    /// A model that read nothing for a group is not taken for it.
    #[test]
    fn an_empty_group_is_not_taken() {
        let mut with_vat = reading("Lidl", "2026-09-18", 4.5, &[3.5, 1.0]);
        with_vat.vat = vec![crate::receipt_ocr::ParsedVat {
            rate: 5.5,
            base: Some(4.27),
            amount: 0.23,
            code: Some("A".into()),
        }];
        let empty = reading("Lidl", "2026-09-18", 4.5, &[3.5, 1.0]);
        let c = [
            candidate("r1", "local", with_vat),
            candidate("r2", "gemini", empty),
        ];
        let merged = merge(&c, &trust(&[("vat", &["gemini", "local"])]), today()).unwrap();
        assert_eq!(merged.reading.vat.len(), 1);
        assert_eq!(
            merged.sources.get("vat").map(|(m, _)| m.as_str()),
            Some("local")
        );
        assert!(!merged.needed(), "local is the base");
    }
}
