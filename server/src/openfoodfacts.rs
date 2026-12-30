use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IngredientDraft {
    pub name: String,
    pub brand: Option<String>,
    pub barcode: String,
    #[serde(rename = "caloriesPer100g")]
    pub calories_per100g: f64,
    #[serde(rename = "proteinPer100g")]
    pub protein_per100g: f64,
    #[serde(rename = "carbsPer100g")]
    pub carbs_per100g: f64,
    #[serde(rename = "fatPer100g")]
    pub fat_per100g: f64,
    #[serde(rename = "sodiumPer100g")]
    pub sodium_per100g: Option<f64>,
    #[serde(rename = "fiberPer100g")]
    pub fiber_per100g: Option<f64>,
    #[serde(rename = "sugarPer100g")]
    pub sugar_per100g: Option<f64>,
}

pub fn openfood_url(barcode: &str) -> String {
    format!("https://world.openfoodfacts.org/product/{barcode}")
}

pub fn valid_barcode(barcode: &str) -> bool {
    !barcode.is_empty()
        && barcode.len() <= 14
        && barcode.bytes().all(|b| b.is_ascii_digit())
        && (8..=14).contains(&barcode.len())
}

#[derive(Debug, Deserialize)]
struct OffResponse {
    status: i64,
    product: Option<OffProduct>,
}

#[derive(Debug, Deserialize)]
struct OffProduct {
    #[serde(default)]
    product_name: Option<String>,
    #[serde(default)]
    brands: Option<String>,
    #[serde(default)]
    nutriments: Option<OffNutriments>,
}

#[derive(Debug, Deserialize)]
struct OffNutriments {
    #[serde(default, deserialize_with = "de_opt_f64")]
    #[serde(rename = "energy-kcal_100g")]
    energy_kcal_100g: Option<f64>,
    #[serde(default, deserialize_with = "de_opt_f64")]
    proteins_100g: Option<f64>,
    #[serde(default, deserialize_with = "de_opt_f64")]
    carbohydrates_100g: Option<f64>,
    #[serde(default, deserialize_with = "de_opt_f64")]
    fat_100g: Option<f64>,
    #[serde(default, deserialize_with = "de_opt_f64")]
    salt_100g: Option<f64>,
    #[serde(default, deserialize_with = "de_opt_f64")]
    fiber_100g: Option<f64>,
    #[serde(default, deserialize_with = "de_opt_f64")]
    sugars_100g: Option<f64>,
}

fn de_opt_f64<'de, D>(d: D) -> Result<Option<f64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::{self, Visitor};
    struct V;
    impl<'de> Visitor<'de> for V {
        type Value = Option<f64>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("number or numeric string")
        }
        fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_some<D2: serde::Deserializer<'de>>(self, d: D2) -> Result<Self::Value, D2::Error> {
            d.deserialize_any(V)
        }
        fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
            Ok(Some(v))
        }
        fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
            Ok(Some(v as f64))
        }
        fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
            Ok(Some(v as f64))
        }
        fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
            v.trim()
                .parse::<f64>()
                .map(Some)
                .map_err(|_| E::custom(format!("invalid number: {v}")))
        }
        fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
            self.visit_str(&v)
        }
    }
    d.deserialize_option(V)
}

pub fn draft_from_off(barcode: &str, body: &serde_json::Value) -> Option<IngredientDraft> {
    let resp: OffResponse = serde_json::from_value(body.clone()).ok()?;
    if resp.status != 1 {
        return None;
    }
    let p = resp.product?;
    let name = p.product_name.filter(|s| !s.trim().is_empty())?;
    let nutr = p.nutriments.unwrap_or(OffNutriments {
        energy_kcal_100g: None,
        proteins_100g: None,
        carbohydrates_100g: None,
        fat_100g: None,
        salt_100g: None,
        fiber_100g: None,
        sugars_100g: None,
    });
    // Pass the salt_100g figure straight through, unconverted: it's the
    // number printed on the nutrition table (per 100g, grams), and that raw
    // value is what should land in the ingredient — no g/mg or salt/sodium
    // factor applied.
    let sodium_raw = nutr.salt_100g;
    Some(IngredientDraft {
        name: name.trim().to_string(),
        brand: p
            .brands
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        barcode: barcode.to_string(),
        calories_per100g: nutr.energy_kcal_100g.unwrap_or(0.0),
        protein_per100g: nutr.proteins_100g.unwrap_or(0.0),
        carbs_per100g: nutr.carbohydrates_100g.unwrap_or(0.0),
        fat_per100g: nutr.fat_100g.unwrap_or(0.0),
        sodium_per100g: sodium_raw,
        fiber_per100g: nutr.fiber_100g,
        sugar_per100g: nutr.sugars_100g,
    })
}

pub async fn fetch_product(barcode: &str) -> anyhow::Result<Option<IngredientDraft>> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .user_agent("MaiaFitFat/1.0")
        .build()?;
    let url = format!("https://world.openfoodfacts.org/api/v2/product/{barcode}.json");
    let resp = client.get(&url).send().await?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let body: serde_json::Value = resp.json().await?;
    Ok(draft_from_off(barcode, &body))
}

// ── Search by name (`lookup_openfoodfacts`, `matching::off_lookup`) ──────

/// `app_settings` key: `off` turns the search by name off.
pub const LOOKUP_KEY: &str = "openfoodfacts_lookup";

/// How long a search's answer is used before it is asked again.
pub const CACHE_DAYS: i64 = 30;
const DAY_MS: i64 = 24 * 3600 * 1000;

/// Whether products may be searched for by name (on unless turned off).
pub fn lookup_enabled(conn: &rusqlite::Connection) -> rusqlite::Result<bool> {
    use rusqlite::OptionalExtension;
    Ok(conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            [LOOKUP_KEY],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .is_none_or(|v| v != "off"))
}

pub fn set_lookup_enabled(conn: &rusqlite::Connection, on: bool) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        rusqlite::params![LOOKUP_KEY, if on { "on" } else { "off" }],
    )?;
    Ok(())
}

/// One product a search found.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub barcode: String,
    pub name: String,
    /// The first of its brands.
    pub brand: Option<String>,
    /// As Open Food Facts writes it: `500 g`, `6 x 330 ml`.
    pub quantity: Option<String>,
    /// Its nutrition, when it has some.
    pub draft: Option<IngredientDraft>,
}

/// The products of a search answer (`/cgi/search.pl?json=1`) that have a
/// barcode and a name.
pub fn hits(body: &serde_json::Value) -> Vec<Hit> {
    let text = |p: &serde_json::Value, k: &str| {
        p.get(k)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    body.get("products")
        .and_then(serde_json::Value::as_array)
        .map(|products| {
            products
                .iter()
                .filter_map(|p| {
                    let barcode = text(p, "code").filter(|c| valid_barcode(c))?;
                    let name = text(p, "product_name")?;
                    let draft = p
                        .get("nutriments")
                        .and_then(|n| n.get("energy-kcal_100g"))
                        .and_then(|_| {
                            draft_from_off(
                                &barcode,
                                &serde_json::json!({ "status": 1, "product": p }),
                            )
                        });
                    Some(Hit {
                        brand: text(p, "brands").and_then(|b| {
                            b.split(',')
                                .map(str::trim)
                                .find(|s| !s.is_empty())
                                .map(str::to_string)
                        }),
                        quantity: text(p, "quantity"),
                        barcode,
                        name,
                        draft,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A name's words, without sizes and counts (`350g`, `6x`).
fn words(text: &str) -> Vec<String> {
    let mut out = crate::matching::text::tokens(text);
    out.retain(|w| !w.starts_with(|c: char| c.is_ascii_digit()));
    out
}

/// The words searched for: the brand, then the name.
pub fn query(brand: Option<&str>, name: &str) -> String {
    let mut words = brand.map(self::words).unwrap_or_default();
    for w in self::words(name) {
        if !words.contains(&w) {
            words.push(w);
        }
    }
    words.join(" ")
}

/// The hits that are the product: every word of [name] in the hit's name
/// (or its name and brand), and, when [brand] is known, every word of it
/// in the hit's brand. One per barcode.
pub fn close<'a>(hits: &'a [Hit], brand: Option<&str>, name: &str) -> Vec<&'a Hit> {
    use crate::matching::text::{overlap, tokens};
    let brand_words = brand.map(words).unwrap_or_default();
    let mut name_words = words(name);
    name_words.retain(|w| !brand_words.contains(w));
    if name_words.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<&Hit> = Vec::new();
    for hit in hits {
        let hit_brand = hit.brand.as_deref().map(tokens).unwrap_or_default();
        let mut hit_words = tokens(&hit.name);
        hit_words.extend(hit_brand.iter().cloned());
        let brand_ok = brand_words.is_empty() || overlap(&brand_words, &hit_brand) == 1.0;
        if brand_ok
            && overlap(&name_words, &hit_words) == 1.0
            && !out.iter().any(|h| h.barcode == hit.barcode)
        {
            out.push(hit);
        }
    }
    out
}

/// A fresh answer to [query], if one was kept.
pub fn cached(
    conn: &rusqlite::Connection,
    query: &str,
    now: i64,
) -> rusqlite::Result<Option<serde_json::Value>> {
    use rusqlite::OptionalExtension;
    Ok(conn
        .query_row(
            "SELECT response_json FROM openfoodfacts_searches WHERE query = ?1 AND fetched_at > ?2",
            rusqlite::params![query, now - CACHE_DAYS * DAY_MS],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|s| serde_json::from_str(&s).ok()))
}

pub fn keep(
    conn: &rusqlite::Connection,
    query: &str,
    body: &serde_json::Value,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO openfoodfacts_searches (query, response_json, fetched_at) VALUES (?1, ?2, ?3)
         ON CONFLICT (query) DO UPDATE SET response_json = excluded.response_json,
                                           fetched_at = excluded.fetched_at",
        rusqlite::params![query, body.to_string(), now],
    )?;
    Ok(())
}

/// Searches [base_url] for [query]: the first 10 products, with only the
/// fields [hits] reads.
pub async fn search(base_url: &str, query: &str) -> anyhow::Result<serde_json::Value> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .user_agent("Maia/1.0")
        .build()?;
    let resp = client
        .get(format!("{}/cgi/search.pl", base_url.trim_end_matches('/')))
        .query(&[
            ("search_terms", query),
            ("search_simple", "1"),
            ("action", "process"),
            ("json", "1"),
            ("page_size", "10"),
            ("fields", "code,product_name,brands,quantity,nutriments"),
        ])
        .send()
        .await?
        .error_for_status()?;
    Ok(resp.json().await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barcode_validation() {
        assert!(valid_barcode("3017620422003"));
        assert!(valid_barcode("12345678"));
        assert!(!valid_barcode("abc"));
        assert!(!valid_barcode("123"));
        assert!(!valid_barcode(""));
    }

    #[test]
    fn maps_off_payload() {
        let body = serde_json::json!({
            "status": 1,
            "product": {
                "product_name": "Nutella",
                "brands": "Ferrero",
                "nutriments": {
                    "energy-kcal_100g": 539.0,
                    "proteins_100g": 6.3,
                    "carbohydrates_100g": 57.5,
                    "fat_100g": 30.9,
                    "salt_100g": 0.107,
                    "fiber_100g": "3.4",
                    "sugars_100g": 56.3
                }
            }
        });
        let d = draft_from_off("3017620422003", &body).unwrap();
        assert_eq!(d.name, "Nutella");
        assert_eq!(d.brand.as_deref(), Some("Ferrero"));
        assert_eq!(d.calories_per100g, 539.0);
        assert!((d.sodium_per100g.unwrap() - 0.107).abs() < 0.0001);
    }

    const NUTELLA: &str = include_str!("../fixtures/openfoodfacts/ferrero_nutella.json");

    /// A recorded search for "ferrero nutella": every hit with a barcode and
    /// a name, its first brand, its quantity as written, its nutrition.
    #[test]
    fn openfoodfacts_search_answer_is_read() {
        let body: serde_json::Value = serde_json::from_str(NUTELLA).unwrap();
        let hits = hits(&body);
        assert_eq!(hits.len(), 10);
        let first = &hits[0];
        assert_eq!(
            (
                first.barcode.as_str(),
                first.name.as_str(),
                first.brand.as_deref(),
                first.quantity.as_deref()
            ),
            ("80177173", "Nutella", Some("Ferrero"), Some("350 g"))
        );
        assert_eq!(
            hits[2].brand.as_deref(),
            Some("Nutella"),
            "the first of its brands"
        );
        let draft = first.draft.as_ref().unwrap();
        assert_eq!(
            (draft.barcode.as_str(), draft.calories_per100g),
            ("80177173", 539.0)
        );
        assert!(super::hits(&serde_json::json!({"count": 0, "products": []})).is_empty());
        assert!(super::hits(&serde_json::json!({"products": [{"code": "x", "product_name": "No code"}, {"code": "80177173"}]})).is_empty());
    }

    /// Nine Nutellas are close to "Ferrero Nutella": too many. One is close
    /// to "Nutella Plant Based"; none to another brand's.
    #[test]
    fn openfoodfacts_close_hits_are_the_product_once_per_barcode() {
        let body: serde_json::Value = serde_json::from_str(NUTELLA).unwrap();
        let hits = hits(&body);
        assert!(close(&hits, Some("Ferrero"), "Nutella").len() > 1);
        let plant = close(&hits, Some("Ferrero"), "NUTELLA PLANT BASED 350G");
        assert_eq!(plant.len(), 1);
        assert_eq!(plant[0].barcode, "8000500426494");
        assert!(close(&hits, Some("Milka"), "Nutella").is_empty());
        assert!(
            close(&hits, Some("Ferrero"), "Ferrero").is_empty(),
            "a brand alone is no name"
        );
        assert_eq!(
            query(Some("Ferrero"), "Nutella Ferrero 350g"),
            "ferrero nutella"
        );
        let twice = [hits[0].clone(), hits[0].clone()];
        assert_eq!(close(&twice, None, "Nutella").len(), 1);
    }

    #[test]
    fn status_zero_is_none() {
        let body = serde_json::json!({"status": 0});
        assert!(draft_from_off("12345678", &body).is_none());
    }
}
