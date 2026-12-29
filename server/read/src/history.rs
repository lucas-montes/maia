//! The history: what changed, who changed it and when, read from the event
//! log (`events`, written by the server's `events` module).
//!
//! [`list`] is the global history, filtered; [`of_item`] is one item's,
//! which also holds the changes a receipt made to it (a receipt effect's
//! target), the lines put on a product from a receipt, and a product merged
//! into it. Both are newest first, change events only unless asked.

use rusqlite::{Connection, ToSql};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::rows::table_exists;

/// What to list; each `None` is any.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Filter {
    /// A subject table (`products`, `receipts`, ...).
    pub subject: Option<String>,
    /// A kind (`product.linked`), or every kind of a subject (`product.`).
    pub kind: Option<String>,
    /// `rule`, `model`, `user` or `system`.
    pub actor: Option<String>,
    /// The model's name.
    pub model: Option<String>,
    /// From this time (ms), inclusive.
    pub from: Option<i64>,
    /// Before this time (ms).
    pub to: Option<i64>,
    /// `change` (the default), `signal` or `all`.
    pub class: Option<String>,
    /// The workflow run that made it.
    pub run: Option<String>,
    pub page: Option<u32>,
    pub per_page: Option<u32>,
}

/// One event as the history shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub seq: i64,
    pub id: String,
    pub at: i64,
    pub kind: String,
    pub class: String,
    pub subject_table: Option<String>,
    pub subject_id: Option<String>,
    /// The subject's name now (a product's, a receipt's shop), when it has one.
    pub subject_label: Option<String>,
    pub actor_kind: String,
    pub actor: Option<String>,
    pub run_id: Option<String>,
    pub suggestion_id: Option<String>,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub data: Option<Value>,
    pub undone_at: Option<i64>,
    /// The other item it is about: a receipt change's store, transaction or
    /// ingredient, the ingredient a product was linked to.
    pub other_table: Option<String>,
    pub other_id: Option<String>,
    /// That item's name now.
    pub other_label: Option<String>,
    /// The server route that takes it back, while one can.
    pub undo: Option<Undo>,
}

/// A page of entries and what the filters can choose from.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
    pub rows: Vec<Entry>,
    /// Every kind and model in the log, for the filters.
    pub kinds: Vec<String>,
    pub models: Vec<String>,
}

/// The name of item `id` of `table` now, as SQL over two SQL expressions:
/// a product's, an ingredient's or a store's name, a receipt's shop, a
/// transaction's day, note and amount.
pub(crate) fn label_sql(table: &str, id: &str) -> String {
    format!(
        "CASE {table}
          WHEN 'products' THEN (SELECT name FROM products WHERE id = {id})
          WHEN 'ingredients' THEN (SELECT name FROM ingredients WHERE id = {id})
          WHEN 'stores' THEN (SELECT name FROM stores WHERE id = {id})
          WHEN 'receipts' THEN (SELECT s.name FROM receipts r JOIN stores s ON s.id = r.store_id
                                 WHERE r.id = {id})
          WHEN 'transactions' THEN (SELECT date(t.date / 1000, 'unixepoch')
                                      || coalesce(' · ' || nullif(t.note, ''), '')
                                      || printf(' · %.2f %s', t.amount, t.currency_code)
                                      FROM transactions t WHERE t.id = {id})
          WHEN 'bank_statements' THEN (SELECT institution || ' · ' || account_name
                                         || coalesce(' · ' || period_start || ' – ' || period_end, '')
                                         FROM bank_statements WHERE id = {id})
        END"
    )
}

/// The other item a change is about, as a table and an id: a receipt
/// effect's target (a price's ingredient, a learned name's store), the
/// ingredient a product was linked to or taken off.
const OTHER_TABLE: &str = "CASE
      WHEN e.kind IN ('product.linked', 'product.unlinked') THEN 'ingredients'
      WHEN e.kind IN ('receipt.linked', 'receipt.unlinked') THEN 'transactions'
      WHEN json_extract(e.data_json, '$.targetTable') = 'ingredient_prices' THEN 'ingredients'
      WHEN json_extract(e.data_json, '$.targetTable') = 'store_aliases' THEN 'stores'
      ELSE json_extract(e.data_json, '$.targetTable') END";
const OTHER_ID: &str = "CASE
      WHEN e.kind = 'receipt.linked' THEN json_extract(e.after_json, '$.transactionId')
      WHEN e.kind = 'receipt.unlinked' THEN json_extract(e.before_json, '$.transactionId')
      WHEN e.kind = 'product.linked' THEN json_extract(e.after_json, '$.ingredientId')
      WHEN e.kind = 'product.unlinked' THEN coalesce(json_extract(e.before_json, '$.ingredientId'),
                                                     json_extract(e.data_json, '$.ingredientId'))
      WHEN json_extract(e.data_json, '$.targetTable') = 'ingredient_prices'
        THEN json_extract(e.after_json, '$.ingredientId')
      WHEN json_extract(e.data_json, '$.targetTable') = 'store_aliases'
        THEN json_extract(e.after_json, '$.storeId')
      ELSE json_extract(e.data_json, '$.targetId') END";

/// Every column [`entry`] reads, in its order.
fn columns() -> String {
    format!(
        "e.seq, e.id, e.at, e.kind, e.class, e.subject_table, e.subject_id,
         {subject},
         e.actor_kind, e.actor, e.run_id, e.suggestion_id, e.before_json, e.after_json,
         e.data_json, e.undone_at, {OTHER_TABLE}, {OTHER_ID},
         {other}",
        subject = label_sql("e.subject_table", "e.subject_id"),
        other = label_sql(OTHER_TABLE, OTHER_ID),
    )
}

fn entry(r: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
    let json = |i: usize| -> rusqlite::Result<Option<Value>> {
        Ok(r.get::<_, Option<String>>(i)?
            .and_then(|s| serde_json::from_str(&s).ok()))
    };
    Ok(Entry {
        seq: r.get(0)?,
        id: r.get(1)?,
        at: r.get(2)?,
        kind: r.get(3)?,
        class: r.get(4)?,
        subject_table: r.get(5)?,
        subject_id: r.get(6)?,
        subject_label: r.get(7)?,
        actor_kind: r.get(8)?,
        actor: r.get(9)?,
        run_id: r.get(10)?,
        suggestion_id: r.get(11)?,
        before: json(12)?,
        after: json(13)?,
        data: json(14)?,
        undone_at: r.get(15)?,
        other_table: r.get(16)?,
        other_id: r.get(17)?,
        other_label: r.get(18)?,
        undo: None,
    })
}

/// The global history, newest first.
pub fn list(conn: &Connection, filter: &Filter) -> rusqlite::Result<Page> {
    page(conn, filter, None)
}

/// One item's history, newest first: `table`/`id` as the subject, as a
/// receipt effect's target, as the receipt a product's line came from, or as
/// the product merged away.
pub fn of_item(
    conn: &Connection,
    table: &str,
    id: &str,
    filter: &Filter,
) -> rusqlite::Result<Page> {
    page(conn, filter, Some((table, id)))
}

fn page(conn: &Connection, filter: &Filter, item: Option<(&str, &str)>) -> rusqlite::Result<Page> {
    let per_page = filter.per_page.unwrap_or(50).clamp(1, 500);
    let page = filter.page.unwrap_or(1).max(1);
    if !table_exists(conn, "events") {
        return Ok(Page {
            total: 0,
            page,
            per_page,
            rows: Vec::new(),
            kinds: Vec::new(),
            models: Vec::new(),
        });
    }
    let mut wheres: Vec<&str> = Vec::new();
    let mut args: Vec<Box<dyn ToSql>> = Vec::new();
    if let Some((table, id)) = item {
        // Each `?` of the clause is the same pair, given in order.
        wheres.push(
            "((e.subject_table = ? AND e.subject_id = ?)
              OR (json_extract(e.data_json, '$.targetTable') = ? AND json_extract(e.data_json, '$.targetId') = ?)
              OR (? = 'receipts' AND e.kind LIKE 'product.line\\_%' ESCAPE '\\' AND json_extract(e.data_json, '$.receiptId') = ?)
              OR (? = 'products' AND e.kind = 'product.merged' AND json_extract(e.after_json, '$.merged') = ?))",
        );
        for _ in 0..4 {
            args.push(Box::new(table.to_string()));
            args.push(Box::new(id.to_string()));
        }
    }
    let mut arg = |sql: &'static str, value: Box<dyn ToSql>| {
        wheres.push(sql);
        args.push(value);
    };
    match filter.class.as_deref() {
        Some("all") => {}
        Some(class) => arg("e.class = ?", Box::new(class.to_string())),
        None => arg("e.class = ?", Box::new("change")),
    }
    if let Some(subject) = &filter.subject {
        arg("e.subject_table = ?", Box::new(subject.clone()));
    }
    match filter.kind.as_deref() {
        Some(prefix) if prefix.ends_with('.') => arg(
            "e.kind LIKE ? ESCAPE '\\'",
            Box::new(format!(
                "{}%",
                prefix
                    .replace('\\', "\\\\")
                    .replace('_', "\\_")
                    .replace('%', "\\%")
            )),
        ),
        Some(kind) => arg("e.kind = ?", Box::new(kind.to_string())),
        None => {}
    }
    if let Some(run) = &filter.run {
        arg("e.run_id = ?", Box::new(run.clone()));
    }
    if let Some(actor) = &filter.actor {
        arg("e.actor_kind = ?", Box::new(actor.clone()));
    }
    if let Some(model) = &filter.model {
        arg(
            "e.actor_kind = 'model' AND e.actor = ?",
            Box::new(model.clone()),
        );
    }
    if let Some(from) = filter.from {
        arg("e.at >= ?", Box::new(from));
    }
    if let Some(to) = filter.to {
        arg("e.at < ?", Box::new(to));
    }
    let wheres = if wheres.is_empty() {
        "1".to_string()
    } else {
        wheres.join(" AND ")
    };
    let all: Vec<&dyn ToSql> = args.iter().map(AsRef::as_ref).collect();
    let total: i64 = conn.query_row(
        &format!("SELECT count(*) FROM events e WHERE {wheres}"),
        all.as_slice(),
        |r| r.get(0),
    )?;
    let limit = per_page as i64;
    let offset = (page - 1) as i64 * limit;
    let mut paged = all.clone();
    paged.push(&limit);
    paged.push(&offset);
    let mut rows: Vec<Entry> = conn
        .prepare(&format!(
            "SELECT {} FROM events e WHERE {wheres} ORDER BY e.seq DESC LIMIT ? OFFSET ?",
            columns()
        ))?
        .query_map(paged.as_slice(), entry)?
        .collect::<rusqlite::Result<_>>()?;
    for row in &mut rows {
        row.undo = undo_of(conn, row)?;
    }
    let strings = |sql: &str| -> rusqlite::Result<Vec<String>> {
        conn.prepare(sql)?.query_map([], |r| r.get(0))?.collect()
    };
    Ok(Page {
        total,
        page,
        per_page,
        rows,
        kinds: strings("SELECT DISTINCT kind FROM events ORDER BY kind")?,
        models: strings(
            "SELECT DISTINCT actor FROM events WHERE actor_kind = 'model' AND actor IS NOT NULL ORDER BY actor",
        )?,
    })
}

/// How to take a change back: the server's own route, the one the item's
/// page uses too.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Undo {
    pub method: String,
    pub path: String,
}

/// The route that undoes `e`, while it can be: a receipt's change not undone
/// yet, and a product's link to an ingredient that is still its latest.
fn undo_of(conn: &Connection, e: &Entry) -> rusqlite::Result<Option<Undo>> {
    if e.class != "change" || e.undone_at.is_some() {
        return Ok(None);
    }
    let Some(subject) = e.subject_id.as_deref() else {
        return Ok(None);
    };
    match e.kind.as_str() {
        "receipt.effect" => Ok(Some(Undo {
            method: "POST".into(),
            path: format!("/receipt-pictures/{subject}/effects/{}/undo", e.id),
        })),
        "product.linked" => {
            let linked = e
                .after
                .as_ref()
                .and_then(|a| a.get("ingredientId"))
                .and_then(Value::as_str);
            let still: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM products WHERE id = ?1 AND ingredient_id = ?2 AND deleted_at IS NULL)
                    AND NOT EXISTS(SELECT 1 FROM events WHERE subject_table = 'products' AND subject_id = ?1
                                     AND kind IN ('product.linked', 'product.unlinked') AND seq > ?3)",
                rusqlite::params![subject, linked, e.seq],
                |r| r.get(0),
            )?;
            Ok(still.then(|| Undo {
                method: "DELETE".into(),
                path: format!("/products/{subject}/ingredient"),
            }))
        }
        _ => Ok(None),
    }
}

/// One change and the changes made with it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub entry: Entry,
    /// Other changes of the same item at the same moment (or of the same
    /// run), oldest first.
    pub with: Vec<Entry>,
}

/// The event `id`, with what was made with it.
pub fn event(conn: &Connection, id: &str) -> rusqlite::Result<Option<Detail>> {
    if !table_exists(conn, "events") {
        return Ok(None);
    }
    let found = conn
        .prepare(&format!(
            "SELECT {} FROM events e WHERE e.id = ?1",
            columns()
        ))?
        .query_map([id], entry)?
        .next()
        .transpose()?;
    let Some(mut main) = found else {
        return Ok(None);
    };
    main.undo = undo_of(conn, &main)?;
    let mut with: Vec<Entry> = conn
        .prepare(&format!(
            "SELECT {} FROM events e
              WHERE e.id <> ?1 AND e.class = 'change'
                AND ((?2 IS NOT NULL AND e.run_id = ?2)
                     OR (e.subject_table IS ?3 AND e.subject_id IS ?4 AND e.at = ?5))
              ORDER BY e.seq",
            columns()
        ))?
        .query_map(
            rusqlite::params![
                main.id,
                main.run_id,
                main.subject_table,
                main.subject_id,
                main.at
            ],
            entry,
        )?
        .collect::<rusqlite::Result<_>>()?;
    for w in &mut with {
        w.undo = undo_of(conn, w)?;
    }
    Ok(Some(Detail { entry: main, with }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia::events::{ActorKind, Event, publish};
    use serde_json::json;

    /// A product, a store and a receipt, and their history:
    /// 1 product.created (rule, at 10), 2 product.linked (model gemma, 20),
    /// 3 receipt.effect on the store (user, 30), 4 product.line_linked from
    /// the receipt (user, 40), 5 receipt.read (signal, 50), 6 product.merged
    /// of p2 into p (user, 60).
    fn seeded() -> maia::db::DbPool {
        let pool = maia::db::init_memory().unwrap();
        let conn = pool.get().unwrap();
        conn.execute_batch(
            "INSERT INTO stores (id, name, created_at, updated_at) VALUES ('s', 'Lidl', 1, 1);
             INSERT INTO receipts (id, local_path, store_id, created_at, updated_at) VALUES ('r', '', 's', 1, 1);
             INSERT INTO products (id, store_id, name, created_at, updated_at) VALUES ('p', 's', 'MLIJEKO', 1, 1);",
        )
        .unwrap();
        let events = [
            Event::change("product.created", "products", "p", ActorKind::Rule),
            Event::change("product.linked", "products", "p", ActorKind::Model).by("gemma").run("run1"),
            Event::change("receipt.effect", "receipts", "r", ActorKind::User).data(
                json!({"effect": "store_resolved", "targetTable": "stores", "targetId": "s"}),
            ),
            Event::change("product.line_linked", "products", "p", ActorKind::User)
                .data(json!({"receiptId": "r", "line": 0})),
            Event::signal("receipt.read").about("receipts", "r"),
            Event::change("product.merged", "products", "p", ActorKind::User)
                .after(json!({"merged": "p2"})),
        ];
        for (i, e) in events.iter().enumerate() {
            publish(&conn, e, (i as i64 + 1) * 10).unwrap();
        }
        drop(conn);
        pool
    }

    fn seqs(page: &Page) -> Vec<i64> {
        page.rows.iter().map(|e| e.seq).collect()
    }

    #[test]
    fn the_history_is_changes_newest_first_with_their_names() {
        let pool = seeded();
        let conn = pool.get().unwrap();
        let all = list(&conn, &Filter::default()).unwrap();
        assert_eq!((all.total, seqs(&all)), (5, vec![6, 4, 3, 2, 1]));
        assert_eq!(all.rows[0].subject_label.as_deref(), Some("MLIJEKO"));
        assert_eq!(
            all.rows[2].subject_label.as_deref(),
            Some("Lidl"),
            "a receipt is named by its shop"
        );
        assert_eq!(all.models, ["gemma"]);
        assert!(all.kinds.contains(&"receipt.read".to_string()));
        let signals = Filter {
            class: Some("all".into()),
            ..Default::default()
        };
        assert_eq!(list(&conn, &signals).unwrap().total, 6);
    }

    #[test]
    fn each_filter_narrows_and_pages_count_the_whole() {
        let pool = seeded();
        let conn = pool.get().unwrap();
        let count = |f: Filter| seqs(&list(&conn, &f).unwrap());
        assert_eq!(
            count(Filter {
                kind: Some("product.".into()),
                ..Default::default()
            }),
            [6, 4, 2, 1]
        );
        assert_eq!(
            count(Filter {
                kind: Some("product.linked".into()),
                ..Default::default()
            }),
            [2]
        );
        assert_eq!(
            count(Filter {
                kind: Some("product_".into()),
                ..Default::default()
            }),
            Vec::<i64>::new()
        );
        assert_eq!(
            count(Filter {
                actor: Some("rule".into()),
                ..Default::default()
            }),
            [1]
        );
        assert_eq!(
            count(Filter {
                model: Some("gemma".into()),
                ..Default::default()
            }),
            [2]
        );
        assert_eq!(
            count(Filter {
                run: Some("run1".into()),
                ..Default::default()
            }),
            [2]
        );
        assert_eq!(
            count(Filter {
                subject: Some("receipts".into()),
                ..Default::default()
            }),
            [3]
        );
        assert_eq!(
            count(Filter {
                from: Some(20),
                to: Some(40),
                ..Default::default()
            }),
            [3, 2]
        );
        let second = list(
            &conn,
            &Filter {
                page: Some(2),
                per_page: Some(2),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!((second.total, seqs(&second)), (5, vec![3, 2]));
    }

    #[test]
    fn an_item_has_what_was_done_to_it_from_elsewhere() {
        let pool = seeded();
        let conn = pool.get().unwrap();
        let of = |table, id| seqs(&of_item(&conn, table, id, &Filter::default()).unwrap());
        assert_eq!(of("products", "p"), [6, 4, 2, 1]);
        assert_eq!(of("stores", "s"), [3], "the receipt that resolved it");
        assert_eq!(
            of("receipts", "r"),
            [4, 3],
            "its own and the line it gave a product"
        );
        assert_eq!(of("products", "p2"), [6], "the product it was merged into");
        let with_signals = Filter {
            class: Some("all".into()),
            ..Default::default()
        };
        assert_eq!(
            seqs(&of_item(&conn, "receipts", "r", &with_signals).unwrap()),
            [5, 4, 3]
        );
    }

    #[test]
    fn undo_is_offered_while_the_change_still_stands() {
        let pool = seeded();
        let conn = pool.get().unwrap();
        conn.execute_batch(
            "INSERT INTO ingredients (id, name, calories_per100g, protein_per100g, carbs_per100g, fat_per100g, created_at, updated_at) VALUES ('i', 'Milk', 0, 0, 0, 0, 1, 1);
             UPDATE products SET ingredient_id = 'i' WHERE id = 'p';",
        )
        .unwrap();
        let link = Event::change("product.linked", "products", "p", ActorKind::User)
            .with_id("link")
            .after(json!({"ingredientId": "i"}));
        publish(&conn, &link, 70).unwrap();
        let effect =
            Event::change("receipt.effect", "receipts", "r", ActorKind::Rule).with_id("eff");
        publish(&conn, &effect, 70).unwrap();
        let undo = |id: &str| {
            event(&conn, id)
                .unwrap()
                .unwrap()
                .entry
                .undo
                .map(|u| format!("{} {}", u.method, u.path))
        };
        assert_eq!(
            undo("link").as_deref(),
            Some("DELETE /products/p/ingredient")
        );
        assert_eq!(
            undo("eff").as_deref(),
            Some("POST /receipt-pictures/r/effects/eff/undo")
        );
        let detail = event(&conn, "link").unwrap().unwrap();
        assert_eq!(
            detail.entry.other_label.as_deref(),
            Some("Milk"),
            "the ingredient it was linked to"
        );
        let store = list(
            &conn,
            &Filter {
                kind: Some("receipt.effect".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            store.rows.last().unwrap().other_label.as_deref(),
            Some("Lidl"),
            "the store a receipt resolved"
        );
        assert!(detail.with.is_empty(), "the effect is another item's");
        assert_eq!(event(&conn, "eff").unwrap().unwrap().with.len(), 0);

        // A later unlink, and an undone effect, have nothing left to undo.
        publish(
            &conn,
            &Event::change("product.unlinked", "products", "p", ActorKind::User),
            80,
        )
        .unwrap();
        maia::events::mark_undone(&conn, "eff", 90).unwrap();
        assert_eq!(undo("link"), None);
        assert_eq!(undo("eff"), None);
        assert!(event(&conn, "nothing").unwrap().is_none());
    }

    #[test]
    fn a_database_without_the_log_has_no_history() {
        let conn = Connection::open_in_memory().unwrap();
        let page = list(&conn, &Filter::default()).unwrap();
        assert_eq!((page.total, page.rows.len()), (0, 0));
    }
}
