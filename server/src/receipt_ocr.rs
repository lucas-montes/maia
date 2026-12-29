//! What the vision model reads off a receipt (schema v2).
//!
//! A receipt is read for everything it prints: who issued it (legal name,
//! brand, tax number, address), how it was paid (method, card digits), the
//! totals and VAT, and every line with its quantity, unit, discount and kind.
//! Matching (`crate::matching`) needs all of it: the tax number tells two
//! Lidls apart, the card digits pick the bank line, the weight prices a
//! weighed product.
//!
//! Only `merchant`, `date`, `total`, `currency` and the line `name`, `price`
//! and `currency` are required, as in v1, so a v1 reading still deserialises.
//! Everything else is nullable, because a receipt may not print it, and every
//! list defaults to empty.
//!
//! The JSON keys are the Rust field names (snake_case). The schema is written
//! by hand rather than derived: Gemini's `responseSchema` wants `nullable`
//! and `enum`, which the derive macro does not emit.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ParsedReceipt {
    // --- who issued it
    pub merchant: String,
    #[serde(default)]
    pub brand: Option<String>,
    #[serde(default)]
    pub tax_id: Option<String>,
    #[serde(default)]
    pub tax_id_kind: Option<String>,
    #[serde(default)]
    pub vat_number: Option<String>,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub city: Option<String>,
    #[serde(default)]
    pub postcode: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub website: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,

    // --- the sale
    pub date: String,
    #[serde(default)]
    pub receipt_number: Option<String>,
    #[serde(default)]
    pub payment_method: Option<String>,
    #[serde(default)]
    pub card_last4: Option<String>,
    #[serde(default)]
    pub subtotal: Option<f64>,
    pub total: f64,
    pub currency: String,
    #[serde(default)]
    pub vat: Vec<ParsedVat>,
    #[serde(default)]
    pub discounts: Vec<ParsedDiscount>,
    #[serde(default)]
    pub loyalty: Option<String>,

    // --- the lines
    #[serde(default)]
    pub items: Vec<ParsedItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ParsedItem {
    pub name: String,
    #[serde(default)]
    pub quantity: Option<f64>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub unit_price: Option<f64>,
    /// The package size as printed ("160G", "1 kg", "6x0,33L"), apart from
    /// the quantity sold; none for a weighed line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// The line total paid, after the line's own discount.
    pub price: f64,
    /// The line's own discount, as a positive amount taken off.
    #[serde(default)]
    pub discount: Option<f64>,
    #[serde(default)]
    pub vat_rate: Option<f64>,
    /// The letter the receipt prints for the line's VAT rate (A, B, C…).
    #[serde(default)]
    pub vat_code: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
    /// `product`, `deposit`, `bag`, `fee` or `other`. Absent reads as product.
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub currency: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ParsedVat {
    /// The letter the receipt prints for this rate (A, B, C…).
    #[serde(default)]
    pub code: Option<String>,
    pub rate: f64,
    #[serde(default)]
    pub base: Option<f64>,
    pub amount: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ParsedDiscount {
    pub description: String,
    pub amount: f64,
}

pub const ITEM_KINDS: [&str; 5] = ["product", "deposit", "bag", "fee", "other"];
pub const UNITS: [&str; 6] = ["pcs", "kg", "g", "l", "ml", "m"];
pub const PAYMENT_METHODS: [&str; 3] = ["card", "cash", "other"];
pub const TAX_ID_KINDS: [&str; 5] = ["oib", "siret", "siren", "vat", "other"];

impl ParsedItem {
    /// The kind, with an absent or unknown one read as a product.
    pub fn kind(&self) -> &str {
        match self.kind.as_deref() {
            Some(k) if ITEM_KINDS.contains(&k) => k,
            _ => "product",
        }
    }
}

fn text(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

fn opt_text(description: &str) -> Value {
    json!({ "type": "string", "nullable": true, "description": description })
}

fn opt_number(description: &str) -> Value {
    json!({ "type": "number", "nullable": true, "description": description })
}

fn opt_enum(values: &[&str], description: &str) -> Value {
    json!({ "type": "string", "format": "enum", "enum": values, "nullable": true, "description": description })
}

fn object(properties: &[(&str, Value)], required: &[&str]) -> Value {
    let mut props = serde_json::Map::new();
    for (k, v) in properties {
        props.insert((*k).to_string(), v.clone());
    }
    let order: Vec<&str> = properties.iter().map(|(k, _)| *k).collect();
    json!({ "type": "object", "properties": props, "required": required, "propertyOrdering": order })
}

/// What a vision model is told beside the receipt's picture. The schema's
/// descriptions say what each field is; this says how to fill them.
pub const RECEIPT_INSTRUCTION: &str = "\
You read a photo of a shop receipt and fill in the JSON schema.

Rules:
1. Copy names, numbers and codes exactly as printed. Do not translate, guess or complete anything.
2. A field the receipt does not print is null (a list is empty). Write null itself, never text such as \
\"null\", \"[null]\", \"N/A\" or \"not found\". Never put one field's text in another field: \
the street address is not a website, a VAT rate line such as \"A 5,50%\" is not a VAT number, \
a payment line such as \"CB SANS CONTACT\" is not a tax number, a total is not a tax number.
3. date: copy the date and time exactly as printed, in the printed order, e.g. \"18.09.2026 14:03\" or \"09/08/26 10:55:09\". \
Do not reorder or convert it. The time may be printed on another line than the date: join them.
4. Amounts are numbers with a dot for decimals: 12,50 is 12.5. Discounts are positive amounts.
5. Read the whole receipt, top to bottom, before you answer: the shop's details are usually at the top and the bottom, \
the lines in the middle, then the total, the payment and the VAT summary.
6. merchant is the legal name of the company (it often ends in d.o.o., k.d., SAS, SA, GmbH); brand is the shop's name on the sign. \
When a receipt prints the company's head office and the shop's own address, address, postcode and city are the shop's.
7. Tax numbers by their label: OIB (Croatia, 11 digits) and SIRET (14 digits) or SIREN (9 digits) go in tax_id with tax_id_kind; \
vat_number only when printed with its two-letter country prefix, e.g. HR66089976432 or FR12345678901. \
A SIRET is never a VAT number.
8. receipt_number by its label, e.g. Br.rač., Račun br., N° ticket, Ticket, Beleg-Nr., Bon. \
payment_method: card for a card payment (Kartica, CB, Carte, Visa, Mastercard, Maestro, EC); \
cash for cash (Gotovina, Espèces, Bar); a payment line with 0,00 does not count.
9. items: every line bought, in printed order, with the amount printed on its own line as price. \
A line with no amount of its own (a promotion, a coupon notice, a count of articles) is not an item. \
The total, subtotal, payment, change, VAT summary and loyalty lines are not items.
10. A line's detail may be printed on the next line, or the line before, with no VAT letter: \
\"0,522 kg x 7,39 EUR/kg\" is quantity 0.522, unit kg, unit_price 7.39 of the product beside it, whose price stays \
the amount printed on its line (3,86); \"3 x 0,19\" or \"0,19x 3\" is quantity 3, unit pcs, unit_price 0.19. \
Never put the unit price in price. \
A size printed in the name (DORITOS 160G, MLIJEKO 1L, PIVO 6x0,33L) is the package, not the quantity: \
copy it into package and leave quantity and unit for how many were bought; \
\"CARSKA 1 kg\" at its price is one 1 kg package, quantity 1, unit pcs. A weighed line has no package.
11. A discount printed under a line (POPUST, Remise, Rabatt, Akcija, a negative amount) belongs to that line: \
put it in that line's discount and the amount paid after it in price; it is not an item of its own. \
A discount on the whole receipt goes in discounts.
12. Receipts print a letter or number for each VAT rate (A, B, C or 1, 2) beside the lines and in the VAT summary: \
put it in vat_code on each line and in code on each VAT row.
13. vat: one row per rate of the VAT summary (PDV, TVA, MwSt, USt, IVA), e.g. \"A 5,0 % 12,19 0,61 12,80\" is \
code A, rate 5, base 12.19 (Osnovica, HT, Netto), amount 0.61 (the tax itself, not the gross 12.80). \
Skip the summary's total row.
14. Check before you answer: the items' prices, less the discounts, add up to the total, and the VAT rows' base plus \
amount add up to the total too. When they do not, look again for a missed or misread line or digit.";

impl ai::StructuredOutput for ParsedReceipt {
    fn instruction() -> &'static str {
        RECEIPT_INSTRUCTION
    }

    fn to_schema() -> Value {
        let item = object(
            &[
                ("name", text("Product name exactly as printed")),
                (
                    "quantity",
                    opt_number(
                        "How many pieces, or the weight or volume of a weighed line (1.234 for 1,234 kg); null if not printed",
                    ),
                ),
                (
                    "unit",
                    opt_enum(
                        &UNITS,
                        "Unit of the quantity: pcs for pieces, kg/g for weight, l/ml for volume",
                    ),
                ),
                (
                    "unit_price",
                    opt_number("Price of one piece or one kg, as printed; null if not printed"),
                ),
                (
                    "package",
                    opt_text(
                        "The package size as printed in the name or beside it, e.g. 160G, 1 kg, 1L, 6x0,33L; null if none is printed or the line is weighed",
                    ),
                ),
                (
                    "price",
                    json!({"type": "number", "description": "Total paid for this line, after this line's own discount"}),
                ),
                (
                    "discount",
                    opt_number(
                        "This line's own discount, as a positive amount taken off; null if none",
                    ),
                ),
                (
                    "vat_rate",
                    opt_number("VAT rate of this line in percent, e.g. 25 or 5.5"),
                ),
                (
                    "vat_code",
                    opt_text(
                        "The letter or number printed beside the line for its VAT rate, e.g. A or C; null if none",
                    ),
                ),
                (
                    "code",
                    opt_text("Article code or barcode printed on the line; null if none"),
                ),
                (
                    "kind",
                    opt_enum(
                        &ITEM_KINDS,
                        "product for goods; deposit for bottle deposits (povratna naknada, consigne); bag for shopping bags; fee for service fees; other for anything else",
                    ),
                ),
                (
                    "currency",
                    text("ISO 4217 currency code of the line price, e.g. EUR"),
                ),
            ],
            &["name", "price", "currency"],
        );
        let vat = object(
            &[
                (
                    "code",
                    opt_text(
                        "The letter or number the receipt uses for this rate, e.g. A; null if none",
                    ),
                ),
                (
                    "rate",
                    json!({"type": "number", "description": "VAT rate in percent, e.g. 25 or 5.5"}),
                ),
                (
                    "base",
                    opt_number("Amount before VAT the rate applies to (Osnovica, HT, Netto)"),
                ),
                (
                    "amount",
                    json!({"type": "number", "description": "The VAT itself at this rate (PDV, TVA, MwSt), not the amount with VAT"}),
                ),
            ],
            &["rate", "amount"],
        );
        let discount = object(
            &[
                ("description", text("What the discount was for, as printed")),
                (
                    "amount",
                    json!({"type": "number", "description": "Amount deducted, positive"}),
                ),
            ],
            &["description", "amount"],
        );
        let mut schema = object(
            &[
                (
                    "merchant",
                    text(
                        "Legal name of the company that issued the receipt, as printed (e.g. LIDL HRVATSKA d.o.o. k.d., ITM ALIMENTAIRE SAS)",
                    ),
                ),
                (
                    "brand",
                    opt_text(
                        "The shop's brand or chain name on the sign (e.g. Lidl, Konzum, Intermarché)",
                    ),
                ),
                (
                    "tax_id",
                    opt_text(
                        "The company's national tax number, digits only as printed after its label: OIB (11 digits) in Croatia, SIRET (14 digits) or SIREN (9 digits) in France. Never a total, a payment line or a VAT rate; null if not printed",
                    ),
                ),
                (
                    "tax_id_kind",
                    opt_enum(
                        &TAX_ID_KINDS,
                        "Which kind of number tax_id is, from its label",
                    ),
                ),
                (
                    "vat_number",
                    opt_text(
                        "EU VAT number: two-letter country prefix and digits, e.g. HR12345678901 or FR12345678901. Never a VAT rate line such as A 5,50%; null if not printed",
                    ),
                ),
                (
                    "address",
                    opt_text("Street and number of the shop, e.g. 9 AVENUE DU QUESNOY"),
                ),
                ("city", opt_text("City of the shop")),
                (
                    "postcode",
                    opt_text("Postal code of the shop, e.g. 50300 or 10000"),
                ),
                (
                    "country",
                    opt_text("ISO 3166-1 alpha-2 country code of the shop, e.g. HR, FR"),
                ),
                ("branch", opt_text("Shop or branch number, if printed")),
                (
                    "website",
                    opt_text(
                        "Web address printed on the receipt, e.g. www.lidl.hr. Never the street address; null if none is printed",
                    ),
                ),
                ("phone", opt_text("The shop's phone number, if printed")),
                (
                    "date",
                    json!({"type": "string", "description": "Date and time of the purchase exactly as printed, in the printed order, e.g. 18.09.2026 14:03 or 09/08/26 10:55:09. Do not convert it"}),
                ),
                (
                    "receipt_number",
                    opt_text("Receipt or invoice number by its label (Br.rač., N° ticket, Bon)"),
                ),
                (
                    "payment_method",
                    opt_enum(
                        &PAYMENT_METHODS,
                        "How it was paid: card (Kartica, CB, Visa…), cash (Gotovina, Espèces…), other",
                    ),
                ),
                (
                    "card_last4",
                    opt_text(
                        "Last four digits of the payment card, if printed (e.g. from ************6510)",
                    ),
                ),
                (
                    "subtotal",
                    opt_number("Total before receipt-wide discounts, if printed"),
                ),
                (
                    "total",
                    json!({"type": "number", "description": "Total amount paid"}),
                ),
                (
                    "currency",
                    text("ISO 4217 currency code of the total, e.g. EUR"),
                ),
                (
                    "vat",
                    json!({"type": "array", "items": vat, "description": "The VAT summary, one row per rate"}),
                ),
                (
                    "discounts",
                    json!({"type": "array", "items": discount, "description": "Discounts applied to the whole receipt (not to one line)"}),
                ),
                (
                    "loyalty",
                    opt_text("Loyalty card number or points line, if printed"),
                ),
                (
                    "items",
                    json!({"type": "array", "items": item, "description": "Every line of the receipt, in order"}),
                ),
            ],
            &["merchant", "date", "total", "currency", "items"],
        );
        schema["description"] = json!("Everything printed on a shop receipt");
        schema
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ai::StructuredOutput;

    #[test]
    fn the_schema_requires_the_v1_core_and_makes_the_rest_nullable() {
        let schema = ParsedReceipt::to_schema();
        assert_eq!(schema["type"], "object");
        assert_eq!(
            schema["required"],
            json!(["merchant", "date", "total", "currency", "items"])
        );
        let props = &schema["properties"];
        assert_eq!(props["tax_id"]["nullable"], true);
        assert!(
            props["date"].get("format").is_none(),
            "the date is read as printed"
        );
        assert!(props["vat"]["items"]["properties"].get("code").is_some());
        assert!(
            props["items"]["items"]["properties"]
                .get("vat_code")
                .is_some()
        );
        assert!(ParsedReceipt::instruction().contains("as printed"));
        assert_eq!(props["payment_method"]["enum"], json!(PAYMENT_METHODS));
        let item = &props["items"]["items"];
        assert_eq!(item["required"], json!(["name", "price", "currency"]));
        assert_eq!(item["properties"]["kind"]["enum"], json!(ITEM_KINDS));
        assert_eq!(item["properties"]["quantity"]["nullable"], true);
        // The order the model writes in is the order a receipt is read in.
        assert_eq!(schema["propertyOrdering"][0], "merchant");
        assert!(props.get("store").is_none() && props.get("products").is_none());
    }

    #[test]
    fn a_v1_reading_still_reads() {
        let raw = r#"{
            "merchant": "Carrefour", "date": "2026-08-15 14:30:00", "total": 42.75, "currency": "EUR",
            "items": [{"name": "Milk", "price": 1.2, "currency": "EUR"}],
            "discounts": [{"description": "loyalty", "amount": 2.0}]
        }"#;
        let parsed: ParsedReceipt = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.items[0].kind(), "product");
        assert_eq!(parsed.items[0].quantity, None);
        assert!(parsed.vat.is_empty());
    }

    #[test]
    fn a_full_croatian_receipt_round_trips() {
        let raw = r#"{
            "merchant": "LIDL HRVATSKA d.o.o. k.d.", "brand": "Lidl", "tax_id": "66089976432",
            "tax_id_kind": "oib", "vat_number": null, "address": "Ulica grada Vukovara 1",
            "city": "Zagreb", "postcode": "10000", "country": "HR", "branch": "0196", "website": "www.lidl.hr",
            "date": "2026-08-01T18:02:00", "receipt_number": "1234/0196/3", "payment_method": "card",
            "card_last4": "6510", "subtotal": 24.19, "total": 23.69, "currency": "EUR",
            "vat": [{"rate": 25, "base": 18.95, "amount": 4.74}],
            "discounts": [{"description": "Lidl Plus", "amount": 0.5}], "loyalty": "Lidl Plus",
            "items": [
                {"name": "BANANE", "quantity": 1.234, "unit": "kg", "unit_price": 1.29, "price": 1.59,
                 "discount": null, "vat_rate": 13, "code": null, "kind": "product", "currency": "EUR"},
                {"name": "POVRATNA NAKNADA", "quantity": 2, "unit": "pcs", "unit_price": 0.07, "price": 0.14,
                 "kind": "deposit", "currency": "EUR"}
            ]
        }"#;
        let parsed: ParsedReceipt = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.card_last4.as_deref(), Some("6510"));
        assert_eq!(parsed.items[1].kind(), "deposit");
        let again: ParsedReceipt =
            serde_json::from_value(serde_json::to_value(&parsed).unwrap()).unwrap();
        assert_eq!(again, parsed);
    }
}
