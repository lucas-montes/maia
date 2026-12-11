//! Mail synced from the connected Outlook and Gmail accounts.

use rusqlite::{Connection, OptionalExtension, Row, named_params, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::rows::table_exists;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    /// `google` or `microsoft`.
    pub provider: String,
    pub address: String,
    /// `connected`, or `reconnect` once the provider refuses the saved sign-in.
    pub status: String,
    pub last_sync_at: Option<i64>,
    pub last_error: Option<String>,
}

/// A Gmail label or an Outlook category. Not one of maia's tags.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Label {
    pub id: String,
    pub account_id: String,
    pub name: String,
    pub color: Option<String>,
}

/// A message as the list shows it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub account_id: String,
    pub thread_id: Option<String>,
    pub folder: String,
    pub from_name: Option<String>,
    pub from_address: Option<String>,
    pub subject: String,
    pub snippet: String,
    pub received_at: i64,
    pub is_read: bool,
    pub has_attachments: bool,
    pub label_ids: Vec<String>,
}

/// A message as its own page shows it.
///
/// The HTML body is left out on purpose: it is whatever the sender wrote, and
/// nothing may reach the webview before it is sanitized.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageDetail {
    #[serde(flatten)]
    pub message: Message,
    pub to: Value,
    pub cc: Value,
    pub body_text: Option<String>,
    pub has_html: bool,
    /// The body was downloaded. Until then a missing text means nothing.
    pub body_fetched: bool,
}

/// Which messages to list. An unset field does not filter.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MessageFilter {
    pub account_id: Option<String>,
    pub folder: Option<String>,
    pub label_id: Option<String>,
    /// Looked for in the sender, the subject, the snippet and a downloaded text.
    pub search: Option<String>,
    pub offset: u32,
}

/// Messages per page of [`messages`].
pub const PAGE: u32 = 100;

pub fn accounts(conn: &Connection) -> rusqlite::Result<Vec<Account>> {
    if !table_exists(conn, "mail_accounts") {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT id, provider, address, status, last_sync_at, last_error \
         FROM mail_accounts ORDER BY address, provider",
    )?;
    stmt.query_map([], |r| {
        Ok(Account {
            id: r.get(0)?,
            provider: r.get(1)?,
            address: r.get(2)?,
            status: r.get(3)?,
            last_sync_at: r.get(4)?,
            last_error: r.get(5)?,
        })
    })?
    .collect()
}

pub fn labels(conn: &Connection) -> rusqlite::Result<Vec<Label>> {
    if !table_exists(conn, "mail_labels") {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT id, account_id, name, color FROM mail_labels ORDER BY name COLLATE NOCASE, id",
    )?;
    stmt.query_map([], |r| {
        Ok(Label {
            id: r.get(0)?,
            account_id: r.get(1)?,
            name: r.get(2)?,
            color: r.get(3)?,
        })
    })?
    .collect()
}

const MESSAGE_COLUMNS: &str = "m.id, m.account_id, m.thread_id, m.folder, m.from_name, m.from_address, \
     m.subject, m.snippet, m.received_at, m.is_read, m.has_attachments, \
     (SELECT json_group_array(label_id) FROM mail_message_labels WHERE message_id = m.id)";

/// Columns in [`MESSAGE_COLUMNS`] order.
fn map_message(r: &Row<'_>) -> rusqlite::Result<Message> {
    Ok(Message {
        id: r.get(0)?,
        account_id: r.get(1)?,
        thread_id: r.get(2)?,
        folder: r.get(3)?,
        from_name: r.get(4)?,
        from_address: r.get(5)?,
        subject: r.get(6)?,
        snippet: r.get(7)?,
        received_at: r.get(8)?,
        is_read: r.get(9)?,
        has_attachments: r.get(10)?,
        label_ids: serde_json::from_str(&r.get::<_, String>(11)?).unwrap_or_default(),
    })
}

/// One page of messages, newest first.
pub fn messages(conn: &Connection, filter: &MessageFilter) -> rusqlite::Result<Vec<Message>> {
    if !table_exists(conn, "mail_messages") {
        return Ok(Vec::new());
    }
    let search = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(like_pattern);
    let mut stmt = conn.prepare(&format!(
        "SELECT {MESSAGE_COLUMNS} FROM mail_messages m \
         WHERE (:account IS NULL OR m.account_id = :account) \
           AND (:folder IS NULL OR m.folder = :folder) \
           AND (:label IS NULL OR EXISTS (SELECT 1 FROM mail_message_labels \
                                          WHERE message_id = m.id AND label_id = :label)) \
           AND (:search IS NULL \
                OR m.from_name LIKE :search ESCAPE '\\' OR m.from_address LIKE :search ESCAPE '\\' \
                OR m.subject LIKE :search ESCAPE '\\' OR m.snippet LIKE :search ESCAPE '\\' \
                OR m.body_text LIKE :search ESCAPE '\\') \
         ORDER BY m.received_at DESC, m.id DESC LIMIT :limit OFFSET :offset"
    ))?;
    stmt.query_map(
        named_params! {
            ":account": filter.account_id,
            ":folder": filter.folder,
            ":label": filter.label_id,
            ":search": search,
            ":limit": PAGE,
            ":offset": filter.offset,
        },
        map_message,
    )?
    .collect()
}

pub fn message(conn: &Connection, id: &str) -> rusqlite::Result<Option<MessageDetail>> {
    if !table_exists(conn, "mail_messages") {
        return Ok(None);
    }
    conn.query_row(
        &format!(
            "SELECT {MESSAGE_COLUMNS}, m.to_json, m.cc_json, m.body_text, \
                    m.body_html IS NOT NULL, m.body_fetched_at IS NOT NULL \
             FROM mail_messages m WHERE m.id = ?1"
        ),
        params![id],
        |r| {
            let people = |i| {
                r.get::<_, String>(i)
                    .map(|s| serde_json::from_str(&s).unwrap_or(Value::Null))
            };
            Ok(MessageDetail {
                message: map_message(r)?,
                to: people(12)?,
                cc: people(13)?,
                body_text: r.get(14)?,
                has_html: r.get(15)?,
                body_fetched: r.get(16)?,
            })
        },
    )
    .optional()
}

/// `text` anywhere, with the characters `LIKE` treats as wildcards escaped.
fn like_pattern(text: &str) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two accounts holding the same provider id, which only has to be unique
    /// within one.
    fn seeded() -> maia::db::DbPool {
        let pool = maia::db::init_memory().unwrap();
        pool.get()
            .unwrap()
            .execute_batch(
                "INSERT INTO mail_accounts (id, provider, address, created_at, updated_at) VALUES
                    ('g', 'google', 'a@example.com', 1, 1), ('o', 'microsoft', 'b@example.com', 1, 1);
                 INSERT INTO mail_messages (id, account_id, external_id, folder, from_name, to_json, subject,
                                            received_at, body_text, body_html, body_fetched_at, created_at, updated_at) VALUES
                    ('m1', 'g', 'x', 'inbox', 'Ana', '[{\"address\":\"a@example.com\"}]', '50% off', 10, 'hello', '<p>hello</p>', 5, 1, 1),
                    ('m2', 'g', 'y', 'trash', 'Ben', '[]', '500 off', 20, NULL, NULL, NULL, 1, 1),
                    ('m3', 'o', 'x', 'inbox', 'Cleo', '[]', 'Lunch', 30, NULL, NULL, NULL, 1, 1);
                 INSERT INTO mail_labels (id, account_id, external_id, name) VALUES ('l1', 'g', 'L', 'Shopping');
                 INSERT INTO mail_message_labels (message_id, label_id) VALUES ('m1', 'l1');",
            )
            .unwrap();
        pool
    }

    fn ids(conn: &Connection, filter: MessageFilter) -> Vec<String> {
        messages(conn, &filter)
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect()
    }

    #[test]
    fn messages_are_newest_first_and_every_filter_narrows() {
        let pool = seeded();
        let conn = pool.get().unwrap();
        let some = |s: &str| Some(s.to_string());
        assert_eq!(ids(&conn, MessageFilter::default()), ["m3", "m2", "m1"]);
        assert_eq!(
            ids(
                &conn,
                MessageFilter {
                    offset: 2,
                    ..Default::default()
                }
            ),
            ["m1"]
        );
        assert_eq!(
            ids(
                &conn,
                MessageFilter {
                    account_id: some("g"),
                    ..Default::default()
                }
            ),
            ["m2", "m1"]
        );
        assert_eq!(
            ids(
                &conn,
                MessageFilter {
                    folder: some("inbox"),
                    ..Default::default()
                }
            ),
            ["m3", "m1"]
        );
        assert_eq!(
            ids(
                &conn,
                MessageFilter {
                    label_id: some("l1"),
                    ..Default::default()
                }
            ),
            ["m1"]
        );
        assert_eq!(
            ids(
                &conn,
                MessageFilter {
                    search: some("HELLO"),
                    ..Default::default()
                }
            ),
            ["m1"]
        );
        // `%` is a character to look for, not a wildcard; blank is no search.
        assert_eq!(
            ids(
                &conn,
                MessageFilter {
                    search: some("50% off"),
                    ..Default::default()
                }
            ),
            ["m1"]
        );
        assert_eq!(
            ids(
                &conn,
                MessageFilter {
                    search: some("  "),
                    ..Default::default()
                }
            )
            .len(),
            3
        );
    }

    #[test]
    fn a_message_never_carries_its_raw_html() {
        let pool = seeded();
        let conn = pool.get().unwrap();
        let json = serde_json::to_value(message(&conn, "m1").unwrap().unwrap()).unwrap();
        assert_eq!(json["subject"], "50% off");
        assert_eq!(json["labelIds"][0], "l1");
        assert_eq!(json["to"][0]["address"], "a@example.com");
        assert_eq!(json["bodyText"], "hello");
        assert_eq!(json["hasHtml"], true);
        assert!(!json.to_string().contains("<p>"));
        assert!(!message(&conn, "m2").unwrap().unwrap().body_fetched);
    }
}
