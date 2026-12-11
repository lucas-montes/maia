//! Notes, with their tags and the voice clips the phone recorded for them.

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

/// A tag on a note.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NoteTag {
    pub id: String,
    pub name: String,
    /// ARGB, as the phone stores it; None when the tag has no color.
    pub color: Option<i64>,
}

/// A voice clip; its sound is served by the server at `/notes/audio/<id>`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: String,
    pub duration_ms: i64,
    pub created_at: i64,
}

/// A note, as the `notes` table stores it: the body is a column, and the
/// Markdown file in the notes folder is the server's copy of it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    pub title: String,
    pub body: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub tags: Vec<NoteTag>,
    pub clips: Vec<Clip>,
}

const COLUMNS: &str =
    "SELECT id, title, body, created_at, updated_at FROM notes WHERE deleted_at IS NULL";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Note> {
    Ok(Note {
        id: r.get(0)?,
        title: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
        body: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
        created_at: r.get(3)?,
        updated_at: r.get(4)?,
        tags: Vec::new(),
        clips: Vec::new(),
    })
}

fn attach(conn: &Connection, note: &mut Note) -> rusqlite::Result<()> {
    let mut tags = conn.prepare_cached(
        "SELECT t.id, t.name, t.color FROM note_tags nt JOIN tags t ON t.id = nt.tag_id \
         WHERE nt.note_id = ?1 AND t.deleted_at IS NULL ORDER BY t.sort_order, t.name",
    )?;
    note.tags = tags
        .query_map(params![note.id], |r| {
            Ok(NoteTag {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut clips = conn.prepare_cached(
        "SELECT id, duration_ms, created_at FROM note_audio \
         WHERE note_id = ?1 AND deleted_at IS NULL ORDER BY position, created_at",
    )?;
    note.clips = clips
        .query_map(params![note.id], |r| {
            Ok(Clip {
                id: r.get(0)?,
                duration_ms: r.get(1)?,
                created_at: r.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(())
}

/// The live notes, most recently changed first.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<Note>> {
    let mut stmt = conn.prepare(&format!("{COLUMNS} ORDER BY updated_at DESC"))?;
    let mut notes = stmt
        .query_map([], row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for note in &mut notes {
        attach(conn, note)?;
    }
    Ok(notes)
}

/// One live note, or None when there is none by that id.
pub fn get(conn: &Connection, id: &str) -> rusqlite::Result<Option<Note>> {
    let mut stmt = conn.prepare(&format!("{COLUMNS} AND id = ?1"))?;
    let Some(mut note) = stmt.query_map(params![id], row)?.next().transpose()? else {
        return Ok(None);
    };
    attach(conn, &mut note)?;
    Ok(Some(note))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A note comes with its live tags and clips; deleted notes, tags and clips
    /// stay out, and the tag counts count only live notes.
    #[test]
    fn notes_carry_their_live_tags_and_clips() {
        let dir = std::env::temp_dir().join(format!("maia-test-notes-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("maia.db");
        let pool = maia::db::init_db(&path).unwrap();
        {
            let conn = pool.get().unwrap();
            conn.execute_batch(
                "INSERT INTO notes (id, title, body, created_at, updated_at) VALUES ('n1', 'Trip', '# Porto', 1, 30);
                 INSERT INTO notes (id, title, body, created_at, updated_at) VALUES ('n2', 'Bread', 'Flour', 2, 20);
                 INSERT INTO notes (id, title, body, created_at, updated_at, deleted_at) VALUES ('n3', 'Gone', '', 3, 40, 41);
                 INSERT INTO tags (id, name, color, sort_order, created_at, updated_at) VALUES ('t1', 'Travel', 4282339765, 0, 1, 1);
                 INSERT INTO tags (id, name, sort_order, created_at, updated_at, deleted_at) VALUES ('t2', 'Old', 1, 1, 1, 5);
                 INSERT INTO note_tags (tag_id, note_id) VALUES ('t1', 'n1'), ('t2', 'n1'), ('t1', 'n3');
                 INSERT INTO note_audio (id, note_id, audio_path, duration_ms, position, created_at) VALUES ('a2', 'n1', '/x', 900, 1, 8);
                 INSERT INTO note_audio (id, note_id, audio_path, duration_ms, position, created_at) VALUES ('a1', 'n1', '/x', 42000, 0, 7);
                 INSERT INTO note_audio (id, note_id, audio_path, duration_ms, position, created_at, deleted_at) VALUES ('a3', 'n1', '/x', 1, 2, 9, 10);",
            )
            .unwrap();
        }
        let conn = crate::open_read_only(&path).unwrap();

        let all = list(&conn).unwrap();
        assert_eq!(
            all.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
            ["n1", "n2"]
        );
        assert_eq!(
            all[0].tags,
            [NoteTag {
                id: "t1".into(),
                name: "Travel".into(),
                color: Some(4282339765)
            }]
        );
        assert_eq!(
            all[0]
                .clips
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            ["a1", "a2"]
        );
        assert!(all[1].tags.is_empty() && all[1].clips.is_empty());

        let one = get(&conn, "n1").unwrap().unwrap();
        assert_eq!(
            (one.body.as_str(), one.clips[0].duration_ms),
            ("# Porto", 42000)
        );
        assert!(get(&conn, "n3").unwrap().is_none());

        let tags = crate::tasks::tags(&conn).unwrap();
        assert_eq!(tags.len(), 1);
        assert_eq!(
            (tags[0]["noteCount"].as_i64(), tags[0]["createdAt"].as_i64()),
            (Some(1), Some(1))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
