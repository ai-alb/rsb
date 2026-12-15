//! One SQLite file, `%APPDATA%\\rsbk\\rsbk.db`: recent books, reading positions, covers, bookmarks, settings.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};

/// Recent books listed.
const LISTED: i64 = 100;

pub struct Recent {
    pub path: String,
    pub title: String,
    pub percent: i64,
    /// Day it was last opened, as shown.
    pub opened: String,
    /// PNG.
    pub thumb: Option<Vec<u8>>,
}

pub struct Bookmark {
    pub id: i64,
    /// Where it points: chapter and block in the chapter (as the reading position).
    pub chapter: i64,
    pub block: i64,
    pub title: String,
    pub snippet: String,
    pub percent: i64,
    /// Day it was made, as shown.
    pub created: String,
}

/// Bookmarks kept per book.
const BOOKMARKS_MAX: i64 = 500;

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// SQL for the local day of a column of milliseconds, and whether it is in the current year.
macro_rules! day {
    ($column:literal) => {
        concat!(
            "strftime('%Y-%m-%d', ", $column, " / 1000, 'unixepoch', 'localtime'), ",
            "strftime('%Y', ", $column, " / 1000, 'unixepoch', 'localtime') = strftime('%Y', 'now', 'localtime')"
        )
    };
}

/// "13 Dec", with the year when it is not the current one (html `fmtDate`). `day`: YYYY-MM-DD.
fn short_day(day: Option<String>, this_year: Option<bool>) -> String {
    let day = day.unwrap_or_default();
    let mut parts = day.split('-');
    let (Some(year), Some(month), Some(date)) = (parts.next(), parts.next(), parts.next()) else { return String::new() };
    let Some(name) = month.parse::<usize>().ok().and_then(|m| MONTHS.get(m.wrapping_sub(1))) else { return String::new() };
    let date = date.trim_start_matches('0');
    if this_year == Some(true) {
        format!("{date} {name}")
    } else {
        format!("{date} {name} {year}")
    }
}

pub struct Db(Connection);

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

impl Db {
    /// The folder of the database file.
    pub fn folder() -> PathBuf {
        std::env::var_os("APPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from).join("rsbk")
    }

    pub fn open() -> Result<Db, String> {
        let dir = Db::folder();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let c = Connection::open(dir.join("rsbk.db")).map_err(|e| e.to_string())?;
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS books (path TEXT PRIMARY KEY, title TEXT NOT NULL, chapter INTEGER NOT NULL DEFAULT 0, \
             block INTEGER NOT NULL DEFAULT 0, percent INTEGER NOT NULL DEFAULT 0, opened INTEGER NOT NULL, thumb BLOB); \
             CREATE TABLE IF NOT EXISTS bookmarks (id INTEGER PRIMARY KEY, path TEXT NOT NULL, chapter INTEGER NOT NULL, block INTEGER NOT NULL, \
             title TEXT NOT NULL, snippet TEXT NOT NULL, percent INTEGER NOT NULL, created INTEGER NOT NULL); \
             CREATE INDEX IF NOT EXISTS bookmarks_path ON bookmarks (path); \
             CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
        )
        .map_err(|e| e.to_string())?;
        // Added in v0.57: the spine position of the reading place (null in older rows).
        let has: i64 = c.query_row("SELECT COUNT(*) FROM pragma_table_info('books') WHERE name = 'spine'", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        if has == 0 {
            c.execute("ALTER TABLE books ADD COLUMN spine INTEGER", []).map_err(|e| e.to_string())?;
        }
        Ok(Db(c))
    }

    /// Runs the writes of `f` as one commit (one disk flush instead of one per write); nothing stays when one fails.
    pub fn batch<T>(&self, f: impl FnOnce(&Db) -> rusqlite::Result<T>) -> rusqlite::Result<T> {
        self.0.execute_batch("BEGIN")?;
        match f(self) {
            Ok(v) => match self.0.execute_batch("COMMIT") {
                Ok(()) => Ok(v),
                Err(e) => {
                    // A failed commit can leave the transaction open: the next `BEGIN` would fail for good.
                    let _ = self.0.execute_batch("ROLLBACK");
                    Err(e)
                }
            },
            Err(e) => {
                let _ = self.0.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    pub fn setting(&self, key: &str) -> rusqlite::Result<Option<String>> {
        self.0.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        self.0.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", params![key, value])?;
        Ok(())
    }

    /// The saved (chapter, spine position) of a book; None for a book not in the list.
    pub fn place(&self, path: &str) -> rusqlite::Result<Option<(i64, Option<i64>)>> {
        self.0.query_row("SELECT chapter, spine FROM books WHERE path = ?1", [path], |r| Ok((r.get(0)?, r.get(1)?))).optional()
    }

    /// Puts the book on top of the recent list. Returns the saved (chapter, block in chapter) and the stored cover.
    pub fn opened(&self, path: &str, title: &str) -> rusqlite::Result<((i64, i64), Option<Vec<u8>>)> {
        self.0.execute(
            "INSERT INTO books (path, title, opened) VALUES (?1, ?2, ?3) ON CONFLICT(path) DO UPDATE SET title = ?2, opened = ?3",
            params![path, title, now()],
        )?;
        self.0.query_row("SELECT chapter, block, thumb FROM books WHERE path = ?1", [path], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))
    }

    pub fn set_thumb(&self, path: &str, png: &[u8]) -> rusqlite::Result<()> {
        self.0.execute("UPDATE books SET thumb = ?2 WHERE path = ?1", params![path, png])?;
        Ok(())
    }

    /// Does nothing for a book that was removed from the list.
    pub fn save(&self, path: &str, chapter: i64, block: i64, percent: i64, spine: Option<i64>) -> rusqlite::Result<()> {
        self.0.execute("UPDATE books SET chapter = ?2, block = ?3, percent = ?4, spine = ?5 WHERE path = ?1", params![path, chapter, block, percent, spine])?;
        Ok(())
    }

    /// Newest first.
    pub fn list(&self) -> rusqlite::Result<Vec<Recent>> {
        let mut q = self.0.prepare(concat!("SELECT path, title, percent, thumb, ", day!("opened"), " FROM books ORDER BY opened DESC LIMIT ?1"))?;
        let rows = q.query_map([LISTED], |r| Ok(Recent { path: r.get(0)?, title: r.get(1)?, percent: r.get(2)?, thumb: r.get(3)?, opened: short_day(r.get(4)?, r.get(5)?) }))?;
        rows.collect()
    }

    /// Drops every stored cover; each book makes its cover again when it is opened.
    pub fn clear_thumbs(&self) -> rusqlite::Result<()> {
        self.0.execute("UPDATE books SET thumb = NULL", [])?;
        Ok(())
    }

    pub fn forget(&self, path: &str) -> rusqlite::Result<()> {
        self.0.execute("DELETE FROM books WHERE path = ?1", [path])?;
        Ok(())
    }

    pub fn clear(&self) -> rusqlite::Result<()> {
        self.0.execute("DELETE FROM books", [])?;
        Ok(())
    }

    /// Bookmarks of a book in book order.
    pub fn bookmarks(&self, path: &str) -> rusqlite::Result<Vec<Bookmark>> {
        let mut q = self.0.prepare(concat!("SELECT id, chapter, block, title, snippet, percent, ", day!("created"), " FROM bookmarks WHERE path = ?1 ORDER BY chapter, block, id"))?;
        let rows = q.query_map([path], |r| {
            Ok(Bookmark { id: r.get(0)?, chapter: r.get(1)?, block: r.get(2)?, title: r.get(3)?, snippet: r.get(4)?, percent: r.get(5)?, created: short_day(r.get(6)?, r.get(7)?) })
        })?;
        rows.collect()
    }

    /// Adds a bookmark; when the spot is already bookmarked, removes it instead. False when the book is at the limit.
    pub fn toggle_bookmark(&self, path: &str, chapter: i64, block: i64, title: &str, snippet: &str, percent: i64) -> rusqlite::Result<bool> {
        let held: i64 = self.0.query_row("SELECT COUNT(*) FROM bookmarks WHERE path = ?1", [path], |r| r.get(0))?;
        let same: i64 = self.0.query_row("SELECT COUNT(*) FROM bookmarks WHERE path = ?1 AND chapter = ?2 AND block = ?3", params![path, chapter, block], |r| r.get(0))?;
        if same > 0 {
            self.0.execute("DELETE FROM bookmarks WHERE path = ?1 AND chapter = ?2 AND block = ?3", params![path, chapter, block])?;
            return Ok(true);
        }
        if held >= BOOKMARKS_MAX {
            return Ok(false);
        }
        self.0.execute(
            "INSERT INTO bookmarks (path, chapter, block, title, snippet, percent, created) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![path, chapter, block, title, snippet, percent, now()],
        )?;
        Ok(true)
    }

    pub fn delete_bookmark(&self, id: i64) -> rusqlite::Result<()> {
        self.0.execute("DELETE FROM bookmarks WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Removes every bookmark of one book.
    pub fn clear_bookmarks(&self, path: &str) -> rusqlite::Result<()> {
        self.0.execute("DELETE FROM bookmarks WHERE path = ?1", [path])?;
        Ok(())
    }
}
