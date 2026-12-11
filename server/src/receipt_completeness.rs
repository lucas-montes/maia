//! How much a reading is missing, which decides whether a better model reads
//! the receipt again (context/receipts/reading.md).
//!
//! A key field missing (`total`, `date`, `currency`, `merchant`) is always
//! too much: nothing can be matched without it. Otherwise the empty optional
//! fields, no lines and the failed checks are counted against a threshold
//! (`receipt_ocr.min_missing`).

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::receipt_checks::{self, Check, Status};
use crate::receipt_ocr::ParsedReceipt;

/// Fields without which a receipt cannot be matched.
pub const KEY_FIELDS: [&str; 4] = ["merchant", "date", "total", "currency"];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Completeness {
    /// Key fields empty or unreadable.
    pub missing_key: Vec<String>,
    /// Optional fields left empty, and `lines` when there are none.
    pub missing: Vec<String>,
    /// Checks that failed.
    pub failed_checks: Vec<String>,
    /// `missing` and `failed_checks` together.
    pub count: usize,
}

impl Completeness {
    /// Too much is missing: a better model should read it.
    pub fn incomplete(&self, min_missing: u32) -> bool {
        !self.missing_key.is_empty() || self.count >= min_missing as usize
    }

    /// Fewer things missing than [other]: key fields first, then the count.
    pub fn better_than(&self, other: &Completeness) -> bool {
        (self.missing_key.len(), self.count) < (other.missing_key.len(), other.count)
    }
}

fn blank(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(|v| v.trim().is_empty())
}

pub fn assess(reading: &ParsedReceipt, checks: &[Check]) -> Completeness {
    let mut missing_key = Vec::new();
    if reading.merchant.trim().is_empty() {
        missing_key.push("merchant");
    }
    // A year before 2000 is a misread date, as good as none for matching.
    if crate::matching::transactions::parse_day(&reading.date).is_none_or(|d| d.year() < 2000) {
        missing_key.push("date");
    }
    if !reading.total.is_finite() || reading.total == 0.0 {
        missing_key.push("total");
    }
    if reading.currency.trim().len() != 3 {
        missing_key.push("currency");
    }

    let mut missing = Vec::new();
    for (name, value) in [
        ("tax_id", &reading.tax_id),
        ("payment_method", &reading.payment_method),
        ("address", &reading.address),
        ("receipt_number", &reading.receipt_number),
    ] {
        if blank(value) {
            missing.push(name);
        }
    }
    // Card digits only matter for a card payment.
    if reading.payment_method.as_deref() == Some("card") && blank(&reading.card_last4) {
        missing.push("card_last4");
    }
    if reading.vat.is_empty() {
        missing.push("vat");
    }
    if reading.items.is_empty() {
        missing.push("lines");
    }

    let failed_checks: Vec<String> = checks
        .iter()
        .filter(|c| c.status == Status::Failed)
        .map(|c| c.name.clone())
        .collect();
    Completeness {
        count: missing.len() + failed_checks.len(),
        missing_key: missing_key.into_iter().map(String::from).collect(),
        missing: missing.into_iter().map(String::from).collect(),
        failed_checks,
    }
}

/// [`assess`] with the checks run as of [today].
pub fn of(reading: &ParsedReceipt, today: NaiveDate) -> Completeness {
    assess(reading, &receipt_checks::run(reading, today))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::receipt_ocr::{ParsedItem, ParsedVat};

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 10).unwrap()
    }

    fn complete() -> ParsedReceipt {
        ParsedReceipt {
            merchant: "Lidl Hrvatska d.o.o.".into(),
            tax_id: Some("66089976432".into()),
            address: Some("Ilica 1".into()),
            date: "2026-12-09".into(),
            receipt_number: Some("123".into()),
            payment_method: Some("card".into()),
            card_last4: Some("4242".into()),
            total: 2.5,
            currency: "EUR".into(),
            vat: vec![ParsedVat {
                rate: 25.0,
                base: Some(2.0),
                amount: 0.5,
                code: None,
            }],
            items: vec![ParsedItem {
                name: "Milk".into(),
                price: 2.5,
                currency: "EUR".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn a_complete_reading_misses_nothing() {
        let c = of(&complete(), today());
        assert_eq!(c, Completeness::default(), "{c:?}");
        assert!(!c.incomplete(1));
    }

    #[test]
    fn a_missing_key_field_is_always_incomplete() {
        let mut reading = complete();
        reading.total = 0.0;
        reading.date = "unreadable".into();
        let c = of(&reading, today());
        assert_eq!(c.missing_key, ["date", "total"]);
        assert!(c.incomplete(100));
    }

    #[test]
    fn optional_gaps_and_failed_checks_count_toward_the_threshold() {
        let mut reading = complete();
        reading.tax_id = None;
        reading.card_last4 = Some(" ".into());
        reading.total = 3.0; // the line no longer makes the total
        let c = of(&reading, today());
        assert!(c.missing_key.is_empty());
        assert_eq!(c.missing, ["tax_id", "card_last4"]);
        assert!(
            c.failed_checks.contains(&"lines_total".to_string()),
            "{c:?}"
        );
        assert_eq!(c.count, 2 + c.failed_checks.len());
        assert!(c.incomplete(3));
        assert!(!c.incomplete(10));
    }

    #[test]
    fn card_digits_are_only_missed_on_a_card_payment() {
        let mut reading = complete();
        reading.payment_method = Some("cash".into());
        reading.card_last4 = None;
        assert!(of(&reading, today()).missing.is_empty());
    }

    #[test]
    fn fewer_missing_key_fields_beat_a_lower_count() {
        let key = Completeness {
            missing_key: vec!["total".into()],
            count: 0,
            ..Default::default()
        };
        let many = Completeness {
            count: 5,
            ..Default::default()
        };
        assert!(many.better_than(&key));
        assert!(!key.better_than(&many));
        assert!(!many.better_than(&many.clone()), "a tie is not better");
    }
}
