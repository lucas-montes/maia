//! Cleans a model's reading before it is saved (context/receipts/reading.md).
//!
//! Models, small ones above all, fill a field with whatever text is nearby:
//! the street address as the website, a VAT rate line (`A 5,50%`) as the VAT
//! number, `CB SANS CONTACT` as the tax number. And the date is asked for as
//! printed, so it is read here, day first, rather than by the model.
//!
//! The cleaning never invents a value. It keeps a value that fits its field,
//! rewrites it in the form the rest of the server reads (an ISO date, a bare
//! tax number, an upper-case country code), moves an address that came in as
//! the website, and otherwise drops it. Each value dropped or moved is a
//! [`Fix`]; what the model wrote stays in `receipt_readings.raw_text`.

use chrono::{Datelike, NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};

use crate::receipt_checks::{is_oib, is_siren, is_siret};
use crate::receipt_ocr::{PAYMENT_METHODS, ParsedItem, ParsedReceipt, TAX_ID_KINDS, UNITS};

/// A value the cleaning dropped or moved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fix {
    pub field: String,
    /// What the model wrote.
    pub seen: String,
    /// `dropped`, or `moved to <field>`.
    pub done: String,
}

impl Fix {
    fn dropped(field: &str, seen: &str) -> Self {
        Fix {
            field: field.into(),
            seen: seen.into(),
            done: "dropped".into(),
        }
    }
}

/// Cleans [r] in place and says what it dropped or moved. [today] bounds the
/// years a date may have.
pub fn clean(r: &mut ParsedReceipt, today: NaiveDate) -> Vec<Fix> {
    let mut fixes = Vec::new();
    for value in [
        &mut r.brand,
        &mut r.tax_id,
        &mut r.tax_id_kind,
        &mut r.vat_number,
        &mut r.address,
        &mut r.city,
        &mut r.postcode,
        &mut r.country,
        &mut r.branch,
        &mut r.website,
        &mut r.phone,
        &mut r.receipt_number,
        &mut r.payment_method,
        &mut r.card_last4,
        &mut r.loyalty,
    ] {
        blank_to_none(value);
    }

    if let Some(date) = read_date(&r.date, r.country.as_deref(), today) {
        r.date = date;
    }

    if let Some(raw) = r.website.take() {
        match website(&raw) {
            Some(site) => r.website = Some(site),
            None if r.address.is_none() && looks_like_address(&raw) => {
                r.address = Some(raw.trim().to_string());
                fixes.push(Fix {
                    field: "website".into(),
                    seen: raw,
                    done: "moved to address".into(),
                });
            }
            None => fixes.push(Fix::dropped("website", &raw)),
        }
    }

    if let Some(raw) = r.vat_number.take() {
        match vat_number(&raw) {
            Some(number) => r.vat_number = Some(number),
            None => fixes.push(Fix::dropped("vat_number", &raw)),
        }
    }

    if let Some(raw) = r.tax_id.take() {
        match tax_id(&raw) {
            Some((number, kind)) => {
                r.tax_id = Some(number);
                if let Some(kind) = kind {
                    r.tax_id_kind = Some(kind.into());
                }
            }
            None => fixes.push(Fix::dropped("tax_id", &raw)),
        }
    }
    keep_known(&mut r.tax_id_kind, &TAX_ID_KINDS, "tax_id_kind", &mut fixes);
    if r.tax_id.is_none() {
        r.tax_id_kind = None;
    }

    if let Some(raw) = r.card_last4.take() {
        match card_last4(&raw) {
            Some(digits) => r.card_last4 = Some(digits),
            None => fixes.push(Fix::dropped("card_last4", &raw)),
        }
    }

    if let Some(raw) = r.country.take() {
        match country(&raw) {
            Some(code) => r.country = Some(code),
            None => fixes.push(Fix::dropped("country", &raw)),
        }
    }

    for (field, value, digits) in [("postcode", &mut r.postcode, 3), ("phone", &mut r.phone, 6)] {
        if let Some(raw) = value.take() {
            if raw.chars().filter(char::is_ascii_digit).count() >= digits {
                *value = Some(raw);
            } else {
                fixes.push(Fix::dropped(field, &raw));
            }
        }
    }

    keep_known(
        &mut r.payment_method,
        &PAYMENT_METHODS,
        "payment_method",
        &mut fixes,
    );

    if let Some(code) = currency(&r.currency) {
        r.currency = code;
    }
    for (i, item) in r.items.iter_mut().enumerate() {
        if let Some(code) = currency(&item.currency) {
            item.currency = code;
        }
        blank_to_none(&mut item.unit);
        blank_to_none(&mut item.vat_code);
        blank_to_none(&mut item.code);
        if let Some(unit) = item.unit.as_mut() {
            *unit = unit.trim().to_lowercase();
        }
        if item.unit.as_deref().is_some_and(|u| !UNITS.contains(&u)) {
            item.unit = None;
        }
        package(i, item, &mut fixes);
    }
    for row in &mut r.vat {
        blank_to_none(&mut row.code);
    }
    fixes
}

/// Line [i]'s package (`matching::text::line_package`): one the model gave
/// that is no size, or is the weight of a weighed line, is dropped; a size
/// in the printed name fills it in; a line read as weighed that is a
/// package of that size ("CARSKA 1 kg" at its kilo price) becomes one piece.
fn package(i: usize, item: &mut ParsedItem, fixes: &mut Vec<Fix>) {
    use crate::matching::text::{Package, line_package};
    blank_to_none(&mut item.package);
    let field = format!("items[{i}].package");
    if let Some(given) = item.package.take() {
        if Package::parse(&given).is_some() {
            item.package = Some(given.trim().to_string());
        } else {
            fixes.push(Fix::dropped(&field, &given));
        }
    }
    let (found, a_package) = line_package(
        &item.name,
        item.package.as_deref(),
        item.quantity,
        item.unit.as_deref(),
        item.unit_price,
        item.price,
    );
    let Some(found) = found else {
        if let Some(given) = item.package.take() {
            fixes.push(Fix {
                field,
                seen: given,
                done: "dropped: the weight sold, not a package".into(),
            });
        }
        return;
    };
    if item.package.is_none() {
        item.package = Some(
            Package::find(&item.name)
                .map(|(_, printed)| printed)
                .unwrap_or_else(|| found.to_string()),
        );
    }
    if a_package {
        fixes.push(Fix {
            field: format!("items[{i}].unit"),
            seen: format!(
                "{} {}",
                item.quantity.unwrap_or(1.0),
                item.unit.as_deref().unwrap_or_default()
            ),
            done: format!("one package of {found}, not weighed"),
        });
        item.quantity = Some(1.0);
        item.unit = Some("pcs".into());
    }
}
fn blank_to_none(value: &mut Option<String>) {
    if value.as_deref().is_some_and(|v| {
        let v = v.trim();
        v.is_empty() || v.eq_ignore_ascii_case("null") || v.eq_ignore_ascii_case("n/a")
    }) {
        *value = None;
    }
}

/// Lower-cases a value that must be one of [known]; drops any other.
fn keep_known(value: &mut Option<String>, known: &[&str], field: &str, fixes: &mut Vec<Fix>) {
    let Some(raw) = value.take() else { return };
    let lower = raw.trim().to_lowercase();
    if known.contains(&lower.as_str()) {
        *value = Some(lower);
    } else {
        fixes.push(Fix::dropped(field, &raw));
    }
}

/// The date as `YYYY-MM-DDTHH:MM:SS` (or `YYYY-MM-DD` without a time), read
/// from what the receipt prints: day first, unless the year comes first or
/// the shop is in the US. `None` when no plausible date is found; the value
/// is then left as the model wrote it and the `date` check fails.
pub fn read_date(raw: &str, country: Option<&str>, today: NaiveDate) -> Option<String> {
    let plausible = |d: NaiveDate| d.year() >= 2000 && d.year() <= today.year() + 1;
    let raw = raw.trim();
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(raw) {
        // Already ISO, as a large model may still answer.
        return plausible(dt.date_naive()).then(|| raw.to_string());
    }
    let runs = runs(raw);
    let us = country.is_some_and(|c| c.trim().eq_ignore_ascii_case("US"));
    let mut found = None;
    for w in 0..runs.len().saturating_sub(4) {
        let [a, s1, b, s2, c] = [
            &runs[w],
            &runs[w + 1],
            &runs[w + 2],
            &runs[w + 3],
            &runs[w + 4],
        ];
        let separator =
            |s: &Run| matches!(s, Run::Other(t) if t.len() == 1 && "./-".contains(t.as_str()));
        let (Run::Digits(a), Run::Digits(b), Run::Digits(c)) = (a, b, c) else {
            continue;
        };
        if !separator(s1) || s1 != s2 {
            continue;
        }
        let n = |s: &str| s.parse::<i32>().ok();
        let year = |s: &str| match s.len() {
            2 => n(s).map(|y| 2000 + y),
            4 => n(s),
            _ => None,
        };
        let day = if a.len() == 4 {
            ymd(n(a), n(b), n(c))
        } else if us {
            ymd(year(c), n(a), n(b))
        } else {
            ymd(year(c), n(b), n(a))
        };
        if let Some(day) = day.filter(|d| plausible(*d)) {
            found = Some((day, w + 5));
            break;
        }
    }
    let (day, after) = found?;
    Some(match time(&runs[after..]) {
        Some(t) => format!("{}T{}", day.format("%Y-%m-%d"), t.format("%H:%M:%S")),
        None => day.format("%Y-%m-%d").to_string(),
    })
}

fn ymd(y: Option<i32>, m: Option<i32>, d: Option<i32>) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(y?, u32::try_from(m?).ok()?, u32::try_from(d?).ok()?)
}

/// The first `HH:MM[:SS]` (or `14h03`) in [runs].
fn time(runs: &[Run]) -> Option<NaiveTime> {
    for w in 0..runs.len() {
        let (Some(Run::Digits(h)), Some(Run::Other(s)), Some(Run::Digits(m))) =
            (runs.get(w), runs.get(w + 1), runs.get(w + 2))
        else {
            continue;
        };
        if h.len() > 2 || m.len() != 2 || !(s == ":" || s.eq_ignore_ascii_case("h")) {
            continue;
        }
        let seconds = match (runs.get(w + 3), runs.get(w + 4)) {
            (Some(Run::Other(c)), Some(Run::Digits(sec))) if c == ":" && sec.len() == 2 => {
                sec.parse().ok()
            }
            _ => Some(0),
        };
        if let Some(t) = NaiveTime::from_hms_opt(h.parse().ok()?, m.parse().ok()?, seconds?) {
            return Some(t);
        }
    }
    None
}

#[derive(Debug, PartialEq)]
enum Run {
    Digits(String),
    Other(String),
}

/// [raw] cut into runs of digits and runs of anything else, spaces dropped
/// from the latter.
fn runs(raw: &str) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for c in raw.chars() {
        let digit = c.is_ascii_digit();
        match out.last_mut() {
            Some(Run::Digits(s)) if digit => s.push(c),
            Some(Run::Other(s)) if !digit => {
                if !c.is_whitespace() {
                    s.push(c)
                }
            }
            _ if digit => out.push(Run::Digits(c.to_string())),
            _ => out.push(Run::Other(if c.is_whitespace() {
                String::new()
            } else {
                c.to_string()
            })),
        }
    }
    out
}

/// A web address: one word, a host of dotted labels ending in a 2–6 letter
/// top-level domain, maybe a path. Scheme and trailing punctuation removed.
pub fn website(raw: &str) -> Option<String> {
    let value = raw.trim().trim_end_matches(['_', '.', ',', ';', '/']);
    if value.is_empty() || value.contains(char::is_whitespace) {
        return None;
    }
    let bare = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
        .unwrap_or(value);
    let host = bare.split('/').next()?.to_lowercase();
    let labels: Vec<&str> = host.split('.').collect();
    let tld = labels.last()?;
    let label_ok = |l: &&str| {
        !l.is_empty()
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_alphanumeric() || c == '-')
    };
    (labels.len() >= 2
        && labels.iter().all(label_ok)
        && (2..=6).contains(&tld.len())
        && tld.chars().all(|c| c.is_ascii_alphabetic()))
    .then(|| bare.to_string())
}

/// Several words, letters and a run of four or more digits: a street with its
/// postcode.
fn looks_like_address(raw: &str) -> bool {
    raw.split_whitespace().count() >= 3
        && raw.chars().any(char::is_alphabetic)
        && runs(raw)
            .iter()
            .any(|r| matches!(r, Run::Digits(d) if (4..=5).contains(&d.len())))
}

const VAT_PREFIXES: [&str; 30] = [
    "AT", "BE", "BG", "CY", "CZ", "DE", "DK", "EE", "EL", "ES", "FI", "FR", "HR", "HU", "IE", "IT",
    "LT", "LU", "LV", "MT", "NL", "PL", "PT", "RO", "SE", "SI", "SK", "XI", "GB", "CH",
];

/// An EU VAT number: a country prefix and 8–12 letters or digits, at least 8
/// of them digits. Looked for in the whole value and in each word of it.
pub fn vat_number(raw: &str) -> Option<String> {
    let compact = |s: &str| -> String {
        s.chars()
            .filter(|c| !matches!(c, ' ' | '.' | '-'))
            .map(|c| c.to_ascii_uppercase())
            .collect()
    };
    let valid = |s: &String| {
        let (prefix, rest) = (s.get(..2)?, s.get(2..)?);
        (VAT_PREFIXES.contains(&prefix)
            && (8..=12).contains(&rest.len())
            && rest.chars().all(|c| c.is_ascii_alphanumeric())
            && rest.chars().filter(char::is_ascii_digit).count() >= 8)
            .then_some(())
    };
    std::iter::once(compact(raw))
        .chain(raw.split([' ', ':', ',', ';']).map(compact))
        .find(|s| valid(s).is_some())
}

/// The tax number's digits, and its kind when they pass its check digit. Digit
/// groups may be split by single spaces, dots or slashes (`315 084 004
/// 00011`). A valid OIB, SIRET or SIREN wins; otherwise one run of 8–14 digits
/// is kept as it is; otherwise nothing.
pub fn tax_id(raw: &str) -> Option<(String, Option<&'static str>)> {
    let mut groups: Vec<String> = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = raw.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if c.is_ascii_digit() {
            current.push(*c);
        } else {
            let joins = matches!(c, ' ' | '.' | '/')
                && !current.is_empty()
                && chars.get(i + 1).is_some_and(char::is_ascii_digit);
            if !joins && !current.is_empty() {
                groups.push(std::mem::take(&mut current));
            }
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }
    let digits = |s: &str| -> Vec<u32> { s.chars().filter_map(|c| c.to_digit(10)).collect() };
    for g in &groups {
        let d = digits(g);
        if is_oib(&d) {
            return Some((g.clone(), Some("oib")));
        }
        if is_siret(&d) {
            return Some((g.clone(), Some("siret")));
        }
        if is_siren(&d) {
            return Some((g.clone(), Some("siren")));
        }
        // A SIRET followed by more digits (`31508400400011016`).
        if g.len() > 14 && is_siret(&d[..14]) {
            return Some((g[..14].to_string(), Some("siret")));
        }
    }
    let long: Vec<&String> = groups
        .iter()
        .filter(|g| (8..=14).contains(&g.len()))
        .collect();
    match long.as_slice() {
        [one] => Some(((*one).clone(), None)),
        _ => None,
    }
}

/// The last four digits of a card: four digits alone, or the end of a masked
/// number (`************6510`). A long unmasked number is not a card's end.
pub fn card_last4(raw: &str) -> Option<String> {
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    let masked = raw.contains(['*', 'X', 'x', '•']);
    (digits.len() == 4 || (masked && digits.len() >= 4))
        .then(|| digits[digits.len() - 4..].to_string())
}

/// A country as its ISO 3166-1 alpha-2 code: a two-letter code, or the name
/// of a country these receipts come from.
pub fn country(raw: &str) -> Option<String> {
    let v = raw.trim();
    if v.len() == 2 && v.chars().all(|c| c.is_ascii_alphabetic()) {
        return Some(v.to_ascii_uppercase());
    }
    let code = match v.to_lowercase().as_str() {
        "croatia" | "hrvatska" | "republika hrvatska" => "HR",
        "france" => "FR",
        "germany" | "deutschland" => "DE",
        "slovenia" | "slovenija" => "SI",
        "italy" | "italia" => "IT",
        "austria" | "österreich" => "AT",
        "spain" | "españa" | "espana" => "ES",
        "portugal" => "PT",
        "belgium" | "belgique" => "BE",
        "netherlands" | "nederland" => "NL",
        "united kingdom" | "uk" => "GB",
        "united states" | "usa" => "US",
        _ => return None,
    };
    Some(code.into())
}

/// A currency as its ISO 4217 code, from a code or a symbol. `None` leaves the
/// value as it is.
pub fn currency(raw: &str) -> Option<String> {
    let v = raw.trim();
    let code = match v.to_lowercase().as_str() {
        "€" | "eur" | "euro" | "euros" => "EUR",
        "kn" | "hrk" | "kuna" => "HRK",
        "$" | "usd" | "us$" => "USD",
        "£" | "gbp" => "GBP",
        "chf" => "CHF",
        _ if v.len() == 3 && v.chars().all(|c| c.is_ascii_alphabetic()) => {
            return Some(v.to_ascii_uppercase());
        }
        _ => return None,
    };
    Some(code.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 11).unwrap()
    }

    fn date(raw: &str) -> Option<String> {
        read_date(raw, None, today())
    }

    #[test]
    fn dates_are_read_day_first_as_printed() {
        assert_eq!(
            date("18.09.2026 14:03").as_deref(),
            Some("2026-09-18T14:03:00")
        );
        assert_eq!(
            date("09/08/26 10:55:09").as_deref(),
            Some("2026-08-09T10:55:09")
        );
        assert_eq!(
            date("Datum: 02.11.2026. Vrijeme 18:02").as_deref(),
            Some("2026-11-02T18:02:00")
        );
        assert_eq!(
            date("18/09/2026 à 14h03").as_deref(),
            Some("2026-09-18T14:03:00")
        );
        assert_eq!(
            date("2026-09-18 14:03").as_deref(),
            Some("2026-09-18T14:03:00")
        );
        assert_eq!(date("18-09-2026").as_deref(), Some("2026-09-18"));
        assert_eq!(
            read_date("09/18/26 2:03", Some("US"), today()).as_deref(),
            Some("2026-09-18T02:03:00")
        );
    }

    #[test]
    fn an_iso_date_is_kept_only_with_a_plausible_year() {
        assert_eq!(
            date("2026-08-09T10:55:09Z").as_deref(),
            Some("2026-08-09T10:55:09Z")
        );
        // What small models made of the ISO format they were asked for.
        assert_eq!(date("0908-09-20T10:55:09Z"), None);
        assert_eq!(date("9980-08-09T10:55:09Z"), None);
        assert_eq!(date("1809-09-20"), None);
        assert_eq!(date("no date"), None);
    }

    #[test]
    fn websites_are_one_dotted_host() {
        assert_eq!(website("www.lidl.hr").as_deref(), Some("www.lidl.hr"));
        assert_eq!(website("https://www.dm.hr/").as_deref(), Some("www.dm.hr"));
        assert_eq!(website("www.konzum.hr_").as_deref(), Some("www.konzum.hr"));
        assert_eq!(
            website("www.lidl.hr/kontakt").as_deref(),
            Some("www.lidl.hr/kontakt")
        );
        for bad in [
            "9 AVENUE DU QUESNOY, 50300 ST MARTIN DES CHAMPS",
            "https://intermarche.com (Implied by logo)",
            "SPARHRVATSKA.CROATIA",
            "go.alweb.m",
            "31508400400011 (Siret)",
            "N/A",
        ] {
            assert_eq!(website(bad), None, "{bad}");
        }
    }

    #[test]
    fn vat_numbers_have_a_prefix_and_digits() {
        assert_eq!(
            vat_number("HR02023029348").as_deref(),
            Some("HR02023029348")
        );
        assert_eq!(
            vat_number("PDV br HR02023029348").as_deref(),
            Some("HR02023029348")
        );
        assert_eq!(
            vat_number("FR 12 315084004").as_deref(),
            Some("FR12315084004")
        );
        for bad in [
            "A 5,50%",
            "C 25,0 %",
            "PDV",
            "0.47",
            "BR.PROMETA: 2324",
            "62189/87017/151",
        ] {
            assert_eq!(vat_number(bad), None, "{bad}");
        }
    }

    #[test]
    fn tax_numbers_are_found_and_kinded() {
        assert_eq!(
            tax_id("31508400400011"),
            Some(("31508400400011".into(), Some("siret")))
        );
        assert_eq!(
            tax_id("Siret: 315 084 004 00011"),
            Some(("31508400400011".into(), Some("siret")))
        );
        assert_eq!(
            tax_id("31508400400011016"),
            Some(("31508400400011".into(), Some("siret")))
        );
        assert_eq!(
            tax_id("OIB: 66089976432, PJ: 0250"),
            Some(("66089976432".into(), Some("oib")))
        );
        for bad in [
            "CB SANS CONTACT",
            "RECAPITULATIF TVA",
            "64.68",
            "285274",
            "A 5,50%",
            ">=25.0%",
            "PDV",
        ] {
            assert_eq!(tax_id(bad), None, "{bad}");
        }
        assert_eq!(tax_id("2264ed0e-9e50-4086-b59e-1dbd9f5af881"), None);
    }

    #[test]
    fn card_digits_are_four_or_the_end_of_a_mask() {
        assert_eq!(card_last4("6510").as_deref(), Some("6510"));
        assert_eq!(card_last4("************6510").as_deref(), Some("6510"));
        assert_eq!(card_last4("3250390100291526238_card_number_partial"), None);
    }

    #[test]
    fn a_reading_is_cleaned_field_by_field() {
        // The Intermarché reading gemma4:12b gave.
        let mut r = ParsedReceipt {
            merchant: "Intermarche".into(),
            date: "18/09/2026 10:55:09".into(),
            total: 64.68,
            currency: "€".into(),
            tax_id: Some("31508400400011".into()),
            vat_number: Some("A 5,50%".into()),
            website: Some("9 AVENUE DU QUESNOY, 50300 ST MARTIN DES CHAMPS".into()),
            loyalty: Some("3250390100291526236".into()),
            country: Some("France".into()),
            payment_method: Some("Card".into()),
            postcode: Some("".into()),
            ..Default::default()
        };
        let fixes = clean(&mut r, today());
        assert_eq!(r.date, "2026-09-18T10:55:09");
        assert_eq!(r.currency, "EUR");
        assert_eq!(r.tax_id_kind.as_deref(), Some("siret"));
        assert_eq!(r.vat_number, None);
        assert_eq!(r.website, None);
        assert_eq!(
            r.address.as_deref(),
            Some("9 AVENUE DU QUESNOY, 50300 ST MARTIN DES CHAMPS")
        );
        assert_eq!(r.country.as_deref(), Some("FR"));
        assert_eq!(r.payment_method.as_deref(), Some("card"));
        assert_eq!(r.postcode, None);
        assert_eq!(r.loyalty.as_deref(), Some("3250390100291526236"));
        let done: Vec<(&str, &str)> = fixes
            .iter()
            .map(|f| (f.field.as_str(), f.done.as_str()))
            .collect();
        assert_eq!(
            done,
            [("website", "moved to address"), ("vat_number", "dropped")]
        );
    }

    #[test]
    fn a_kind_without_a_tax_number_goes_too() {
        let mut r = ParsedReceipt {
            tax_id: Some("CB SANS CONTACT".into()),
            tax_id_kind: Some("siret".into()),
            date: "2026-12-01".into(),
            ..Default::default()
        };
        let fixes = clean(&mut r, today());
        assert_eq!((r.tax_id, r.tax_id_kind), (None, None));
        assert_eq!(fixes, [Fix::dropped("tax_id", "CB SANS CONTACT")]);
    }

    /// The live examples: a size in the name fills in the package; "1 kg"
    /// read as a weighed kilo at its kilo price is one 1 kg package; a cut
    /// off name has none; a weighed line keeps none, even when the model
    /// copied its weight into package; what is no size is dropped.
    #[test]
    fn a_lines_package_comes_from_what_is_printed() {
        let line = |name: &str,
                    package: Option<&str>,
                    q: Option<f64>,
                    unit: Option<&str>,
                    up: Option<f64>,
                    price: f64| {
            crate::receipt_ocr::ParsedItem {
                name: name.into(),
                package: package.map(Into::into),
                quantity: q,
                unit: unit.map(Into::into),
                unit_price: up,
                price,
                ..Default::default()
            }
        };
        let mut r = ParsedReceipt {
            date: "2026-12-01".into(),
            items: vec![
                line(
                    "DORITOS PAPRIKA 160G",
                    None,
                    Some(1.0),
                    Some("pcs"),
                    Some(1.99),
                    1.99,
                ),
                line(
                    "CARSKA MJE.S-BUDGET 1 kg",
                    None,
                    Some(1.0),
                    Some("kg"),
                    Some(2.99),
                    2.99,
                ),
                line("LOOK LIMONADE ZERO 1", None, None, None, None, 1.29),
                line("PIVO", Some("6x0,33L"), Some(1.0), Some("pcs"), None, 6.49),
                line(
                    "PRSA PILEĆA K PLU",
                    Some("0.709 kg"),
                    Some(0.709),
                    Some("kg"),
                    Some(7.39),
                    5.24,
                ),
                line("KRUH", Some("big"), None, None, None, 1.0),
            ],
            ..Default::default()
        };
        let fixes = clean(&mut r, today());
        let packages: Vec<Option<&str>> = r.items.iter().map(|i| i.package.as_deref()).collect();
        assert_eq!(
            packages,
            [
                Some("160G"),
                Some("1 kg"),
                None,
                Some("6x0,33L"),
                None,
                None
            ]
        );
        let carska = &r.items[1];
        assert_eq!(
            (carska.quantity, carska.unit.as_deref()),
            (Some(1.0), Some("pcs"))
        );
        let prsa = &r.items[4];
        assert_eq!(
            (prsa.quantity, prsa.unit.as_deref()),
            (Some(0.709), Some("kg")),
            "still weighed"
        );
        let done: Vec<(&str, &str)> = fixes
            .iter()
            .map(|f| (f.field.as_str(), f.done.as_str()))
            .collect();
        assert_eq!(
            done,
            [
                ("items[1].unit", "one package of 1 kg, not weighed"),
                (
                    "items[4].package",
                    "dropped: the weight sold, not a package"
                ),
                ("items[5].package", "dropped"),
            ]
        );
    }
}
