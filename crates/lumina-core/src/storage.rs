//! Bundled SQLite storage for playback history, resume positions and queues.
//!
//! Uses `rusqlite` with the `bundled` feature so no system SQLite version is
//! required on any target platform (Linux, Windows, macOS, HarmonyOS NEXT).

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

use crate::backend::{CoreError, MediaSource};
use crate::playlist::PlaylistItem;

/// Reserved playlist name holding the queue persisted on exit.
pub(crate) const SAVED_QUEUE_NAME: &str = "__lumina_saved_queue__";
/// `app_state` key for the saved queue cursor.
const QUEUE_CURSOR_KEY: &str = "saved_queue.current_index";
/// Current schema version stored in `PRAGMA user_version`.
const SCHEMA_VERSION: i64 = 2;

/// Persisted resume data for a media source.
#[derive(Debug, Clone, PartialEq)]
pub struct ResumeEntry {
    pub uri: String,
    pub title: String,
    pub duration_secs: f64,
    pub position_secs: f64,
    pub audio_track: Option<i64>,
    pub subtitle_track: Option<i64>,
    pub secondary_subtitle_track: Option<i64>,
}

/// Row shown in the History tab of the sidebar.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    pub uri: String,
    pub title: String,
    pub duration_secs: f64,
    pub position_secs: f64,
    pub audio_track: Option<i64>,
    pub subtitle_track: Option<i64>,
    pub secondary_subtitle_track: Option<i64>,
    pub play_count: u32,
    /// Unix timestamp in milliseconds of the last activity.
    pub updated_at: i64,
}

impl HistoryEntry {
    /// Resume progress as a fraction in `0.0..=1.0`.
    pub fn progress(&self) -> f32 {
        if self.duration_secs > 0.0 && self.position_secs > 0.0 {
            (self.position_secs / self.duration_secs).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }

    /// Convert the stored URI back into a playable source.
    pub fn source(&self) -> MediaSource {
        MediaSource::from_storage_uri(&self.uri)
    }
}

/// Saved user playlist summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistRecord {
    pub id: i64,
    pub name: String,
    pub item_count: u32,
    pub updated_at: i64,
}

/// Persisted timestamp bookmark for a media source.
#[derive(Debug, Clone, PartialEq)]
pub struct Bookmark {
    pub id: i64,
    pub uri: String,
    pub position_secs: f64,
    pub label: String,
    pub created_at: i64,
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Handle to the SQLite library database (`$XDG_DATA_HOME/lumina-player/library.db`).
pub struct LibraryDb {
    conn: Connection,
}

impl LibraryDb {
    /// Open (creating if necessary) the database at `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, CoreError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let db = Self { conn };
        db.init()?;
        Ok(db)
    }

    /// Open a transient in-memory database (tests, previews).
    pub fn open_in_memory() -> Result<Self, CoreError> {
        let conn = Connection::open_in_memory()?;
        let db = Self { conn };
        db.init()?;
        Ok(db)
    }

    fn init(&self) -> Result<(), CoreError> {
        self.conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        let version: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version < 1 {
            self.conn.execute_batch(
                r#"
                BEGIN;
                CREATE TABLE IF NOT EXISTS playback_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL NOT NULL DEFAULT 0.0,
                    last_position_secs REAL NOT NULL DEFAULT 0.0,
                    last_audio_track INTEGER,
                    last_sub_track INTEGER,
                    last_secondary_sub_track INTEGER,
                    play_count INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS playlists (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL UNIQUE,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS playlist_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                    position INTEGER NOT NULL,
                    uri TEXT NOT NULL,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL
                );
                CREATE INDEX IF NOT EXISTS idx_playlist_items_playlist
                    ON playlist_items(playlist_id, position);
                CREATE TABLE IF NOT EXISTS app_state (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );
                PRAGMA user_version = 1;
                COMMIT;
                "#,
            )?;
        }
        if version < SCHEMA_VERSION {
            self.conn.execute_batch(
                r#"
                BEGIN;
                CREATE TABLE IF NOT EXISTS bookmarks (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL,
                    position_secs REAL NOT NULL,
                    label TEXT NOT NULL DEFAULT '',
                    created_at INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_bookmarks_uri_pos
                    ON bookmarks(uri, position_secs);
                PRAGMA user_version = 2;
                COMMIT;
                "#,
            )?;
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // History & resume
    // ------------------------------------------------------------------

    /// Record that playback of `uri` started. Increments `play_count` and
    /// updates the title/duration while preserving the resume position.
    pub fn record_play(&self, uri: &str, title: &str, duration_secs: f64) -> Result<(), CoreError> {
        let now = now_millis();
        self.conn.execute(
            r#"
            INSERT INTO playback_history (uri, title, duration_secs, play_count, updated_at)
            VALUES (?1, ?2, ?3, 1, ?4)
            ON CONFLICT(uri) DO UPDATE SET
                title = CASE WHEN excluded.title <> '' THEN excluded.title ELSE playback_history.title END,
                duration_secs = CASE WHEN excluded.duration_secs > 0.0 THEN excluded.duration_secs ELSE playback_history.duration_secs END,
                play_count = playback_history.play_count + 1,
                updated_at = excluded.updated_at
            "#,
            params![uri, title, duration_secs.max(0.0), now],
        )?;
        Ok(())
    }

    /// Create or update the history row and store the playback position and
    /// preferred track selection. Called every 5 seconds and on pause/switch/exit.
    #[allow(clippy::too_many_arguments)]
    pub fn save_position(
        &self,
        uri: &str,
        title: &str,
        position_secs: f64,
        duration_secs: f64,
        audio_track: Option<i64>,
        subtitle_track: Option<i64>,
        secondary_subtitle_track: Option<i64>,
    ) -> Result<(), CoreError> {
        let now = now_millis();
        let position = if position_secs.is_finite() {
            position_secs.max(0.0)
        } else {
            0.0
        };
        let duration = if duration_secs.is_finite() {
            duration_secs.max(0.0)
        } else {
            0.0
        };
        self.conn.execute(
            r#"
            INSERT INTO playback_history (
                uri, title, duration_secs, last_position_secs,
                last_audio_track, last_sub_track, last_secondary_sub_track,
                play_count, updated_at
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8)
            ON CONFLICT(uri) DO UPDATE SET
                title = CASE WHEN excluded.title <> '' THEN excluded.title ELSE playback_history.title END,
                duration_secs = CASE WHEN excluded.duration_secs > 0.0 THEN excluded.duration_secs ELSE playback_history.duration_secs END,
                last_position_secs = excluded.last_position_secs,
                last_audio_track = excluded.last_audio_track,
                last_sub_track = excluded.last_sub_track,
                last_secondary_sub_track = excluded.last_secondary_sub_track,
                updated_at = excluded.updated_at
            "#,
            params![
                uri,
                title,
                duration,
                position,
                audio_track,
                subtitle_track,
                secondary_subtitle_track,
                now
            ],
        )?;
        Ok(())
    }

    /// Fetch the stored resume entry for `uri`.
    pub fn get_resume(&self, uri: &str) -> Result<Option<ResumeEntry>, CoreError> {
        let entry = self
            .conn
            .query_row(
                r#"
                SELECT uri, title, duration_secs, last_position_secs,
                       last_audio_track, last_sub_track, last_secondary_sub_track
                FROM playback_history WHERE uri = ?1
                "#,
                params![uri],
                |row| {
                    Ok(ResumeEntry {
                        uri: row.get(0)?,
                        title: row.get(1)?,
                        duration_secs: row.get(2)?,
                        position_secs: row.get(3)?,
                        audio_track: row.get(4)?,
                        subtitle_track: row.get(5)?,
                        secondary_subtitle_track: row.get(6)?,
                    })
                },
            )
            .optional()?;
        Ok(entry)
    }

    /// Convenience accessor returning only the stored position.
    pub fn resume_position(&self, uri: &str) -> Result<Option<f64>, CoreError> {
        Ok(self.get_resume(uri)?.map(|entry| entry.position_secs))
    }

    /// Most recently played entries first.
    pub fn history(&self, limit: usize) -> Result<Vec<HistoryEntry>, CoreError> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT uri, title, duration_secs, last_position_secs,
                   last_audio_track, last_sub_track, last_secondary_sub_track,
                   play_count, updated_at
            FROM playback_history
            ORDER BY updated_at DESC, id DESC
            LIMIT ?1
            "#,
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok(HistoryEntry {
                uri: row.get(0)?,
                title: row.get(1)?,
                duration_secs: row.get(2)?,
                position_secs: row.get(3)?,
                audio_track: row.get(4)?,
                subtitle_track: row.get(5)?,
                secondary_subtitle_track: row.get(6)?,
                play_count: row.get::<_, i64>(7)?.max(0) as u32,
                updated_at: row.get(8)?,
            })
        })?;
        let entries = rows.collect::<Result<Vec<_>, _>>()?;
        Ok(entries)
    }

    /// Remove one history entry. Returns true when a row was deleted.
    pub fn delete_history(&self, uri: &str) -> Result<bool, CoreError> {
        let changed = self
            .conn
            .execute("DELETE FROM playback_history WHERE uri = ?1", params![uri])?;
        Ok(changed > 0)
    }

    /// Remove all history entries.
    pub fn clear_history(&self) -> Result<(), CoreError> {
        self.conn.execute("DELETE FROM playback_history", [])?;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Saved queue (last session)
    // ------------------------------------------------------------------

    /// Persist the current queue and cursor so the next launch restores it.
    pub fn save_queue(
        &mut self,
        items: &[PlaylistItem],
        current_index: Option<usize>,
    ) -> Result<(), CoreError> {
        let tx = self.conn.transaction()?;
        let now = now_millis();
        tx.execute(
            "INSERT INTO playlists (name, updated_at) VALUES (?1, ?2)
             ON CONFLICT(name) DO UPDATE SET updated_at = excluded.updated_at",
            params![SAVED_QUEUE_NAME, now],
        )?;
        let playlist_id: i64 = tx.query_row(
            "SELECT id FROM playlists WHERE name = ?1",
            params![SAVED_QUEUE_NAME],
            |row| row.get(0),
        )?;
        tx.execute(
            "DELETE FROM playlist_items WHERE playlist_id = ?1",
            params![playlist_id],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO playlist_items (playlist_id, position, uri, title, duration_secs)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for (position, item) in items.iter().enumerate() {
                stmt.execute(params![
                    playlist_id,
                    position as i64,
                    item.source.storage_uri(),
                    item.title,
                    item.duration_secs
                ])?;
            }
        }
        match current_index {
            Some(index) if index < items.len() => {
                tx.execute(
                    "INSERT INTO app_state (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![QUEUE_CURSOR_KEY, index.to_string()],
                )?;
            }
            _ => {
                tx.execute(
                    "DELETE FROM app_state WHERE key = ?1",
                    params![QUEUE_CURSOR_KEY],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Restore the queue persisted by [`LibraryDb::save_queue`].
    pub fn load_queue(&self) -> Result<(Vec<PlaylistItem>, Option<usize>), CoreError> {
        let Some(playlist_id) = self
            .conn
            .query_row(
                "SELECT id FROM playlists WHERE name = ?1",
                params![SAVED_QUEUE_NAME],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
        else {
            return Ok((Vec::new(), None));
        };
        let mut stmt = self.conn.prepare(
            "SELECT uri, title, duration_secs FROM playlist_items
             WHERE playlist_id = ?1 ORDER BY position ASC, id ASC",
        )?;
        let items = stmt
            .query_map(params![playlist_id], |row| {
                let uri: String = row.get(0)?;
                let title: String = row.get(1)?;
                let duration: Option<f64> = row.get(2)?;
                Ok(PlaylistItem {
                    source: MediaSource::from_storage_uri(&uri),
                    title,
                    duration_secs: duration,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let cursor = self
            .conn
            .query_row(
                "SELECT value FROM app_state WHERE key = ?1",
                params![QUEUE_CURSOR_KEY],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|index| *index < items.len());
        Ok((items, cursor))
    }

    // ------------------------------------------------------------------
    // User playlists
    // ------------------------------------------------------------------

    /// Create (or fetch) a named playlist.
    pub fn create_playlist(&self, name: &str) -> Result<i64, CoreError> {
        let now = now_millis();
        self.conn.execute(
            "INSERT INTO playlists (name, updated_at) VALUES (?1, ?2)
             ON CONFLICT(name) DO UPDATE SET updated_at = excluded.updated_at",
            params![name, now],
        )?;
        let id = self.conn.query_row(
            "SELECT id FROM playlists WHERE name = ?1",
            params![name],
            |row| row.get(0),
        )?;
        Ok(id)
    }

    /// List user playlists (excluding the internal saved queue).
    pub fn list_playlists(&self) -> Result<Vec<PlaylistRecord>, CoreError> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT p.id, p.name, p.updated_at, COUNT(i.id)
            FROM playlists p
            LEFT JOIN playlist_items i ON i.playlist_id = p.id
            WHERE p.name <> ?1
            GROUP BY p.id
            ORDER BY p.updated_at DESC, p.id DESC
            "#,
        )?;
        let rows = stmt.query_map(params![SAVED_QUEUE_NAME], |row| {
            Ok(PlaylistRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                updated_at: row.get(2)?,
                item_count: row.get::<_, i64>(3)?.max(0) as u32,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Append an item to a playlist.
    pub fn add_playlist_item(
        &self,
        playlist_id: i64,
        item: &PlaylistItem,
    ) -> Result<(), CoreError> {
        let next_position: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(position) + 1, 0) FROM playlist_items WHERE playlist_id = ?1",
            params![playlist_id],
            |row| row.get(0),
        )?;
        self.conn.execute(
            "INSERT INTO playlist_items (playlist_id, position, uri, title, duration_secs)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                playlist_id,
                next_position,
                item.source.storage_uri(),
                item.title,
                item.duration_secs
            ],
        )?;
        self.conn.execute(
            "UPDATE playlists SET updated_at = MAX(?1, updated_at + 1) WHERE id = ?2",
            params![now_millis(), playlist_id],
        )?;
        Ok(())
    }

    /// Load the items of a user playlist in order.
    pub fn playlist_items(&self, playlist_id: i64) -> Result<Vec<PlaylistItem>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT uri, title, duration_secs FROM playlist_items
             WHERE playlist_id = ?1 ORDER BY position ASC, id ASC",
        )?;
        let items = stmt
            .query_map(params![playlist_id], |row| {
                let uri: String = row.get(0)?;
                Ok(PlaylistItem {
                    source: MediaSource::from_storage_uri(&uri),
                    title: row.get(1)?,
                    duration_secs: row.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(items)
    }

    /// Rename a user playlist. Rejects empty/whitespace names and the reserved
    /// saved-queue name.
    pub fn rename_playlist(&self, playlist_id: i64, new_name: &str) -> Result<bool, CoreError> {
        let new_name = new_name.trim();
        if new_name.is_empty() || new_name == SAVED_QUEUE_NAME {
            return Ok(false);
        }
        let changed = self.conn.execute(
            "UPDATE playlists SET name = ?1, updated_at = MAX(?2, updated_at + 1)
             WHERE id = ?3 AND name <> ?4",
            params![new_name, now_millis(), playlist_id, SAVED_QUEUE_NAME],
        )?;
        Ok(changed > 0)
    }

    /// Transactionally replace all entries of a playlist and bump its timestamp.
    pub fn replace_playlist_items(
        &mut self,
        playlist_id: i64,
        items: &[PlaylistItem],
    ) -> Result<(), CoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM playlist_items WHERE playlist_id = ?1",
            params![playlist_id],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO playlist_items (playlist_id, position, uri, title, duration_secs)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for (position, item) in items.iter().enumerate() {
                stmt.execute(params![
                    playlist_id,
                    position as i64,
                    item.source.storage_uri(),
                    item.title,
                    item.duration_secs
                ])?;
            }
        }
        tx.execute(
            "UPDATE playlists SET updated_at = MAX(?1, updated_at + 1) WHERE id = ?2",
            params![now_millis(), playlist_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Remove the item at `position` and compact the remaining positions.
    pub fn remove_playlist_item(
        &self,
        playlist_id: i64,
        position: usize,
    ) -> Result<bool, CoreError> {
        let tx = self.conn.unchecked_transaction()?;
        let target_id: Option<i64> = tx
            .query_row(
                "SELECT id FROM playlist_items
                 WHERE playlist_id = ?1 AND position = ?2
                 ORDER BY id LIMIT 1",
                params![playlist_id, position as i64],
                |row| row.get(0),
            )
            .optional()?;
        let Some(target_id) = target_id else {
            return Ok(false);
        };
        tx.execute(
            "DELETE FROM playlist_items WHERE id = ?1",
            params![target_id],
        )?;
        let remaining: Vec<i64> = {
            let mut stmt = tx.prepare(
                "SELECT id FROM playlist_items
                 WHERE playlist_id = ?1 ORDER BY position ASC, id ASC",
            )?;
            let rows = stmt.query_map(params![playlist_id], |row| row.get(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        {
            let mut stmt = tx.prepare("UPDATE playlist_items SET position = ?1 WHERE id = ?2")?;
            for (position, id) in remaining.iter().enumerate() {
                stmt.execute(params![position as i64, id])?;
            }
        }
        tx.execute(
            "UPDATE playlists SET updated_at = MAX(?1, updated_at + 1) WHERE id = ?2",
            params![now_millis(), playlist_id],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Delete a user playlist (the reserved saved queue cannot be deleted).
    pub fn delete_playlist(&self, playlist_id: i64) -> Result<bool, CoreError> {
        let changed = self.conn.execute(
            "DELETE FROM playlists WHERE id = ?1 AND name <> ?2",
            params![playlist_id, SAVED_QUEUE_NAME],
        )?;
        Ok(changed > 0)
    }

    // ------------------------------------------------------------------
    // Timestamp bookmarks
    // ------------------------------------------------------------------

    /// Add a timestamp bookmark for `uri` and return the inserted row.
    pub fn add_bookmark(
        &self,
        uri: &str,
        position_secs: f64,
        label: &str,
    ) -> Result<Bookmark, CoreError> {
        let position = if position_secs.is_finite() {
            position_secs.max(0.0)
        } else {
            0.0
        };
        let now = now_millis();
        self.conn.execute(
            "INSERT INTO bookmarks (uri, position_secs, label, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![uri, position, label, now],
        )?;
        let id = self.conn.last_insert_rowid();
        Ok(Bookmark {
            id,
            uri: uri.to_string(),
            position_secs: position,
            label: label.to_string(),
            created_at: now,
        })
    }

    /// List bookmarks for `uri`, ordered by timestamp then insertion order.
    pub fn list_bookmarks(&self, uri: &str) -> Result<Vec<Bookmark>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, uri, position_secs, label, created_at
             FROM bookmarks WHERE uri = ?1
             ORDER BY position_secs ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![uri], |row| {
            Ok(Bookmark {
                id: row.get(0)?,
                uri: row.get(1)?,
                position_secs: row.get(2)?,
                label: row.get(3)?,
                created_at: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Change the label of an existing bookmark.
    pub fn rename_bookmark(&self, id: i64, label: &str) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE bookmarks SET label = ?1 WHERE id = ?2",
            params![label, id],
        )?;
        Ok(())
    }

    /// Delete a bookmark by id.
    pub fn delete_bookmark(&self, id: i64) -> Result<(), CoreError> {
        self.conn
            .execute("DELETE FROM bookmarks WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Remove all bookmarks associated with `uri`.
    pub fn clear_bookmarks(&self, uri: &str) -> Result<(), CoreError> {
        self.conn
            .execute("DELETE FROM bookmarks WHERE uri = ?1", params![uri])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_database_has_no_history_or_queue() {
        let db = LibraryDb::open_in_memory().unwrap();
        assert!(db.history(10).unwrap().is_empty());
        assert!(db.get_resume("/nope").unwrap().is_none());
        let (items, cursor) = db.load_queue().unwrap();
        assert!(items.is_empty());
        assert_eq!(cursor, None);
        assert!(db.list_playlists().unwrap().is_empty());
    }

    #[test]
    fn record_play_increments_count_and_preserves_position() {
        let db = LibraryDb::open_in_memory().unwrap();
        db.record_play("/a.mp4", "a.mp4", 120.0).unwrap();
        db.save_position("/a.mp4", "a.mp4", 42.5, 120.0, Some(2), Some(5), Some(1))
            .unwrap();
        db.record_play("/a.mp4", "a.mp4", 120.0).unwrap();

        let entry = db.get_resume("/a.mp4").unwrap().unwrap();
        assert_eq!(entry.title, "a.mp4");
        assert_eq!(entry.duration_secs, 120.0);
        assert_eq!(entry.position_secs, 42.5);
        assert_eq!(entry.audio_track, Some(2));
        assert_eq!(entry.subtitle_track, Some(5));
        assert_eq!(entry.secondary_subtitle_track, Some(1));

        let history = db.history(10).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].play_count, 2);
        assert_eq!(history[0].position_secs, 42.5);
        assert!((history[0].progress() - 0.354).abs() < 0.01);
    }

    #[test]
    fn save_position_creates_row_when_missing_and_switching_clears_tracks() {
        let db = LibraryDb::open_in_memory().unwrap();
        db.save_position("/b.mkv", "b.mkv", 10.0, 300.0, Some(1), None, None)
            .unwrap();
        let entry = db.get_resume("/b.mkv").unwrap().unwrap();
        assert_eq!(entry.position_secs, 10.0);
        assert_eq!(entry.audio_track, Some(1));
        assert_eq!(entry.subtitle_track, None);

        db.save_position("/b.mkv", "b.mkv", 15.0, 300.0, Some(2), Some(3), None)
            .unwrap();
        let entry = db.get_resume("/b.mkv").unwrap().unwrap();
        assert_eq!(entry.audio_track, Some(2));
        assert_eq!(entry.subtitle_track, Some(3));
        // Duration is retained if a later tick reports an unknown duration.
        db.save_position("/b.mkv", "b.mkv", 20.0, 0.0, Some(2), Some(3), None)
            .unwrap();
        let entry = db.get_resume("/b.mkv").unwrap().unwrap();
        assert_eq!(entry.duration_secs, 300.0);
        assert_eq!(entry.position_secs, 20.0);
    }

    #[test]
    fn history_orders_most_recent_first_and_supports_limits() {
        let db = LibraryDb::open_in_memory().unwrap();
        db.record_play("/first.mp4", "first.mp4", 60.0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        db.record_play("/second.mp4", "second.mp4", 90.0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        db.record_play("/third.mp4", "third.mp4", 30.0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        // Replaying the oldest entry moves it back to the top.
        db.record_play("/first.mp4", "first.mp4", 60.0).unwrap();

        let titles: Vec<String> = db
            .history(10)
            .unwrap()
            .into_iter()
            .map(|entry| entry.title)
            .collect();
        assert_eq!(titles, vec!["first.mp4", "third.mp4", "second.mp4"]);
        assert_eq!(db.history(2).unwrap().len(), 2);

        assert!(db.delete_history("/third.mp4").unwrap());
        assert!(!db.delete_history("/third.mp4").unwrap());
        assert_eq!(db.history(10).unwrap().len(), 2);
        db.clear_history().unwrap();
        assert!(db.history(10).unwrap().is_empty());
    }

    #[test]
    fn history_entries_round_trip_sources() {
        let db = LibraryDb::open_in_memory().unwrap();
        db.record_play("/media/film.mkv", "film.mkv", 100.0)
            .unwrap();
        db.record_play("https://example.com/live.m3u8", "live.m3u8", 0.0)
            .unwrap();
        let history = db.history(10).unwrap();
        let sources: Vec<MediaSource> = history.iter().map(HistoryEntry::source).collect();
        assert!(sources.contains(&MediaSource::LocalPath("/media/film.mkv".into())));
        assert!(sources.contains(&MediaSource::Uri("https://example.com/live.m3u8".into())));
        // Unknown durations never divide by zero.
        assert_eq!(history[0].progress(), 0.0);
    }

    #[test]
    fn queue_save_and_restore_round_trip() {
        let mut db = LibraryDb::open_in_memory().unwrap();
        let items = vec![
            PlaylistItem::with_title(MediaSource::LocalPath("/media/a.mp4".into()), "a.mp4"),
            PlaylistItem::with_title(
                MediaSource::Uri("https://example.com/b.m3u8".into()),
                "b.m3u8",
            ),
        ];
        db.save_queue(&items, Some(1)).unwrap();
        let (loaded, cursor) = db.load_queue().unwrap();
        assert_eq!(loaded.len(), 2);
        assert_eq!(
            loaded[0].source,
            MediaSource::LocalPath("/media/a.mp4".into())
        );
        assert_eq!(
            loaded[1].source,
            MediaSource::Uri("https://example.com/b.m3u8".into())
        );
        assert_eq!(loaded[1].title, "b.m3u8");
        assert_eq!(cursor, Some(1));

        // Saving a new queue replaces the old one completely.
        db.save_queue(&items[..1], Some(0)).unwrap();
        let (loaded, cursor) = db.load_queue().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(cursor, Some(0));

        // Empty queue clears the cursor and items.
        db.save_queue(&[], None).unwrap();
        let (loaded, cursor) = db.load_queue().unwrap();
        assert!(loaded.is_empty());
        assert_eq!(cursor, None);
    }

    #[test]
    fn saved_queue_does_not_leak_into_user_playlists() {
        let mut db = LibraryDb::open_in_memory().unwrap();
        db.save_queue(
            &[PlaylistItem::new(MediaSource::LocalPath("/a.mp4".into()))],
            Some(0),
        )
        .unwrap();
        let id = db.create_playlist("Favorites").unwrap();
        db.add_playlist_item(
            id,
            &PlaylistItem::new(MediaSource::LocalPath("/fav.flac".into())),
        )
        .unwrap();
        db.add_playlist_item(
            id,
            &PlaylistItem::new(MediaSource::LocalPath("/fav2.flac".into())),
        )
        .unwrap();

        let lists = db.list_playlists().unwrap();
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].name, "Favorites");
        assert_eq!(lists[0].item_count, 2);
        let items = db.playlist_items(id).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "fav.flac");
        assert_eq!(items[1].title, "fav2.flac");

        assert!(db.delete_playlist(id).unwrap());
        assert!(!db.delete_playlist(id).unwrap());
        assert!(db.list_playlists().unwrap().is_empty());
    }

    #[test]
    fn rename_replace_and_remove_playlist_items_with_reserved_protection() {
        let mut db = LibraryDb::open_in_memory().unwrap();
        let id = db.create_playlist("Road Trip").unwrap();
        let items = vec![
            PlaylistItem::with_title(MediaSource::LocalPath("/a.mp4".into()), "A"),
            PlaylistItem::with_title(MediaSource::Uri("https://x/b".into()), "B"),
            PlaylistItem::with_title(MediaSource::LocalPath("/c.mp4".into()), "C"),
        ];
        db.replace_playlist_items(id, &items).unwrap();
        let loaded = db.playlist_items(id).unwrap();
        assert_eq!(loaded.len(), 3);
        assert_eq!(loaded[1].title, "B");

        let replaced = vec![
            PlaylistItem::with_title(MediaSource::LocalPath("/x.mp4".into()), "X"),
            PlaylistItem::with_title(MediaSource::LocalPath("/y.mp4".into()), "Y"),
            PlaylistItem::with_title(MediaSource::LocalPath("/z.mp4".into()), "Z"),
        ];
        db.replace_playlist_items(id, &replaced).unwrap();
        let loaded = db.playlist_items(id).unwrap();
        assert_eq!(
            loaded.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["X", "Y", "Z"]
        );

        assert!(!db.rename_playlist(id, "   ").unwrap());
        assert!(!db.rename_playlist(id, SAVED_QUEUE_NAME).unwrap());
        assert!(db.rename_playlist(id, "  Summer Mix  ").unwrap());
        let lists = db.list_playlists().unwrap();
        assert_eq!(lists[0].name, "Summer Mix");
        assert!(!db.rename_playlist(9999, "Missing").unwrap());

        // Removing a middle entry compacts the remaining positions.
        assert!(db.remove_playlist_item(id, 1).unwrap());
        let loaded = db.playlist_items(id).unwrap();
        assert_eq!(
            loaded.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["X", "Z"]
        );
        assert!(!db.remove_playlist_item(id, 9).unwrap());
        // Appending after removal continues from compacted positions.
        db.add_playlist_item(
            id,
            &PlaylistItem::with_title(MediaSource::LocalPath("/w.mp4".into()), "W"),
        )
        .unwrap();
        let loaded = db.playlist_items(id).unwrap();
        assert_eq!(
            loaded.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["X", "Z", "W"]
        );

        // The reserved saved queue cannot be renamed or deleted.
        let reserved_id = db.create_playlist(SAVED_QUEUE_NAME).unwrap();
        assert!(!db.rename_playlist(reserved_id, "Hijack").unwrap());
        assert!(!db.delete_playlist(reserved_id).unwrap());
    }

    #[test]
    fn bookmarks_crud_and_ordering() {
        let db = LibraryDb::open_in_memory().unwrap();
        let first = db.add_bookmark("/movie.mkv", 90.0, "Act II").unwrap();
        let second = db.add_bookmark("/movie.mkv", 12.5, "Intro").unwrap();
        let _other = db.add_bookmark("/other.mkv", 5.0, "Other").unwrap();
        assert!(first.id > 0);
        assert_eq!(first.uri, "/movie.mkv");
        assert_eq!(first.position_secs, 90.0);
        assert_eq!(first.label, "Act II");
        assert!(first.created_at > 0);

        let listed = db.list_bookmarks("/movie.mkv").unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].label, "Intro");
        assert_eq!(listed[1].label, "Act II");
        assert_eq!(listed[0].position_secs, 12.5);

        db.rename_bookmark(second.id, "Opening").unwrap();
        let listed = db.list_bookmarks("/movie.mkv").unwrap();
        assert_eq!(listed[0].label, "Opening");

        db.delete_bookmark(first.id).unwrap();
        let listed = db.list_bookmarks("/movie.mkv").unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, second.id);

        db.clear_bookmarks("/movie.mkv").unwrap();
        assert!(db.list_bookmarks("/movie.mkv").unwrap().is_empty());
        assert_eq!(db.list_bookmarks("/other.mkv").unwrap().len(), 1);

        // Invalid positions are clamped to zero.
        let clamped = db.add_bookmark("/x.mp4", f64::NAN, "").unwrap();
        assert_eq!(clamped.position_secs, 0.0);
    }

    #[test]
    fn schema_v1_migrates_to_v2_preserving_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                r#"
                BEGIN;
                CREATE TABLE playback_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL NOT NULL DEFAULT 0.0,
                    last_position_secs REAL NOT NULL DEFAULT 0.0,
                    last_audio_track INTEGER,
                    last_sub_track INTEGER,
                    last_secondary_sub_track INTEGER,
                    play_count INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE playlists (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL UNIQUE,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE playlist_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                    position INTEGER NOT NULL,
                    uri TEXT NOT NULL,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL
                );
                CREATE TABLE app_state (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );
                INSERT INTO playback_history
                    (uri, title, duration_secs, last_position_secs, play_count, updated_at)
                VALUES ('/old.mp4', 'old.mp4', 100.0, 42.0, 3, 1700000000000);
                PRAGMA user_version = 1;
                COMMIT;
                "#,
            )
            .unwrap();
        }

        let db = LibraryDb::open(&path).unwrap();
        let version: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 2);
        let table_count: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'bookmarks'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(table_count, 1);
        assert_eq!(db.resume_position("/old.mp4").unwrap(), Some(42.0));
        let bookmark = db.add_bookmark("/old.mp4", 20.0, "Chapter").unwrap();
        assert_eq!(bookmark.position_secs, 20.0);
        assert_eq!(db.list_bookmarks("/old.mp4").unwrap().len(), 1);

        // Reopening a v2 database is idempotent.
        drop(db);
        let db = LibraryDb::open(&path).unwrap();
        assert_eq!(db.list_bookmarks("/old.mp4").unwrap().len(), 1);
    }

    #[test]
    fn file_database_persists_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("library.db");
        {
            let mut db = LibraryDb::open(&path).unwrap();
            let items = vec![PlaylistItem::new(MediaSource::LocalPath("/x.mp4".into()))];
            db.save_queue(&items, Some(0)).unwrap();
            db.save_position("/x.mp4", "x.mp4", 33.0, 100.0, None, None, None)
                .unwrap();
        }
        // Reopening runs init again; migrations must be idempotent.
        let db = LibraryDb::open(&path).unwrap();
        assert_eq!(db.resume_position("/x.mp4").unwrap(), Some(33.0));
        let (items, cursor) = db.load_queue().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(cursor, Some(0));
    }
}
