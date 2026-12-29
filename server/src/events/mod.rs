//! The event log: one append-only table (`events`) every part of the server
//! writes to, in the same database transaction as the change it describes.
//!
//! A *change* event says what changed, who did it (rule, model, user,
//! system), and before/after; it is kept forever and is the history. A
//! *signal* event says something happened (a file appeared, a reading
//! finished); it is pruned after [`retention_days`], but only once every
//! consumer's cursor has passed it, so nothing is missed across restarts.
//!
//! State stays in its own tables; events explain changes and wake consumers.
//! Consumers read with [`since`] from their cursor ([`cursor`], [`advance`])
//! and wait on [`notified`] between reads.
//! context/plans/workflows-and-matching.md.

use std::sync::LazyLock;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::Notify;

/// `app_settings` key of how many days signal events are kept.
pub const RETENTION_KEY: &str = "signal_retention_days";
pub const DEFAULT_RETENTION_DAYS: i64 = 30;
pub const MAX_RETENTION_DAYS: i64 = 365;
const DAY_MS: i64 = 24 * 3600 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Class {
    /// Something changed; kept forever.
    Change,
    /// Something happened; pruned.
    Signal,
}

impl Class {
    pub fn as_str(self) -> &'static str {
        match self {
            Class::Change => "change",
            Class::Signal => "signal",
        }
    }

    fn parse(s: &str) -> Self {
        if s == "change" {
            Class::Change
        } else {
            Class::Signal
        }
    }
}

/// Who made it happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ActorKind {
    Rule,
    Model,
    User,
    System,
}

impl ActorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ActorKind::Rule => "rule",
            ActorKind::Model => "model",
            ActorKind::User => "user",
            ActorKind::System => "system",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "rule" => ActorKind::Rule,
            "model" => ActorKind::Model,
            "user" => ActorKind::User,
            _ => ActorKind::System,
        }
    }
}

/// An event to publish. Build with [`Event::change`] or [`Event::signal`].
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// Its id; a new one when `None`. A change that has its own row (an
    /// effect, a fact) uses that row's id, so the two can be found together.
    pub id: Option<String>,
    /// `<subject>.<verb>`, e.g. `product.linked`.
    pub kind: String,
    pub class: Class,
    /// The row it is about: (table, id).
    pub subject: Option<(String, String)>,
    pub actor_kind: ActorKind,
    /// The rule's or model's name; `None` for the user and the system.
    pub actor: Option<String>,
    /// The workflow run that made it.
    pub run_id: Option<String>,
    /// The suggestion it was accepted from.
    pub suggestion_id: Option<String>,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub data: Option<Value>,
}

impl Event {
    /// A change to `table`/`id`.
    pub fn change(kind: &str, table: &str, id: &str, actor_kind: ActorKind) -> Self {
        Self {
            id: None,
            kind: kind.to_string(),
            class: Class::Change,
            subject: Some((table.to_string(), id.to_string())),
            actor_kind,
            actor: None,
            run_id: None,
            suggestion_id: None,
            before: None,
            after: None,
            data: None,
        }
    }

    /// A signal from the system, about no row until [`Event::about`].
    pub fn signal(kind: &str) -> Self {
        Self {
            class: Class::Signal,
            subject: None,
            ..Self::change(kind, "", "", ActorKind::System)
        }
    }

    /// A change made by `source` as the receipt and product writers name it
    /// (`manual`, `auto`, `ai`, `receipt`, `openfoodfacts`).
    pub fn change_by_source(kind: &str, table: &str, id: &str, source: &str) -> Self {
        let (actor_kind, actor) = match source {
            "manual" => (ActorKind::User, None),
            "ai" => (ActorKind::Model, None),
            "auto" | "receipt" => (ActorKind::Rule, None),
            other => (ActorKind::System, Some(other.to_string())),
        };
        Self {
            actor,
            ..Self::change(kind, table, id, actor_kind)
        }
    }

    pub fn with_id(mut self, id: &str) -> Self {
        self.id = Some(id.to_string());
        self
    }

    pub fn about(mut self, table: &str, id: &str) -> Self {
        self.subject = Some((table.to_string(), id.to_string()));
        self
    }

    pub fn by(mut self, actor: &str) -> Self {
        self.actor = Some(actor.to_string());
        self
    }

    pub fn run(mut self, run_id: &str) -> Self {
        self.run_id = Some(run_id.to_string());
        self
    }

    pub fn suggestion(mut self, suggestion_id: &str) -> Self {
        self.suggestion_id = Some(suggestion_id.to_string());
        self
    }

    pub fn before(mut self, v: Value) -> Self {
        self.before = Some(v);
        self
    }

    pub fn after(mut self, v: Value) -> Self {
        self.after = Some(v);
        self
    }

    pub fn data(mut self, v: Value) -> Self {
        self.data = Some(v);
        self
    }
}

/// An event as stored.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stored {
    pub seq: i64,
    pub id: String,
    pub at: i64,
    pub kind: String,
    pub class: Class,
    pub subject_table: Option<String>,
    pub subject_id: Option<String>,
    pub actor_kind: ActorKind,
    pub actor: Option<String>,
    pub run_id: Option<String>,
    pub suggestion_id: Option<String>,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub data: Option<Value>,
    pub undone_at: Option<i64>,
}

const COLUMNS: &str = "seq, id, at, kind, class, subject_table, subject_id, actor_kind, actor,
    run_id, suggestion_id, before_json, after_json, data_json, undone_at";

fn json(row: &Row<'_>, i: usize) -> rusqlite::Result<Option<Value>> {
    Ok(row
        .get::<_, Option<String>>(i)?
        .and_then(|s| serde_json::from_str(&s).ok()))
}

fn stored(row: &Row<'_>) -> rusqlite::Result<Stored> {
    Ok(Stored {
        seq: row.get(0)?,
        id: row.get(1)?,
        at: row.get(2)?,
        kind: row.get(3)?,
        class: Class::parse(&row.get::<_, String>(4)?),
        subject_table: row.get(5)?,
        subject_id: row.get(6)?,
        actor_kind: ActorKind::parse(&row.get::<_, String>(7)?),
        actor: row.get(8)?,
        run_id: row.get(9)?,
        suggestion_id: row.get(10)?,
        before: json(row, 11)?,
        after: json(row, 12)?,
        data: json(row, 13)?,
        undone_at: row.get(14)?,
    })
}

static NOTIFY: LazyLock<Notify> = LazyLock::new(Notify::new);

/// Resolves after the next [`publish`]. The wake comes when the event is
/// written, which may be just before its transaction commits: a consumer that
/// finds nothing new on waking must look again shortly (and on its own tick),
/// not wait for the next wake.
pub async fn notified() {
    NOTIFY.notified().await
}

/// Writes `event` at `at` (ms) on `conn`, inside the caller's transaction
/// when there is one, so a rolled-back change leaves no event. Returns its
/// `seq`.
pub fn publish(conn: &Connection, event: &Event, at: i64) -> rusqlite::Result<i64> {
    let text = |v: &Option<Value>| v.as_ref().map(Value::to_string);
    conn.execute(
        "INSERT INTO events (id, at, kind, class, subject_table, subject_id, actor_kind,
            actor, run_id, suggestion_id, before_json, after_json, data_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            event
                .id
                .clone()
                .unwrap_or_else(|| uuid::Uuid::now_v7().to_string()),
            at,
            event.kind,
            event.class.as_str(),
            event.subject.as_ref().map(|s| &s.0),
            event.subject.as_ref().map(|s| &s.1),
            event.actor_kind.as_str(),
            event.actor,
            event.run_id,
            event.suggestion_id,
            text(&event.before),
            text(&event.after),
            text(&event.data),
        ],
    )?;
    let seq = conn.last_insert_rowid();
    NOTIFY.notify_waiters();
    Ok(seq)
}

/// Marks the change event `id` undone at `at`, when it is not already.
pub fn mark_undone(conn: &Connection, id: &str, at: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE events SET undone_at = ?2 WHERE id = ?1 AND undone_at IS NULL",
        params![id, at],
    )?;
    Ok(())
}

/// Names the model on events of `ids` made by an unnamed model: the model is
/// known only after the writers ran, in the same transaction.
pub fn name_model(conn: &Connection, ids: &[String], model: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE events SET actor = ?2
          WHERE id IN (SELECT value FROM json_each(?1)) AND actor_kind = 'model' AND actor IS NULL",
        params![serde_json::to_string(ids).unwrap_or_default(), model],
    )
}

/// Events after `seq`, oldest first, at most `limit`; only `kinds` when given.
pub fn since(
    conn: &Connection,
    seq: i64,
    kinds: &[&str],
    limit: usize,
) -> rusqlite::Result<Vec<Stored>> {
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    if kinds.is_empty() {
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM events WHERE seq > ?1 ORDER BY seq LIMIT ?2"
        ))?;
        return stmt.query_map(params![seq, limit], stored)?.collect();
    }
    let kinds = serde_json::to_string(kinds).unwrap_or_default();
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM events
          WHERE seq > ?1 AND kind IN (SELECT value FROM json_each(?2))
          ORDER BY seq LIMIT ?3"
    ))?;
    stmt.query_map(params![seq, kinds, limit], stored)?
        .collect()
}

/// The highest `seq` written, 0 when there is none.
pub fn last_seq(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT coalesce(max(seq), 0) FROM events", [], |r| r.get(0))
}

/// The last `seq` `consumer` has handled; `None` before its first.
pub fn cursor(conn: &Connection, consumer: &str) -> rusqlite::Result<Option<i64>> {
    conn.query_row(
        "SELECT last_seq FROM event_cursors WHERE consumer = ?1",
        [consumer],
        |r| r.get(0),
    )
    .optional()
}

/// Moves `consumer`'s cursor to `seq`. Call it in the transaction that
/// handled the events, so a failure leaves them to be handled again.
pub fn advance(conn: &Connection, consumer: &str, seq: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO event_cursors (consumer, last_seq) VALUES (?1, ?2)
         ON CONFLICT (consumer) DO UPDATE SET last_seq = max(last_seq, excluded.last_seq)",
        params![consumer, seq],
    )?;
    Ok(())
}

/// Forgets `consumer`, so it no longer holds back pruning.
pub fn drop_cursor(conn: &Connection, consumer: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM event_cursors WHERE consumer = ?1", [consumer])?;
    Ok(())
}

/// How many days signal events are kept.
pub fn retention_days(conn: &Connection) -> rusqlite::Result<i64> {
    Ok(conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            [RETENTION_KEY],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|v| v.parse().ok())
        .filter(|d| (1..=MAX_RETENTION_DAYS).contains(d))
        .unwrap_or(DEFAULT_RETENTION_DAYS))
}

/// Sets the retention; `false` when `days` is out of 1..=365.
pub fn set_retention_days(conn: &Connection, days: i64) -> rusqlite::Result<bool> {
    if !(1..=MAX_RETENTION_DAYS).contains(&days) {
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![RETENTION_KEY, days.to_string()],
    )?;
    Ok(true)
}

/// Deletes signal events older than the retention that every cursor has
/// passed. Change events are never deleted. Returns how many went.
pub fn prune(conn: &Connection, now: i64) -> rusqlite::Result<usize> {
    let before = now - retention_days(conn)? * DAY_MS;
    conn.execute(
        "DELETE FROM events
          WHERE class = 'signal' AND at < ?1
            AND seq <= coalesce((SELECT min(last_seq) FROM event_cursors), seq)",
        [before],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&conn).unwrap();
        // Without the seeded workflows' cursors: these tests set their own.
        conn.execute("DELETE FROM event_cursors", []).unwrap();
        conn
    }

    fn kinds(events: &[Stored]) -> Vec<&str> {
        events.iter().map(|e| e.kind.as_str()).collect()
    }

    #[test]
    fn a_published_event_reads_back_whole() {
        let conn = db();
        let ev = Event::change("product.linked", "products", "p1", ActorKind::Model)
            .by("gemma")
            .run("run1")
            .suggestion("s1")
            .before(json!({"ingredientId": null}))
            .after(json!({"ingredientId": "i1"}))
            .data(json!({"why": "likeness"}));
        let seq = publish(&conn, &ev, 42).unwrap();
        let got = since(&conn, 0, &[], 10).unwrap();
        assert_eq!(got.len(), 1);
        let e = &got[0];
        assert_eq!(e.seq, seq);
        assert_eq!(e.at, 42);
        assert_eq!(e.class, Class::Change);
        assert_eq!(e.subject_table.as_deref(), Some("products"));
        assert_eq!(e.subject_id.as_deref(), Some("p1"));
        assert_eq!(e.actor_kind, ActorKind::Model);
        assert_eq!(e.actor.as_deref(), Some("gemma"));
        assert_eq!(e.run_id.as_deref(), Some("run1"));
        assert_eq!(e.suggestion_id.as_deref(), Some("s1"));
        assert_eq!(e.after, Some(json!({"ingredientId": "i1"})));
        assert_eq!(e.data, Some(json!({"why": "likeness"})));
        assert_eq!(e.undone_at, None);
    }

    #[test]
    fn a_rolled_back_transaction_leaves_no_event() {
        let mut conn = db();
        let tx = conn.transaction().unwrap();
        publish(&tx, &Event::signal("receipt.read"), 1).unwrap();
        tx.rollback().unwrap();
        assert!(since(&conn, 0, &[], 10).unwrap().is_empty());
        assert_eq!(last_seq(&conn).unwrap(), 0);
    }

    #[test]
    fn events_come_in_seq_order_after_the_cursor_and_by_kind() {
        let conn = db();
        // Written out of time order: seq, not `at`, is the order.
        for (kind, at) in [("a.one", 30), ("b.two", 10), ("a.three", 20)] {
            publish(&conn, &Event::signal(kind), at).unwrap();
        }
        let all = since(&conn, 0, &[], 10).unwrap();
        assert_eq!(kinds(&all), ["a.one", "b.two", "a.three"]);
        assert!(all.windows(2).all(|w| w[0].seq < w[1].seq));
        assert_eq!(
            kinds(&since(&conn, all[0].seq, &[], 10).unwrap()),
            ["b.two", "a.three"]
        );
        assert_eq!(
            kinds(&since(&conn, 0, &["a.one", "a.three"], 10).unwrap()),
            ["a.one", "a.three"]
        );
        assert_eq!(kinds(&since(&conn, 0, &[], 1).unwrap()), ["a.one"]);
    }

    #[test]
    fn a_cursor_only_moves_forward() {
        let conn = db();
        assert_eq!(cursor(&conn, "w").unwrap(), None);
        advance(&conn, "w", 5).unwrap();
        advance(&conn, "w", 3).unwrap();
        assert_eq!(cursor(&conn, "w").unwrap(), Some(5));
        drop_cursor(&conn, "w").unwrap();
        assert_eq!(cursor(&conn, "w").unwrap(), None);
    }

    #[test]
    fn pruning_keeps_changes_recent_signals_and_what_a_cursor_has_not_passed() {
        let conn = db();
        let now = 100 * DAY_MS;
        let old = now - 31 * DAY_MS;
        let s1 = publish(&conn, &Event::signal("file.appeared"), old).unwrap();
        let s2 = publish(&conn, &Event::signal("file.appeared"), old).unwrap();
        publish(
            &conn,
            &Event::change("product.changed", "products", "p", ActorKind::User),
            old,
        )
        .unwrap();
        publish(&conn, &Event::signal("receipt.read"), now - DAY_MS).unwrap();

        // One consumer has handled only the first signal.
        advance(&conn, "slow", s1).unwrap();
        advance(&conn, "fast", s2).unwrap();
        assert_eq!(prune(&conn, now).unwrap(), 1);
        assert_eq!(
            kinds(&since(&conn, 0, &[], 10).unwrap()),
            ["file.appeared", "product.changed", "receipt.read"]
        );

        // Once it passes, the old signal goes; the change and the recent one stay.
        advance(&conn, "slow", s2).unwrap();
        assert_eq!(prune(&conn, now).unwrap(), 1);
        assert_eq!(
            kinds(&since(&conn, 0, &[], 10).unwrap()),
            ["product.changed", "receipt.read"]
        );
    }

    #[test]
    fn with_no_cursor_old_signals_go() {
        let conn = db();
        let now = 100 * DAY_MS;
        publish(&conn, &Event::signal("file.appeared"), now - 31 * DAY_MS).unwrap();
        assert_eq!(prune(&conn, now).unwrap(), 1);
    }

    #[test]
    fn retention_is_a_setting_within_a_year() {
        let conn = db();
        assert_eq!(retention_days(&conn).unwrap(), DEFAULT_RETENTION_DAYS);
        assert!(!set_retention_days(&conn, 0).unwrap());
        assert!(set_retention_days(&conn, 7).unwrap());
        assert_eq!(retention_days(&conn).unwrap(), 7);
        let now = 100 * DAY_MS;
        publish(&conn, &Event::signal("file.appeared"), now - 8 * DAY_MS).unwrap();
        assert_eq!(prune(&conn, now).unwrap(), 1);
    }

    #[tokio::test]
    async fn publishing_wakes_a_waiting_consumer() {
        let conn = db();
        let waiter = tokio::spawn(notified());
        // Let the waiter register before publishing.
        tokio::task::yield_now().await;
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        publish(&conn, &Event::signal("receipt.uploaded"), 1).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), waiter)
            .await
            .expect("woken")
            .unwrap();
    }
}
