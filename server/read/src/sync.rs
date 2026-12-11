//! When each source maia syncs with last did.

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;

use crate::mail::{self, Account};
use crate::rows::table_exists;

/// Times are epoch milliseconds.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Times {
    /// A phone finished a sync.
    pub phone: Option<i64>,
    pub trading212: Feed,
    pub mail: Vec<Account>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Feed {
    pub last_at: Option<i64>,
    pub error: Option<String>,
}

pub fn times(conn: &Connection) -> rusqlite::Result<Times> {
    // A server from before v26 has not made the table.
    let phone = if table_exists(conn, "phone_sync") {
        conn.query_row("SELECT last_at FROM phone_sync", [], |r| r.get(0))
            .optional()?
    } else {
        None
    };
    let trading212 = conn
        .query_row(
            "SELECT last_synced_at, last_error FROM statement_feeds WHERE provider = 'trading212'",
            [],
            |r| {
                Ok(Feed {
                    last_at: r.get(0)?,
                    error: r.get(1)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default();
    Ok(Times {
        phone,
        trading212,
        mail: mail::accounts(conn)?,
    })
}
