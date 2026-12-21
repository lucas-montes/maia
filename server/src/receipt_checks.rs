//! Does a reading add up?
//!
//! Checks that need nothing but the reading itself: sums, line prices, VAT,
//! the date and the tax number's check digit. They only report. A failed check
//! changes neither the reading nor what it is matched to; it says the reading
//! is worth a look, and, over many receipts, which model reads best.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::matching::text::tax_digits;
use crate::matching::transactions::parse_day;
use crate::receipt_ocr::ParsedReceipt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    Failed,
    /// The receipt does not print what the check needs.
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Check {
    /// `lines_total`, `line_prices`, `vat`, `date`, `tax_id`, `website` or
    /// `vat_number`.
    pub name: String,
    pub status: Status,
    /// What does not agree; empty unless failed.
    pub detail: String,
}

/// One cent, with room for binary fractions.
const CENT: f64 = 0.011;
/// Cash totals are rounded to the nearest five cents in some countries.
const CASH_ROUNDING: f64 = 0.051;
/// VAT is often rounded per line and then summed.
const VAT_ROUNDING: f64 = 0.031;

/// Every check, in a fixed order. `today` decides what is in the future.
pub fn run(reading: &ParsedReceipt, today: NaiveDate) -> Vec<Check> {
    vec![
        check("lines_total", lines_total(reading)),
        check("line_prices", line_prices(reading)),
        check("vat", vat(reading)),
        check("date", date(reading, today)),
        check("tax_id", tax_id(reading)),
        check("website", website(reading)),
        check("vat_number", vat_number(reading)),
    ]
}

/// `None` is skipped, `Some(Ok)` passed, `Some(Err)` says what is wrong.
type Outcome = Option<Result<(), String>>;

fn check(name: &str, outcome: Outcome) -> Check {
    let (status, detail) = match outcome {
        None => (Status::Skipped, String::new()),
        Some(Ok(())) => (Status::Ok, String::new()),
        Some(Err(detail)) => (Status::Failed, detail),
    };
    Check {
        name: name.into(),
        status,
        detail,
    }
}

/// The lines come to the total, less the receipt-wide discounts or as they
/// are: some shops print the lines with the discount already taken off.
fn lines_total(r: &ParsedReceipt) -> Outcome {
    let foreign =
        |c: &str| !c.trim().is_empty() && !c.trim().eq_ignore_ascii_case(r.currency.trim());
    if r.items.is_empty() || r.items.iter().any(|i| foreign(&i.currency)) {
        return None;
    }
    let lines: f64 = r.items.iter().map(|i| i.price).sum();
    let discounts: f64 = r.discounts.iter().map(|d| d.amount).sum();
    let sum = lines - discounts;
    let tolerance = if r.payment_method.as_deref() == Some("cash") {
        CASH_ROUNDING
    } else {
        CENT
    };
    let makes_total = |v: f64| (v - r.total).abs() <= tolerance;
    Some(if makes_total(sum) || makes_total(lines) {
        Ok(())
    } else if discounts != 0.0 {
        Err(format!(
            "lines {lines:.2} less discounts {discounts:.2} make {sum:.2}, but the total is {:.2}",
            r.total
        ))
    } else {
        Err(format!(
            "lines make {sum:.2}, but the total is {:.2}",
            r.total
        ))
    })
}

/// Quantity × unit price, less the line's discount, is the line's price.
fn line_prices(r: &ParsedReceipt) -> Outcome {
    let mut checked = false;
    let mut wrong = Vec::new();
    for item in &r.items {
        let (Some(quantity), Some(unit_price)) = (item.quantity, item.unit_price) else {
            continue;
        };
        checked = true;
        let unit = item.unit.as_deref().unwrap_or("pcs");
        // A weight in g or ml is usually priced per kg or l.
        let quantities: &[f64] = match unit {
            "g" | "ml" => &[quantity, quantity / 1000.0],
            _ => &[quantity],
        };
        // A printed weight is itself rounded, to a gram.
        let tolerance = if unit == "pcs" {
            CENT
        } else {
            CENT + unit_price.abs() * 0.0005
        };
        let expected = |q: &f64| q * unit_price - item.discount.unwrap_or(0.0);
        if !quantities
            .iter()
            .any(|q| (expected(q) - item.price).abs() <= tolerance)
        {
            wrong.push(format!(
                "{}: {quantity} × {unit_price} should be {:.2}, not {:.2}",
                item.name,
                quantities.last().map(expected).unwrap_or_default(),
                item.price
            ));
        }
    }
    checked.then(|| {
        if wrong.is_empty() {
            Ok(())
        } else {
            Err(wrong.join("; "))
        }
    })
}

/// Each VAT amount is its rate of its base.
fn vat(r: &ParsedReceipt) -> Outcome {
    let mut checked = false;
    let mut wrong = Vec::new();
    for v in &r.vat {
        let Some(base) = v.base else { continue };
        checked = true;
        let expected = base * v.rate / 100.0;
        if (expected - v.amount).abs() > VAT_ROUNDING {
            wrong.push(format!(
                "{}% of {base:.2} should be {expected:.2}, not {:.2}",
                v.rate, v.amount
            ));
        }
    }
    checked.then(|| {
        if wrong.is_empty() {
            Ok(())
        } else {
            Err(wrong.join("; "))
        }
    })
}

/// The date can be read, is not in the future (a day of slack covers a shop
/// in another time zone) and is not before 2000: a year like 0908 is a
/// misread date. Old receipts are imported too, so age alone is no fault.
fn date(r: &ParsedReceipt, today: NaiveDate) -> Outcome {
    Some(match parse_day(&r.date) {
        None => Err(format!("“{}” is not a date", r.date.trim())),
        Some(day) if (day - today).num_days() > 1 => Err(format!("{day} is in the future")),
        Some(day) if day.year() < 2000 => Err(format!("{day} is not a plausible date")),
        Some(_) => Ok(()),
    })
}

/// The website is a web address, not the street or anything else nearby.
fn website(r: &ParsedReceipt) -> Outcome {
    let raw = r.website.as_deref().filter(|v| !v.trim().is_empty())?;
    Some(match crate::receipt_normalize::website(raw) {
        Some(_) => Ok(()),
        None => Err(format!("“{}” is not a web address", raw.trim())),
    })
}

/// The VAT number is a country prefix and digits, not a VAT rate line.
fn vat_number(r: &ParsedReceipt) -> Outcome {
    let raw = r.vat_number.as_deref().filter(|v| !v.trim().is_empty())?;
    Some(match crate::receipt_normalize::vat_number(raw) {
        Some(_) => Ok(()),
        None => Err(format!("“{}” is not a VAT number", raw.trim())),
    })
}

/// The tax number has the right length and check digit for its kind.
fn tax_id(r: &ParsedReceipt) -> Outcome {
    let raw = r.tax_id.as_deref().filter(|t| !t.trim().is_empty())?;
    let number = tax_digits(raw);
    let digits: Option<Vec<u32>> = number.chars().map(|c| c.to_digit(10)).collect();
    let valid = |test: fn(&[u32]) -> bool| digits.as_deref().is_some_and(test);
    let (kind, ok) = match r.tax_id_kind.as_deref()? {
        "oib" => ("OIB", valid(is_oib)),
        "siret" => ("SIRET", valid(is_siret)),
        "siren" => ("SIREN", valid(is_siren)),
        _ => return None,
    };
    Some(if ok {
        Ok(())
    } else {
        Err(format!("{raw} is not a valid {kind}"))
    })
}

/// ISO 7064 MOD 11,10 over eleven digits.
pub(crate) fn is_oib(d: &[u32]) -> bool {
    let [body @ .., last] = d else { return false };
    if d.len() != 11 {
        return false;
    }
    let rest = body.iter().fold(10, |acc, n| {
        let sum = (acc + n) % 10;
        (if sum == 0 { 10 } else { sum }) * 2 % 11
    });
    (11 - rest) % 10 == *last
}

/// Luhn over fourteen digits, except La Poste's branches, whose digits add up
/// to a multiple of five instead.
pub(crate) fn is_siret(d: &[u32]) -> bool {
    const LA_POSTE: [u32; 9] = [3, 5, 6, 0, 0, 0, 0, 0, 0];
    d.len() == 14 && (luhn(d) || (d.starts_with(&LA_POSTE) && d.iter().sum::<u32>() % 5 == 0))
}

/// Nine digits passing Luhn.
pub(crate) fn is_siren(d: &[u32]) -> bool {
    d.len() == 9 && luhn(d)
}

fn luhn(d: &[u32]) -> bool {
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, n)| match i % 2 {
            0 => *n,
            _ if *n > 4 => n * 2 - 9,
            _ => n * 2,
        })
        .sum();
    sum % 10 == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::receipt_ocr::{ParsedDiscount, ParsedItem, ParsedVat};

    fn item(price: f64) -> ParsedItem {
        ParsedItem {
            name: "X".into(),
            price,
            currency: "EUR".into(),
            ..Default::default()
        }
    }

    fn receipt(total: f64, items: Vec<ParsedItem>) -> ParsedReceipt {
        ParsedReceipt {
            total,
            currency: "EUR".into(),
            date: "2026-08-01T18:02:00".into(),
            items,
            ..Default::default()
        }
    }

    fn status(r: &ParsedReceipt, name: &str) -> (Status, String) {
        let today = NaiveDate::from_ymd_opt(2026, 8, 2).unwrap();
        let c = run(r, today).into_iter().find(|c| c.name == name).unwrap();
        (c.status, c.detail)
    }

    #[test]
    fn lines_less_discounts_make_the_total() {
        let mut r = receipt(2.5, vec![item(1.2), item(1.8)]);
        let (s, detail) = status(&r, "lines_total");
        assert_eq!(s, Status::Failed);
        assert!(
            detail.contains("3.00") && detail.contains("2.50"),
            "{detail}"
        );
        r.discounts = vec![ParsedDiscount {
            description: "card".into(),
            amount: 0.5,
        }];
        assert_eq!(status(&r, "lines_total").0, Status::Ok);
        // The discount is already in the lines.
        r.total = 3.0;
        assert_eq!(status(&r, "lines_total").0, Status::Ok);
        r.total = 2.0;
        assert_eq!(status(&r, "lines_total").0, Status::Failed);
        assert_eq!(
            status(&receipt(2.5, vec![]), "lines_total").0,
            Status::Skipped
        );
    }

    #[test]
    fn only_cash_is_rounded_to_five_cents() {
        let mut r = receipt(3.05, vec![item(3.02)]);
        assert_eq!(status(&r, "lines_total").0, Status::Failed);
        r.payment_method = Some("cash".into());
        assert_eq!(status(&r, "lines_total").0, Status::Ok);
    }

    #[test]
    fn a_line_is_quantity_times_unit_price() {
        let line = |quantity, unit: &str, unit_price, discount, price| ParsedItem {
            quantity: Some(quantity),
            unit: Some(unit.into()),
            unit_price: Some(unit_price),
            discount,
            ..item(price)
        };
        let test = |i| status(&receipt(0.0, vec![i]), "line_prices").0;
        assert_eq!(test(line(1.234, "kg", 1.29, None, 1.59)), Status::Ok);
        assert_eq!(
            test(line(250.0, "g", 8.0, None, 2.0)),
            Status::Ok,
            "priced per kg"
        );
        assert_eq!(test(line(2.0, "pcs", 1.5, Some(0.5), 2.5)), Status::Ok);
        assert_eq!(test(line(2.0, "pcs", 1.5, None, 1.5)), Status::Failed);
        assert_eq!(test(item(1.0)), Status::Skipped);
    }

    #[test]
    fn vat_is_its_rate_of_its_base() {
        let mut r = receipt(0.0, vec![]);
        assert_eq!(status(&r, "vat").0, Status::Skipped);
        r.vat = vec![ParsedVat {
            rate: 25.0,
            base: Some(18.95),
            amount: 4.74,
            code: None,
        }];
        assert_eq!(status(&r, "vat").0, Status::Ok);
        r.vat[0].amount = 7.44;
        assert_eq!(status(&r, "vat").0, Status::Failed);
    }

    #[test]
    fn the_date_reads_and_is_not_ahead() {
        let mut r = receipt(0.0, vec![]);
        assert_eq!(status(&r, "date").0, Status::Ok);
        for bad in [
            "2027-08-01",
            "yesterday",
            "",
            "0908-09-20T10:55:09Z",
            "1999-12-31",
        ] {
            r.date = bad.into();
            assert_eq!(status(&r, "date").0, Status::Failed, "{bad}");
        }
    }

    #[test]
    fn website_and_vat_number_have_their_shape() {
        let mut r = receipt(0.0, vec![]);
        assert_eq!(status(&r, "website").0, Status::Skipped);
        r.website = Some("www.lidl.hr".into());
        r.vat_number = Some("HR66089976432".into());
        assert_eq!(status(&r, "website").0, Status::Ok);
        assert_eq!(status(&r, "vat_number").0, Status::Ok);
        r.website = Some("9 AVENUE DU QUESNOY, 50300 ST MARTIN DES CHAMPS".into());
        r.vat_number = Some("A 5,50%".into());
        assert_eq!(status(&r, "website").0, Status::Failed);
        assert_eq!(status(&r, "vat_number").0, Status::Failed);
    }

    #[test]
    fn tax_numbers_have_a_check_digit() {
        let mut r = receipt(0.0, vec![]);
        let mut test = |kind: &str, id: &str| {
            r.tax_id_kind = Some(kind.into());
            r.tax_id = Some(id.into());
            status(&r, "tax_id").0
        };
        assert_eq!(test("oib", "66089976432"), Status::Ok);
        assert_eq!(test("oib", "HR66089976432"), Status::Ok);
        assert_eq!(
            test("oib", "66089976423"),
            Status::Failed,
            "two digits swapped"
        );
        assert_eq!(test("siren", "732 829 320"), Status::Ok);
        assert_eq!(test("siret", "732 829 320 00074"), Status::Ok);
        assert_eq!(test("siret", "732 829 320 00075"), Status::Failed);
        assert_eq!(test("other", "123"), Status::Skipped);
    }
}
