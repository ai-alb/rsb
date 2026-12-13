//! One SQLite file, `%APPDATA%\\rsbk\\rsbk.db`: recent books, reading positions, small covers.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};

/// Recent books listed.
const LISTED: i64 = 100;

pub struct Recent {
    pub path: String,
    pub title: String,
    pub percent: i64,
    /// PNG.
    pub thumb: Option<Vec<u8>>,
}

pub struct Db(Connection);

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

impl Db {
    pub fn open() -> Result<Db, String> {
        let dir = std::env::var_os("APPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from).join("rsbk");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let c = Connection::open(dir.join("rsbk.db")).map_err(|e| e.to_string())?;
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS books (path TEXT PRIMARY KEY, title TEXT NOT NULL, chapter INTEGER NOT NULL DEFAULT 0, \
             block INTEGER NOT NULL DEFAULT 0, percent INTEGER NOT NULL DEFAULT 0, opened INTEGER NOT NULL, thumb BLOB)",
        )
        .map_err(|e| e.to_string())?;
        Ok(Db(c))
    }

    /// Puts the book on top of the recent list. Returns the saved (chapter, block in chapter) and whether a cover is stored.
    pub fn opened(&self, path: &str, title: &str) -> rusqlite::Result<((i64, i64), bool)> {
        self.0.execute(
            "INSERT INTO books (path, title, opened) VALUES (?1, ?2, ?3) ON CONFLICT(path) DO UPDATE SET title = ?2, opened = ?3",
            params![path, title, now()],
        )?;
        self.0.query_row("SELECT chapter, block, thumb IS NOT NULL FROM books WHERE path = ?1", [path], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))
    }

    pub fn set_thumb(&self, path: &str, png: &[u8]) -> rusqlite::Result<()> {
        self.0.execute("UPDATE books SET thumb = ?2 WHERE path = ?1", params![path, png])?;
        Ok(())
    }

    /// Does nothing for a book that was removed from the list.
    pub fn save(&self, path: &str, chapter: i64, block: i64, percent: i64) -> rusqlite::Result<()> {
        self.0.execute("UPDATE books SET chapter = ?2, block = ?3, percent = ?4 WHERE path = ?1", params![path, chapter, block, percent])?;
        Ok(())
    }

    /// The book read last.
    pub fn last(&self) -> rusqlite::Result<Option<String>> {
        self.0.query_row("SELECT path FROM books ORDER BY opened DESC LIMIT 1", [], |r| r.get(0)).optional()
    }

    /// Newest first.
    pub fn list(&self) -> rusqlite::Result<Vec<Recent>> {
        let mut q = self.0.prepare("SELECT path, title, percent, thumb FROM books ORDER BY opened DESC LIMIT ?1")?;
        let rows = q.query_map([LISTED], |r| Ok(Recent { path: r.get(0)?, title: r.get(1)?, percent: r.get(2)?, thumb: r.get(3)? }))?;
        rows.collect()
    }

    pub fn forget(&self, path: &str) -> rusqlite::Result<()> {
        self.0.execute("DELETE FROM books WHERE path = ?1", [path])?;
        Ok(())
    }

    pub fn clear(&self) -> rusqlite::Result<()> {
        self.0.execute("DELETE FROM books", [])?;
        Ok(())
    }
}
