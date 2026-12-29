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

const COLUMNS: &str = "e.seq, e.id, e.at, e.kind, e.class, e.subject_table, e.subject_id,
    CASE e.subject_table
      WHEN 'products' THEN (SELECT name FROM products WHERE id = e.subject_id)
      WHEN 'ingredients' THEN (SELECT name FROM ingredients WHERE id = e.subject_id)
      WHEN 'stores' THEN (SELECT name FROM stores WHERE id = e.subject_id)
      WHEN 'receipts' THEN (SELECT s.name FROM receipts r JOIN stores s ON s.id = r.store_id
                             WHERE r.id = e.subject_id)
      WHEN 'transactions' THEN (SELECT note FROM transactions WHERE id = e.subject_id)
    END,
    e.actor_kind, e.actor, e.run_id, e.suggestion_id, e.before_json, e.after_json,
    e.data_json, e.undone_at";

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
    let rows = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM events e WHERE {wheres} ORDER BY e.seq DESC LIMIT ? OFFSET ?"
        ))?
        .query_map(paged.as_slice(), entry)?
        .collect::<rusqlite::Result<_>>()?;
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
            Event::change("product.linked", "products", "p", ActorKind::Model).by("gemma"),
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
    fn a_database_without_the_log_has_no_history() {
        let conn = Connection::open_in_memory().unwrap();
        let page = list(&conn, &Filter::default()).unwrap();
        assert_eq!((page.total, page.rows.len()), (0, 0));
    }
}
