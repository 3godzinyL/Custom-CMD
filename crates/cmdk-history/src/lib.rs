//! Trwała historia poleceń. Polecenia z sekretami trafiają do bazy zaszyfrowane (DPAPI),
//! a w kolumnie tekstowej zostaje wyłącznie wersja zamaskowana.
use anyhow::{Context, Result};
use cmdk_database::Database;
use cmdk_security::{dpapi, secrets};
use rusqlite::{params, types::Value, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

#[derive(Clone)]
pub struct History {
    db: Database,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: i64,
    pub command: String,
    pub sensitive: bool,
    pub cwd: String,
    pub shell: String,
    pub started_at: i64,
    pub duration_ms: Option<i64>,
    pub exit_code: Option<i64>,
    pub favorite: bool,
    pub runs: i64,
}

#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Filter {
    /// Fragmenty rozdzielone spacją; każdy musi wystąpić.
    pub text: String,
    pub since: Option<i64>,
    pub until: Option<i64>,
    pub cwd: Option<String>,
    pub favorites: bool,
    pub failed: bool,
    /// Każde wykonanie osobno zamiast jednego wiersza na polecenie.
    pub all_runs: bool,
    pub limit: Option<u32>,
}

impl History {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn begin(&self, command: &str, cwd: &str, shell: &str, session: &str, started_at: i64) -> Result<i64> {
        let (text, blob) = seal(command)?;
        self.db.with(|c| {
            c.execute(
                "INSERT INTO history(command,command_enc,cwd,shell,session_id,started_at,favorite)
                 VALUES(?1,?2,?3,?4,?5,?6,EXISTS(SELECT 1 FROM history WHERE command=?1 AND favorite=1))",
                params![text, blob, cwd, shell, session, started_at],
            )?;
            Ok(c.last_insert_rowid())
        })
    }

    pub fn finish(&self, id: i64, duration_ms: i64, exit_code: Option<i64>) -> Result<()> {
        self.db.with(|c| {
            c.execute("UPDATE history SET duration_ms=?2, exit_code=?3 WHERE id=?1", params![id, duration_ms, exit_code])
        })?;
        Ok(())
    }

    /// Podmienia treść na dokładną, gdy powłoka sama ją podała (PowerShell).
    pub fn correct(&self, id: i64, command: &str) -> Result<()> {
        let (text, blob) = seal(command)?;
        self.db.with(|c| c.execute("UPDATE history SET command=?2, command_enc=?3 WHERE id=?1", params![id, text, blob]))?;
        Ok(())
    }

    /// Pełna treść polecenia (odszyfrowana, jeśli trzeba) i katalog, w którym je wykonano.
    pub fn reveal(&self, id: i64) -> Result<(String, String)> {
        let (text, blob, cwd): (String, Option<Vec<u8>>, String) = self
            .db
            .with(|c| {
                c.query_row("SELECT command,command_enc,cwd FROM history WHERE id=?1", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .optional()
            })?
            .context("Tego wpisu nie ma już w historii.")?;
        match blob {
            Some(b) => {
                let plain = dpapi::unprotect(&b)
                    .context("Nie można odszyfrować polecenia. Zapisało je inne konto Windows.")?;
                Ok((String::from_utf8(plain)?, cwd))
            }
            None => Ok((text, cwd)),
        }
    }

    pub fn query(&self, f: &Filter) -> Result<Vec<Entry>> {
        let mut wh = vec!["1=1".to_owned()];
        let mut args: Vec<Value> = vec![];
        for part in f.text.split_whitespace() {
            let esc = part.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            args.push(format!("%{esc}%").into());
            wh.push(format!("command LIKE ?{} ESCAPE '\\'", args.len()));
        }
        if let Some(t) = f.since {
            args.push(t.into());
            wh.push(format!("started_at >= ?{}", args.len()));
        }
        if let Some(t) = f.until {
            args.push(t.into());
            wh.push(format!("started_at < ?{}", args.len()));
        }
        if let Some(d) = &f.cwd {
            args.push(d.clone().into());
            wh.push(format!("cwd = ?{} COLLATE NOCASE", args.len()));
        }
        if f.favorites {
            wh.push("favorite = 1".into());
        }
        if f.failed {
            wh.push("exit_code IS NOT NULL AND exit_code <> 0".into());
        }
        // SQLite gwarantuje, że przy max(id) pozostałe kolumny pochodzą z tego samego wiersza.
        let (id, runs, group) =
            if f.all_runs { ("id", "1", "") } else { ("max(id)", "count(*)", "GROUP BY command") };
        let sql = format!(
            "SELECT {id} AS i,command,command_enc IS NOT NULL,cwd,shell,started_at,duration_ms,exit_code,favorite,{runs}
             FROM history WHERE {} {group} ORDER BY i DESC LIMIT {}",
            wh.join(" AND "),
            f.limit.unwrap_or(200).min(2000)
        );
        self.db.with(|c| {
            let mut st = c.prepare_cached(&sql)?;
            let rows = st.query_map(rusqlite::params_from_iter(args), row)?;
            rows.collect()
        })
    }

    /// Ulubione dotyczą polecenia, nie pojedynczego wykonania.
    pub fn favorite(&self, id: i64, on: bool) -> Result<()> {
        self.db.with(|c| {
            c.execute(
                "UPDATE history SET favorite=?2 WHERE command=(SELECT command FROM history WHERE id=?1)",
                params![id, on],
            )
        })?;
        Ok(())
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        self.db.with(|c| {
            c.execute("DELETE FROM history WHERE command=(SELECT command FROM history WHERE id=?1)", [id])
        })?;
        Ok(())
    }

    /// Czyści historię, zachowując ulubione.
    pub fn clear(&self) -> Result<usize> {
        self.db.with(|c| c.execute("DELETE FROM history WHERE favorite=0", []))
    }

    pub fn trim(&self, keep: u32) -> Result<()> {
        self.db.with(|c| {
            c.execute(
                "DELETE FROM history WHERE favorite=0 AND id <= (SELECT max(id) FROM history) - ?1",
                [keep],
            )
        })?;
        Ok(())
    }
}

fn seal(command: &str) -> Result<(String, Option<Vec<u8>>)> {
    Ok(match secrets::mask(command) {
        Some(masked) => (masked, Some(dpapi::protect(command.as_bytes())?)),
        None => (command.to_owned(), None),
    })
}

fn row(r: &Row) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: r.get(0)?,
        command: r.get(1)?,
        sensitive: r.get(2)?,
        cwd: r.get(3)?,
        shell: r.get(4)?,
        started_at: r.get(5)?,
        duration_ms: r.get(6)?,
        exit_code: r.get(7)?,
        favorite: r.get(8)?,
        runs: r.get(9)?,
    })
}
