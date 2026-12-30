//! Suggestions: what a matcher proposes and the user accepts or rejects.
//!
//! A matcher writes one with [`suggest`]; accepting it ([`accept`]) calls the
//! function the manual route calls (`catalog::link`, `catalog::set_fields`,
//! `receipt_links::link_in`), with source `ai` for a model's and `auto` for
//! the rest, so its effects, facts and prices are the ones a manual change
//! makes; the events it makes carry the suggestion's id. A rejected one is
//! kept and never written again. One whose target is gone or already done is
//! `stale` ([`sweep`]) and can no longer be accepted.
//! See `context/receipts/suggestions.md`.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::events::{self, ActorKind, Event};
use crate::matching::catalog::{self, Fields, Refused};
use crate::matching::{AI, AUTO};
use crate::receipt_links::{self, LinkError};

/// Product → ingredient: `{ingredientId}`.
pub const PRODUCT_INGREDIENT: &str = "product.ingredient";
/// Receipt → transaction: `{transactionId}`.
pub const RECEIPT_TRANSACTION: &str = "receipt.transaction";
/// Product → an ingredient to make, `{value}` (its name; `draft`: Open Food
/// Facts' nutrition): the desktop's ingredient form makes it, then accepts
/// with the ingredient it made, which the product is linked to.
pub const PRODUCT_NEW_INGREDIENT: &str = "product.new_ingredient";
/// A product's value, `{value}`: `product.<field>`.
pub const PRODUCT_FIELDS: [&str; 5] = ["name", "brand", "barcode", "category", "package"];

/// Every kind, for the filters.
pub fn kinds() -> Vec<String> {
    let mut all = vec![
        PRODUCT_INGREDIENT.to_string(),
        PRODUCT_NEW_INGREDIENT.to_string(),
    ];
    all.extend(PRODUCT_FIELDS.iter().map(|f| format!("product.{f}")));
    all.push(RECEIPT_TRANSACTION.to_string());
    all
}

pub const ORIGINS: [&str; 4] = ["rule", "likeness", "model", "openfoodfacts"];
pub const STATES: [&str; 4] = ["open", "accepted", "rejected", "stale"];

/// What a kind is about and the one value it carries.
fn shape(kind: &str) -> Option<(&'static str, &'static str)> {
    match kind {
        PRODUCT_INGREDIENT => Some(("products", "ingredientId")),
        RECEIPT_TRANSACTION => Some(("receipts", "transactionId")),
        PRODUCT_NEW_INGREDIENT => Some(("products", "value")),
        _ => kind
            .strip_prefix("product.")
            .filter(|f| PRODUCT_FIELDS.contains(f))
            .map(|_| ("products", "value")),
    }
}

/// A suggestion to write.
#[derive(Debug, Clone, Default)]
pub struct New<'a> {
    pub kind: &'a str,
    pub target_id: &'a str,
    /// The one value its kind carries ([`shape`]).
    pub value: &'a str,
    pub confidence: Option<f64>,
    pub reason: Option<&'a str>,
    pub origin: &'a str,
    pub model: Option<&'a str>,
    /// What was asked, so the same question is not asked again.
    pub fingerprint: Option<&'a str>,
    pub run_id: Option<&'a str>,
}

/// Writes [new] unless the same one is open or was rejected, or its target
/// is gone or already done; first marks open ones stale ([`sweep`]).
/// Returns its id when written.
pub fn suggest(conn: &Connection, new: &New, now: i64) -> anyhow::Result<Option<String>> {
    let Some((table, key)) = shape(new.kind) else {
        anyhow::bail!("no suggestion kind {}", new.kind);
    };
    if !ORIGINS.contains(&new.origin) {
        anyhow::bail!("no suggestion origin {}", new.origin);
    }
    sweep(conn, now)?;
    let value = json!({ key: new.value.trim() }).to_string();
    let known: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM suggestions
          WHERE kind = ?1 AND target_table = ?2 AND target_id = ?3
            AND json_remove(value_json, '$.draft') = ?4
            AND state IN ('open', 'rejected'))",
        params![new.kind, table, new.target_id, value],
        |r| r.get(0),
    )?;
    if known || still_open(conn, new.kind, new.target_id, &value)?.is_some() {
        return Ok(None);
    }
    let id = uuid::Uuid::now_v7().to_string();
    conn.execute(
        "INSERT INTO suggestions (id, kind, target_table, target_id, value_json, confidence, reason,
                                  origin, model, fingerprint, run_id, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            id,
            new.kind,
            table,
            new.target_id,
            value,
            new.confidence,
            new.reason,
            new.origin,
            new.model,
            new.fingerprint,
            new.run_id,
            now
        ],
    )?;
    Ok(Some(id))
}

/// Why suggestion (kind, target, value) can no longer be taken, if so: its
/// target is gone, ignored or already done, or what it names is gone.
fn still_open(
    conn: &Connection,
    kind: &str,
    target: &str,
    value_json: &str,
) -> rusqlite::Result<Option<&'static str>> {
    let value: Value = serde_json::from_str(value_json).unwrap_or_default();
    let text = |k: &str| value[k].as_str().unwrap_or_default().to_string();
    let why = |sql: &str, args: &[&dyn rusqlite::ToSql], reason: &'static str| {
        conn.query_row(sql, args, |r| r.get::<_, bool>(0))
            .map(|yes| yes.then_some(reason))
    };
    if kind == RECEIPT_TRANSACTION {
        if let Some(r) = why(
            "SELECT NOT EXISTS(SELECT 1 FROM receipts WHERE id = ?1 AND deleted_at IS NULL)",
            &[&target],
            "the receipt is gone",
        )? {
            return Ok(Some(r));
        }
        if let Some(r) = why(
            "SELECT EXISTS(SELECT 1 FROM receipts WHERE id = ?1 AND transaction_id IS NOT NULL)",
            &[&target],
            "the receipt has a transaction",
        )? {
            return Ok(Some(r));
        }
        let transaction = text("transactionId");
        return why(
            "SELECT NOT EXISTS(SELECT 1 FROM transactions t WHERE t.id = ?1 AND t.deleted_at IS NULL
                AND NOT EXISTS(SELECT 1 FROM receipts r WHERE r.id = t.receipt_id AND r.deleted_at IS NULL))",
            &[&transaction],
            "the transaction is gone or has a receipt",
        );
    }
    if let Some(r) = why(
        "SELECT NOT EXISTS(SELECT 1 FROM products WHERE id = ?1 AND deleted_at IS NULL AND ignored_at IS NULL)",
        &[&target],
        "the product is gone or ignored",
    )? {
        return Ok(Some(r));
    }
    let field = kind.strip_prefix("product.").unwrap_or_default();
    let (sql, reason) = match field {
        "ingredient" => {
            let ingredient = text("ingredientId");
            if let Some(r) = why(
                "SELECT NOT EXISTS(SELECT 1 FROM ingredients WHERE id = ?1 AND deleted_at IS NULL)",
                &[&ingredient],
                "the ingredient is gone",
            )? {
                return Ok(Some(r));
            }
            (
                "SELECT ingredient_id IS NOT NULL FROM products WHERE id = ?1",
                "the product has an ingredient",
            )
        }
        "new_ingredient" => (
            "SELECT ingredient_id IS NOT NULL FROM products WHERE id = ?1",
            "the product has an ingredient",
        ),
        "package" => (
            "SELECT package_amount IS NOT NULL FROM products WHERE id = ?1",
            "the product has a package size",
        ),
        // A name is always there: it is stale once it is the one suggested.
        "name" => {
            let name = text("value");
            return why(
                "SELECT name = ?2 FROM products WHERE id = ?1",
                &[&target, &name],
                "the product has that name",
            );
        }
        "brand" => (
            "SELECT brand IS NOT NULL FROM products WHERE id = ?1",
            "the product has a brand",
        ),
        "barcode" => (
            "SELECT barcode IS NOT NULL FROM products WHERE id = ?1",
            "the product has a barcode",
        ),
        "category" => (
            "SELECT category IS NOT NULL FROM products WHERE id = ?1",
            "the product has a category",
        ),
        _ => return Ok(Some("no such kind")),
    };
    why(sql, &[&target], reason)
}

/// Marks open suggestions stale whose target is gone or already done.
/// Returns how many.
pub fn sweep(conn: &Connection, now: i64) -> rusqlite::Result<usize> {
    let open: Vec<(String, String, String, String)> = conn
        .prepare("SELECT id, kind, target_id, value_json FROM suggestions WHERE state = 'open'")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut n = 0;
    for (id, kind, target, value) in open {
        if still_open(conn, &kind, &target, &value)?.is_some() {
            n += conn.execute(
                "UPDATE suggestions SET state = 'stale', decided_at = ?2 WHERE id = ?1",
                params![id, now],
            )?;
        }
    }
    Ok(n)
}

/// One suggestion as the list shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub id: String,
    pub kind: String,
    pub target_table: String,
    pub target_id: String,
    /// The target's name now: a product's name, a receipt's shop.
    pub target_label: Option<String>,
    pub value: Value,
    /// What the value names: an ingredient's name, a transaction's day,
    /// note and amount.
    pub value_label: Option<String>,
    pub confidence: Option<f64>,
    pub reason: Option<String>,
    pub origin: String,
    pub model: Option<String>,
    pub fingerprint: Option<String>,
    pub state: String,
    pub run_id: Option<String>,
    pub created_at: i64,
    pub decided_at: Option<i64>,
}

const ROW_SQL: &str = "SELECT s.id, s.kind, s.target_table, s.target_id,
        CASE s.target_table
          WHEN 'products' THEN (SELECT p.name || ' · ' || st.name FROM products p JOIN stores st ON st.id = p.store_id
                                 WHERE p.id = s.target_id)
          WHEN 'receipts' THEN (SELECT st.name FROM receipts r JOIN stores st ON st.id = r.store_id
                                 WHERE r.id = s.target_id)
        END,
        s.value_json,
        CASE s.kind
          WHEN 'product.ingredient' THEN (SELECT name FROM ingredients
                                           WHERE id = json_extract(s.value_json, '$.ingredientId'))
          WHEN 'receipt.transaction' THEN (SELECT date(t.date / 1000, 'unixepoch')
                                              || coalesce(' · ' || nullif(t.note, ''), '')
                                              || printf(' · %.2f %s', t.amount, t.currency_code)
                                             FROM transactions t
                                            WHERE t.id = json_extract(s.value_json, '$.transactionId'))
        END,
        s.confidence, s.reason, s.origin, s.model, s.fingerprint, s.state, s.run_id, s.created_at, s.decided_at
   FROM suggestions s";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Suggestion> {
    Ok(Suggestion {
        id: r.get(0)?,
        kind: r.get(1)?,
        target_table: r.get(2)?,
        target_id: r.get(3)?,
        target_label: r.get(4)?,
        value: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(),
        value_label: r.get(6)?,
        confidence: r.get(7)?,
        reason: r.get(8)?,
        origin: r.get(9)?,
        model: r.get(10)?,
        fingerprint: r.get(11)?,
        state: r.get(12)?,
        run_id: r.get(13)?,
        created_at: r.get(14)?,
        decided_at: r.get(15)?,
    })
}

/// Suggestion [id].
pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<Suggestion>> {
    conn.query_row(&format!("{ROW_SQL} WHERE s.id = ?1"), params![id], row)
        .optional()
}

/// The list's filters: `state` is `open` unless given (`all` for every one).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Filter {
    pub kind: Option<String>,
    pub state: Option<String>,
    pub origin: Option<String>,
    pub page: Option<u32>,
    pub per_page: Option<u32>,
}

/// A page of suggestions, newest first, with every kind and how many are
/// open of each.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
    pub rows: Vec<Suggestion>,
    pub kinds: Vec<String>,
    pub open: serde_json::Map<String, Value>,
}

pub fn list(conn: &Connection, filter: &Filter) -> rusqlite::Result<Page> {
    let page = filter.page.unwrap_or(1).max(1);
    let per_page = filter.per_page.unwrap_or(50).clamp(1, 500);
    let state = filter.state.as_deref().unwrap_or("open");
    let mut wheres = vec!["1 = 1".to_string()];
    let mut args: Vec<String> = Vec::new();
    let mut by = |column: &str, value: Option<&str>| {
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            args.push(v.to_string());
            wheres.push(format!("s.{column} = ?{}", args.len()));
        }
    };
    by("kind", filter.kind.as_deref());
    by("state", (state != "all").then_some(state));
    by("origin", filter.origin.as_deref());
    let wheres = wheres.join(" AND ");
    let total: i64 = conn.query_row(
        &format!("SELECT count(*) FROM suggestions s WHERE {wheres}"),
        rusqlite::params_from_iter(&args),
        |r| r.get(0),
    )?;
    let rows = conn
        .prepare(&format!(
            "{ROW_SQL} WHERE {wheres} ORDER BY s.created_at DESC, s.id DESC LIMIT {per_page} OFFSET {}",
            (page - 1) as i64 * per_page as i64
        ))?
        .query_map(rusqlite::params_from_iter(&args), row)?
        .collect::<rusqlite::Result<_>>()?;
    let open = conn
        .prepare("SELECT kind, count(*) FROM suggestions WHERE state = 'open' GROUP BY kind")?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        .map(|r| r.map(|(k, n)| (k, json!(n))))
        .collect::<rusqlite::Result<_>>()?;
    Ok(Page {
        total,
        page,
        per_page,
        rows,
        kinds: kinds(),
        open,
    })
}

/// Why a decision was refused.
#[derive(Debug)]
pub enum Refusal {
    NotFound,
    /// It is not open (`state`), or was found stale now (`why`).
    NotOpen {
        state: String,
        why: Option<String>,
    },
    /// What accepting it called refused.
    Refused(String),
    Db(anyhow::Error),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::NotFound => write!(f, "no such suggestion"),
            Refusal::NotOpen {
                state,
                why: Some(why),
            } => write!(f, "the suggestion is {state}: {why}"),
            Refusal::NotOpen { state, why: None } => write!(f, "the suggestion is already {state}"),
            Refusal::Refused(why) => write!(f, "{why}"),
            Refusal::Db(e) => write!(f, "{e}"),
        }
    }
}

impl From<rusqlite::Error> for Refusal {
    fn from(e: rusqlite::Error) -> Self {
        Refusal::Db(e.into())
    }
}

/// The open suggestion [id], or why it is not; marks it stale when its
/// target is gone or done, in the caller's transaction.
fn open(conn: &Connection, id: &str, now: i64) -> Result<Suggestion, Refusal> {
    let s = get(conn, id)?.ok_or(Refusal::NotFound)?;
    if s.state != "open" {
        return Err(Refusal::NotOpen {
            state: s.state,
            why: None,
        });
    }
    if let Some(why) = still_open(conn, &s.kind, &s.target_id, &s.value.to_string())? {
        conn.execute(
            "UPDATE suggestions SET state = 'stale', decided_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        return Err(Refusal::NotOpen {
            state: "stale".into(),
            why: Some(why.into()),
        });
    }
    Ok(s)
}

/// The decision's own event, about the suggestion.
fn decided(conn: &Connection, s: &Suggestion, state: &str, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE suggestions SET state = ?2, decided_at = ?3 WHERE id = ?1",
        params![s.id, state, now],
    )?;
    let verb = if state == "accepted" {
        "accepted"
    } else {
        "rejected"
    };
    events::publish(
        conn,
        &Event::change(
            &format!("suggestion.{verb}"),
            "suggestions",
            &s.id,
            ActorKind::User,
        )
        .suggestion(&s.id)
        .before(json!({ "state": "open" }))
        .after(json!({ "state": state }))
        .data(json!({
            "kind": s.kind,
            "target": { "table": s.target_table, "id": s.target_id },
            "value": s.value,
            "origin": s.origin,
            "model": s.model,
        })),
        now,
    )?;
    Ok(())
}

/// Accepts suggestion [id] in the caller's transaction: calls what the
/// manual route calls, as `ai` (a model's) or `auto`; the events it made
/// carry the suggestion's id and a model's name. Returns how many lines it
/// priced, for a product's ingredient. [made]: the ingredient made for a
/// `product.new_ingredient`.
pub fn accept(
    conn: &Connection,
    id: &str,
    made: Option<&str>,
    now: i64,
) -> Result<Option<usize>, Refusal> {
    let s = open(conn, id, now)?;
    let source = if s.origin == "model" { AI } else { AUTO };
    let from = events::last_seq(conn)?;
    let value = |k: &str| s.value[k].as_str().unwrap_or_default().to_string();
    let refused = |e: Refused| match e {
        Refused::Db(e) => Refusal::Db(e.into()),
        other => Refusal::Refused(other.to_string()),
    };
    let priced = match s.kind.as_str() {
        PRODUCT_INGREDIENT => Some(
            catalog::link(conn, &s.target_id, &value("ingredientId"), source, now)
                .map_err(refused)?,
        ),
        PRODUCT_NEW_INGREDIENT => {
            let Some(made) = made.filter(|m| !m.trim().is_empty()) else {
                return Err(Refusal::Refused(
                    "a new ingredient needs its nutrition: make it with the ingredient form, which accepts it with the ingredient it made".into(),
                ));
            };
            Some(catalog::link(conn, &s.target_id, made, source, now).map_err(refused)?)
        }
        RECEIPT_TRANSACTION => {
            receipt_links::link_in(conn, &s.target_id, &value("transactionId"), source, now)
                .map_err(|e| match e {
                    LinkError::Db(e) => Refusal::Db(anyhow::anyhow!(e)),
                    other => Refusal::Refused(other.to_string()),
                })?;
            if let Some(model) = s.model.as_deref().filter(|_| source == AI) {
                crate::matching::effects::tag_model(conn, &s.target_id, now, model)?;
            }
            None
        }
        kind => {
            let field = kind.strip_prefix("product.").unwrap_or_default();
            let v = Some(Some(value("value")));
            let mut fields = Fields::default();
            match field {
                "name" => fields.name = v,
                "brand" => fields.brand = v,
                "barcode" => fields.barcode = v,
                "category" => fields.category = v,
                "package" => fields.package = v,
                _ => return Err(Refusal::Refused(format!("no suggestion kind {kind}"))),
            }
            let reference = s.model.as_deref().filter(|_| source == AI);
            catalog::set_fields(conn, &s.target_id, &fields, source, reference, now)
                .map_err(refused)?;
            None
        }
    };
    conn.execute(
        "UPDATE events SET suggestion_id = ?1,
                actor = CASE WHEN actor_kind = 'model' AND actor IS NULL THEN ?2 ELSE actor END
          WHERE seq > ?3 AND suggestion_id IS NULL",
        params![s.id, s.model, from],
    )?;
    decided(conn, &s, "accepted", now)?;
    Ok(priced)
}

/// Rejects suggestion [id]: kept, so it is never written again.
pub fn reject(conn: &Connection, id: &str, now: i64) -> Result<(), Refusal> {
    let s = get(conn, id)?.ok_or(Refusal::NotFound)?;
    if s.state != "open" {
        return Err(Refusal::NotOpen {
            state: s.state,
            why: None,
        });
    }
    decided(conn, &s, "rejected", now)?;
    Ok(())
}
