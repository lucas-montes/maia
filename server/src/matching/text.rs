//! The one normaliser every matcher shares, and the purchase day a card
//! payment's description carries.
//!
//! Merchant names, statement descriptions and printed product names all go
//! through [`tokens`]: lower case, no diacritics, no punctuation, no legal
//! form (`d.o.o.`, `SAS`), no card boilerplate (`Paiement par carte X6510`)
//! and no bare numbers. What is left is what names the shop or the product.

use chrono::{Datelike, NaiveDate, TimeZone, Utc};

/// Legal forms written as one token once punctuation is gone.
const LEGAL_TOKENS: &[&str] = &[
    "doo", "dd", "kd", "jdoo", "sa", "sas", "sasu", "sarl", "eurl", "snc", "gmbh", "ag", "kg",
    "ltd", "inc", "llc", "plc", "srl", "spa", "bv", "nv", "ab", "oy", "as", "co",
];

/// Legal forms written with dots (`d.o.o.`), which split into letters.
const LEGAL_SEQUENCES: &[&[&str]] = &[
    &["j", "d", "o", "o"],
    &["d", "o", "o"],
    &["d", "d"],
    &["k", "d"],
    &["s", "a", "s"],
    &["s", "a"],
    &["s", "r", "l"],
];

/// Words a bank wraps around a card payment or a transfer.
const BOILERPLATE: &[&str] = &[
    "paiement",
    "par",
    "carte",
    "cb",
    "prlvt",
    "prelevement",
    "sepa",
    "vir",
    "virement",
    "inst",
    "emis",
    "recu",
    "vers",
    "de",
    "achat",
    "card",
    "payment",
    "purchase",
    "pos",
];

/// Folds the diacritics the receipts and statements use onto plain letters.
fn fold(c: char) -> &'static str {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => "a",
        'ç' | 'ć' | 'č' => "c",
        'đ' | 'ď' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ě' => "e",
        'ì' | 'í' | 'î' | 'ï' => "i",
        'ñ' | 'ń' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => "o",
        'ù' | 'ú' | 'û' | 'ü' | 'ů' => "u",
        'ý' | 'ÿ' => "y",
        'š' | 'ś' => "s",
        'ž' | 'ź' | 'ż' => "z",
        'ř' => "r",
        'ł' => "l",
        'œ' => "oe",
        'æ' => "ae",
        'ß' => "ss",
        _ => "",
    }
}

/// Lower case, diacritics folded, everything that is not a letter or digit a
/// space.
pub fn simplify(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let folded = fold(c);
        if !folded.is_empty() {
            out.push_str(folded);
        } else if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if c.is_alphanumeric() {
            out.push(c);
        } else {
            out.push(' ');
        }
    }
    out
}

/// A card reference like `x6510`.
fn is_card_ref(token: &str) -> bool {
    token.len() >= 4 && token.starts_with('x') && token[1..].chars().all(|c| c.is_ascii_digit())
}

/// The words that name a shop or a product, in order.
pub fn tokens(text: &str) -> Vec<String> {
    let raw: Vec<String> = simplify(text)
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    'outer: while i < raw.len() {
        for seq in LEGAL_SEQUENCES {
            if raw.len() - i >= seq.len()
                && raw[i..i + seq.len()]
                    .iter()
                    .zip(seq.iter())
                    .all(|(a, b)| a == b)
            {
                i += seq.len();
                continue 'outer;
            }
        }
        let t = &raw[i];
        i += 1;
        if LEGAL_TOKENS.contains(&t.as_str())
            || BOILERPLATE.contains(&t.as_str())
            || is_card_ref(t)
            || t.chars().all(|c| c.is_ascii_digit())
        {
            continue;
        }
        out.push(t.clone());
    }
    out
}

/// [`tokens`] joined with single spaces: the key aliases are stored under.
pub fn normalize(text: &str) -> String {
    tokens(text).join(" ")
}

/// How much of `a` is in `b`: the share of `a`'s tokens that `b` holds.
pub fn overlap(a: &[String], b: &[String]) -> f64 {
    if a.is_empty() {
        return 0.0;
    }
    let hits = a.iter().filter(|t| b.contains(t)).count();
    hits as f64 / a.len() as f64
}

/// Title Case for a name built from a receipt: `LIDL HRVATSKA` → `Lidl Hrvatska`.
pub fn title(text: &str) -> String {
    text.split_whitespace()
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => first
                    .to_uppercase()
                    .chain(chars.flat_map(char::to_lowercase))
                    .collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// A tax number compared as digits and letters only, upper case: `HR 660-89`
/// and `hr66089` are the same number.
pub fn tax_key(raw: &str) -> String {
    raw.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// The digits of a tax number without a leading country code: a VAT number
/// `HR66089976432` holds the OIB `66089976432`.
pub fn tax_digits(raw: &str) -> String {
    let key = tax_key(raw);
    key.trim_start_matches(|c: char| c.is_ascii_alphabetic())
        .to_string()
}

/// Midnight UTC of a day, in epoch milliseconds.
pub fn day_start_ms(date: NaiveDate) -> i64 {
    Utc.from_utc_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
        .timestamp_millis()
}

/// The UTC day of an epoch-milliseconds instant.
pub fn day_of(ms: i64) -> Option<NaiveDate> {
    chrono::DateTime::from_timestamp_millis(ms).map(|d| d.date_naive())
}

/// The purchase day a card payment's description carries, `… SPAR ZAGREB
/// 30/07 - Spar` → 30 July, given when it posted. The year is the posting
/// year, or the one before when that would put the purchase after the posting
/// (bought on 30/12, posted on 2/1). `None` when the text holds no `dd/mm`.
pub fn purchase_day(description: &str, posted_ms: i64) -> Option<NaiveDate> {
    let posted = day_of(posted_ms)?;
    let bytes = description.as_bytes();
    let digit = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    let mut found = None;
    for i in 0..bytes.len() {
        // dd/mm, not part of a longer number and not a dd/mm/yyyy date.
        if bytes[i] == b'/'
            && i >= 2
            && digit(i - 1)
            && digit(i - 2)
            && !(i >= 3 && digit(i - 3))
            && digit(i + 1)
            && digit(i + 2)
            && !digit(i + 3)
            && bytes.get(i + 3) != Some(&b'/')
        {
            let day: u32 = description[i - 2..i].parse().ok()?;
            let month: u32 = description[i + 1..i + 3].parse().ok()?;
            found = Some((day, month));
        }
    }
    let (day, month) = found?;
    let this_year = NaiveDate::from_ymd_opt(posted.year(), month, day)?;
    if this_year > posted + chrono::Duration::days(1) {
        NaiveDate::from_ymd_opt(posted.year() - 1, month, day)
    } else {
        Some(this_year)
    }
}

/// A package size: its total `amount` in `g` or `ml`, and how many units it
/// holds (6 for "6x0,33L", whose amount is 1980 ml).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Package {
    pub amount: f64,
    /// `g` or `ml`.
    pub unit: &'static str,
    pub count: u32,
}

/// Units a size may be printed in: (word, base unit, factor).
const SIZE_UNITS: &[(&str, &str, f64)] = &[
    ("kg", "g", 1000.0),
    ("g", "g", 1.0),
    ("gr", "g", 1.0),
    ("l", "ml", 1000.0),
    ("lt", "ml", 1000.0),
    ("ml", "ml", 1.0),
    ("cl", "ml", 10.0),
    ("dl", "ml", 100.0),
];

/// The units a line can be weighed or measured in (`ParsedItem::unit`), in
/// the base unit with their factor.
fn measured(unit: &str) -> Option<(&'static str, f64)> {
    match unit {
        "kg" => Some(("g", 1000.0)),
        "g" => Some(("g", 1.0)),
        "l" => Some(("ml", 1000.0)),
        "ml" => Some(("ml", 1.0)),
        _ => None,
    }
}

fn rounded(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// A number at the start of [s] (`0,33`, `160`, `1.5`), with how many bytes
/// it takes.
fn number(s: &str) -> Option<(f64, usize)> {
    let bytes = s.as_bytes();
    let mut end = 0;
    let mut sep = false;
    while end < bytes.len() {
        let c = bytes[end];
        if c.is_ascii_digit() {
            end += 1;
        } else if (c == b',' || c == b'.')
            && !sep
            && end > 0
            && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)
        {
            sep = true;
            end += 1;
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    s[..end].replace(',', ".").parse().ok().map(|n| (n, end))
}

fn skip_spaces(s: &str) -> usize {
    s.len() - s.trim_start_matches(' ').len()
}

/// A size starting at [s]: "160G", "1 kg", "6x0,33L", "4 X 125 g". Returns
/// the package and how many bytes it takes.
fn size_at(s: &str) -> Option<(Package, usize)> {
    let (first, mut at) = number(s)?;
    let (count, each) = {
        let rest = &s[at..];
        let gap = skip_spaces(rest);
        let mark = rest[gap..].chars().next();
        match mark {
            Some('x' | 'X' | '×' | '*') => {
                let after = gap + mark.map_or(0, char::len_utf8);
                let gap2 = after + skip_spaces(&rest[after..]);
                match number(&rest[gap2..]) {
                    Some((size, len)) if first.fract() == 0.0 && (2.0..=100.0).contains(&first) => {
                        at += gap2 + len;
                        (first as u32, size)
                    }
                    _ => (1, first),
                }
            }
            _ => (1, first),
        }
    };
    let rest = &s[at..];
    let gap = skip_spaces(rest);
    let word: String = rest[gap..]
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_lowercase();
    let (_, unit, factor) = SIZE_UNITS.iter().find(|(w, _, _)| *w == word)?;
    let amount = rounded(each * factor * f64::from(count));
    (amount > 0.0).then_some((
        Package {
            amount,
            unit,
            count,
        },
        at + gap + word.len(),
    ))
}

impl Package {
    /// The first size printed in [text] ("DORITOS PAPRIKA 160G"), with the
    /// words it was printed as; none in "LOOK LIMONADE ZERO 1" (no unit).
    pub fn find(text: &str) -> Option<(Package, String)> {
        let mut start = 0;
        while start < text.len() {
            let before = text[..start].chars().next_back();
            let boundary = before.is_none_or(|c| !c.is_alphanumeric() && c != ',' && c != '.');
            if boundary
                && text[start..].starts_with(|c: char| c.is_ascii_digit())
                && let Some((p, len)) = size_at(&text[start..])
            {
                return Some((p, text[start..start + len].to_string()));
            }
            start += text[start..].chars().next().map_or(1, char::len_utf8);
        }
        None
    }

    /// [text] read as a package and nothing else: "1 kg", "6x0,33L".
    pub fn parse(text: &str) -> Option<Package> {
        let text = text.trim();
        size_at(text)
            .filter(|(_, len)| *len == text.len())
            .map(|(p, _)| p)
    }

    /// Whether the two are the same size.
    pub fn same(&self, other: &Package) -> bool {
        self.unit == other.unit
            && self.count == other.count
            && (self.amount - other.amount).abs() < 0.001
    }
}

/// As [Package::parse] reads it back: "160 g", "1.5 l", "6 x 330 ml".
impl std::fmt::Display for Package {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let each = self.amount / f64::from(self.count.max(1));
        let (n, unit) = if each >= 1000.0 {
            (each / 1000.0, if self.unit == "g" { "kg" } else { "l" })
        } else {
            (each, self.unit)
        };
        let n = rounded(n);
        if self.count > 1 {
            write!(f, "{} x {n} {unit}", self.count)
        } else {
            write!(f, "{n} {unit}")
        }
    }
}

/// The package of a receipt line, from what the reading says ([package] as
/// printed, else a size in its [name]), or none. A line weighed or measured
/// ([unit] kg, g, l or ml) is sold by weight, so a size equal to what was
/// sold is that weight, not a package, unless the name prints that size and
/// the line costs its unit price: "CARSKA MJE.S-BUDGET 1 kg", 1 kg at 2.99 a
/// kg for 2.99, is a 1 kg package. The second value says whether the line is
/// such a package read as weighed.
pub fn line_package(
    name: &str,
    package: Option<&str>,
    quantity: Option<f64>,
    unit: Option<&str>,
    unit_price: Option<f64>,
    price: f64,
) -> (Option<Package>, bool) {
    let in_name = Package::find(name).map(|(p, _)| p);
    let found = package.and_then(Package::parse).or(in_name);
    let Some(found) = found else {
        return (None, false);
    };
    let Some((base, factor)) = unit.and_then(measured) else {
        return (Some(found), false);
    };
    let sold = Package {
        amount: rounded(quantity.unwrap_or(1.0) * factor),
        unit: base,
        count: 1,
    };
    if !found.same(&sold) {
        return (Some(found), false);
    }
    let costs_its_unit_price =
        unit_price.is_none_or(|u| (u * quantity.unwrap_or(1.0) - price).abs() < 0.005);
    let printed = in_name.is_some_and(|p| p.same(&sold));
    if printed && costs_its_unit_price {
        (Some(found), true)
    } else {
        (None, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(y: i32, m: u32, d: u32) -> i64 {
        day_start_ms(NaiveDate::from_ymd_opt(y, m, d).unwrap())
    }

    #[test]
    fn a_receipts_legal_name_comes_down_to_the_shop() {
        assert_eq!(normalize("LIDL HRVATSKA d.o.o. k.d."), "lidl hrvatska");
        assert_eq!(normalize("KONZUM plus d.o.o."), "konzum plus");
        assert_eq!(normalize("Carrefour Market SAS"), "carrefour market");
        assert_eq!(normalize("ČALDA"), "calda");
    }

    #[test]
    fn a_card_payment_comes_down_to_the_merchant() {
        assert_eq!(
            normalize("Paiement par carte X6510 SPAR ZAGREB 30/07 - Spar"),
            "spar zagreb spar"
        );
        assert_eq!(
            normalize("Paiement par carte X6510 LIDL HRVATSKA 0196 Z 01/08 - Lidl"),
            "lidl hrvatska z lidl"
        );
        assert_eq!(normalize("Lidl"), "lidl");
    }

    #[test]
    fn overlap_is_the_share_of_the_first_in_the_second() {
        let a = tokens("Lidl");
        let b = tokens("LIDL HRVATSKA d.o.o.");
        assert_eq!(overlap(&a, &b), 1.0);
        assert_eq!(overlap(&b, &a), 0.5);
    }

    #[test]
    fn tax_numbers_compare_on_their_characters() {
        assert_eq!(tax_key("hr 660-899"), "HR660899");
        assert_eq!(tax_digits("HR66089976432"), "66089976432");
        assert_eq!(tax_digits("66089976432"), "66089976432");
    }

    #[test]
    fn titles() {
        assert_eq!(title("lidl hrvatska"), "Lidl Hrvatska");
    }

    #[test]
    fn the_purchase_day_is_read_from_the_description() {
        let d = purchase_day(
            "Paiement par carte X6510 SPAR ZAGREB 30/07 - Spar",
            ms(2026, 8, 3),
        );
        assert_eq!(d, NaiveDate::from_ymd_opt(2026, 7, 30));
        // Bought before New Year, posted after.
        let d = purchase_day("Paiement par carte X6510 SHOP 30/12", ms(2027, 1, 2));
        assert_eq!(d, NaiveDate::from_ymd_opt(2026, 12, 30));
        // No dd/mm, a full date, or a longer number: no purchase day.
        assert_eq!(purchase_day("Lidl", ms(2026, 8, 3)), None);
        assert_eq!(purchase_day("Facture 12/07/2026", ms(2026, 8, 3)), None);
        assert_eq!(purchase_day("ref 123/456", ms(2026, 8, 3)), None);
    }

    fn pkg(amount: f64, unit: &'static str, count: u32) -> Package {
        Package {
            amount,
            unit,
            count,
        }
    }

    #[test]
    fn a_size_is_found_in_a_printed_name() {
        let found = |s: &str| Package::find(s);
        assert_eq!(
            found("DORITOS PAPRIKA 160G"),
            Some((pkg(160.0, "g", 1), "160G".into()))
        );
        assert_eq!(
            found("CARSKA MJE.S-BUDGET 1 kg"),
            Some((pkg(1000.0, "g", 1), "1 kg".into()))
        );
        assert_eq!(found("LOOK LIMONADE ZERO 1"), None, "cut off: no unit");
        assert_eq!(
            found("PIVO 6x0,33L"),
            Some((pkg(1980.0, "ml", 6), "6x0,33L".into()))
        );
        assert_eq!(
            found("JOGURT 4 X 125 g"),
            Some((pkg(500.0, "g", 4), "4 X 125 g".into()))
        );
        assert_eq!(
            found("MLIJEKO 2,8% 1L"),
            Some((pkg(1000.0, "ml", 1), "1L".into())),
            "a percentage is no size"
        );
        assert_eq!(
            found("CREME 20CL"),
            Some((pkg(200.0, "ml", 1), "20CL".into()))
        );
        assert_eq!(found("PRSA PILEĆA K PLU"), None);
        assert_eq!(found("B12 TABLETE"), None, "part of a word");
        assert_eq!(found("GLASS 0G"), None);
    }

    #[test]
    fn a_package_reads_back_as_it_is_shown() {
        for (text, p, shown) in [
            ("1 kg", pkg(1000.0, "g", 1), "1 kg"),
            ("160G", pkg(160.0, "g", 1), "160 g"),
            ("1,5 l", pkg(1500.0, "ml", 1), "1.5 l"),
            ("6x0,33L", pkg(1980.0, "ml", 6), "6 x 330 ml"),
        ] {
            assert_eq!(Package::parse(text), Some(p), "{text}");
            assert_eq!(p.to_string(), shown);
            assert_eq!(Package::parse(shown), Some(p), "{shown}");
        }
        assert_eq!(Package::parse("1 kg of flour"), None);
        assert_eq!(Package::parse("big"), None);
    }

    #[test]
    fn a_weighed_line_has_no_package_unless_it_is_one() {
        // 1 kg at its kilo price, the size printed in the name: a package.
        assert_eq!(
            line_package(
                "CARSKA MJE.S-BUDGET 1 kg",
                None,
                Some(1.0),
                Some("kg"),
                Some(2.99),
                2.99
            ),
            (Some(pkg(1000.0, "g", 1)), true)
        );
        // Weighed: the weight sold is not a package, even when the model says so.
        assert_eq!(
            line_package(
                "PRSA PILEĆA K PLU",
                Some("0.709 kg"),
                Some(0.709),
                Some("kg"),
                Some(7.39),
                5.24
            ),
            (None, false)
        );
        // Exactly 1 kg weighed with no size in the name stays weighed.
        assert_eq!(
            line_package(
                "BANANE",
                Some("1 kg"),
                Some(1.0),
                Some("kg"),
                Some(1.29),
                1.29
            ),
            (None, false)
        );
        // Counted lines take the package given, else the name's.
        assert_eq!(
            line_package(
                "DORITOS PAPRIKA 160G",
                None,
                Some(2.0),
                Some("pcs"),
                Some(1.99),
                3.98
            ),
            (Some(pkg(160.0, "g", 1)), false)
        );
        assert_eq!(
            line_package("PIVO", Some("6x0,33L"), None, None, None, 6.0),
            (Some(pkg(1980.0, "ml", 6)), false)
        );
        assert_eq!(
            line_package("LOOK LIMONADE ZERO 1", None, None, None, None, 1.0),
            (None, false)
        );
    }
}
