//! Jedno połączenie SQLite współdzielone przez moduły + migracje + ustawienia (klucz–wartość).
use anyhow::{Context, Result};
pub use rusqlite::{self, params};
use rusqlite::{Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// Każda pozycja to jedna wersja schematu. Istniejących wpisów nie zmieniamy — dopisujemy nowe.
const MIGRATIONS: &[&str] = &["
CREATE TABLE history (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  command TEXT NOT NULL,
  command_enc BLOB,
  cwd TEXT NOT NULL,
  shell TEXT NOT NULL,
  session_id TEXT NOT NULL,
  started_at INTEGER NOT NULL,
  duration_ms INTEGER,
  exit_code INTEGER,
  favorite INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX history_time ON history(started_at DESC);
CREATE INDEX history_command ON history(command);
CREATE TABLE projects (
  path TEXT PRIMARY KEY COLLATE NOCASE,
  name TEXT NOT NULL,
  is_git INTEGER NOT NULL,
  pinned INTEGER NOT NULL DEFAULT 0,
  visits INTEGER NOT NULL DEFAULT 1,
  last_opened INTEGER NOT NULL,
  last_dir TEXT NOT NULL
);
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE aliases (name TEXT PRIMARY KEY COLLATE NOCASE, command TEXT NOT NULL);
CREATE TABLE tool_cache (id TEXT PRIMARY KEY, report TEXT NOT NULL);
CREATE TABLE plugins (id TEXT PRIMARY KEY, digest TEXT NOT NULL, enabled_at INTEGER NOT NULL);
CREATE TABLE open_sessions (
  id TEXT PRIMARY KEY, shell TEXT NOT NULL, cwd TEXT NOT NULL, title TEXT NOT NULL,
  running TEXT, updated_at INTEGER NOT NULL
);
", "
ALTER TABLE open_sessions ADD COLUMN owner_pid INTEGER;
ALTER TABLE open_sessions ADD COLUMN owner_start INTEGER;
"];

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
    path: PathBuf,
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

impl Database {
    /// Otwiera bazę. Uszkodzony plik jest odkładany na bok (nie kasowany) i zakładana jest nowa baza.
    /// Drugi element wyniku to ścieżka odłożonego pliku, jeśli do tego doszło.
    pub fn open(path: &Path) -> Result<(Self, Option<PathBuf>)> {
        match Self::try_open(path) {
            Ok(db) => Ok((db, None)),
            Err(e) if is_corruption(&e) => {
                let backup = path.with_extension(format!("corrupt-{}.db", now_ms()));
                std::fs::rename(path, &backup).context("nie udało się odłożyć uszkodzonej bazy")?;
                for ext in ["-wal", "-shm"] {
                    let mut side = path.as_os_str().to_owned();
                    side.push(ext);
                    let _ = std::fs::remove_file(PathBuf::from(side));
                }
                Ok((Self::try_open(path)?, Some(backup)))
            }
            Err(e) => Err(e),
        }
    }

    fn try_open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let check: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        anyhow::ensure!(check == "ok", "CORRUPT: {check}");
        let version: usize = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", i + 1)?;
            tx.commit()?;
        }
        Ok(Self { conn: Arc::new(Mutex::new(conn)), path: path.to_owned() })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn with<T>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T> {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        Ok(f(&conn)?)
    }

    pub fn integrity(&self) -> Result<String> {
        self.with(|c| c.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0)))
    }

    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let raw: Option<String> =
            self.with(|c| c.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0)).optional())?;
        Ok(raw.and_then(|r| serde_json::from_str(&r).ok()))
    }

    pub fn set<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let raw = serde_json::to_string(value)?;
        self.with(|c| {
            c.execute(
                "INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![key, raw],
            )
        })?;
        Ok(())
    }
}

fn is_corruption(e: &anyhow::Error) -> bool {
    if e.to_string().starts_with("CORRUPT") {
        return true;
    }
    matches!(
        e.downcast_ref::<rusqlite::Error>().and_then(|e| e.sqlite_error_code()),
        Some(rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt)
    )
}
