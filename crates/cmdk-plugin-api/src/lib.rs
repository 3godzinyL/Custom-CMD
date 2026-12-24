//! Pluginy deklaratywne: katalog z `plugin.json`, który dodaje polecenia `/nazwa`.
//!
//! Plugin nie wykonuje własnego kodu w procesie CMDK. Włączenie zapisuje skrót wszystkich plików;
//! gdy zawartość się zmieni, plugin przestaje działać do ponownej zgody użytkownika.
#![cfg(windows)]
use anyhow::{bail, Context, Result};
use cmdk_database::{now_ms, Database};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const API_VERSION: u32 = 1;
const MAX_BYTES: u64 = 8 << 20;

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub api: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    #[serde(default)]
    pub commands: Vec<Command>,
}

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Permission {
    /// Wpisywanie poleceń do aktywnej sesji.
    #[serde(rename = "terminal.run")]
    TerminalRun,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub name: String,
    pub description: String,
    pub run: String,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum State {
    Disabled,
    Enabled,
    /// Pliki zmieniły się od czasu włączenia.
    Modified,
    Invalid,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Plugin {
    pub dir: PathBuf,
    pub state: State,
    pub manifest: Option<Manifest>,
    pub digest: String,
    pub error: Option<String>,
}

pub struct Plugins {
    db: Database,
    root: PathBuf,
}

pub fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl Plugins {
    pub fn new(db: Database, root: PathBuf) -> Self {
        Self { db, root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn list(&self) -> Vec<Plugin> {
        let Ok(rd) = std::fs::read_dir(&self.root) else { return vec![] };
        let mut out: Vec<Plugin> =
            rd.flatten().filter(|e| e.path().join("plugin.json").is_file()).map(|e| self.load(&e.path())).collect();
        out.sort_by(|a, b| a.dir.cmp(&b.dir));
        out
    }

    fn load(&self, dir: &Path) -> Plugin {
        match read(dir) {
            Ok((manifest, digest)) => {
                let stored: Option<String> = self
                    .db
                    .with(|c| c.query_row("SELECT digest FROM plugins WHERE id=?1", [&manifest.id], |r| r.get(0)).optional())
                    .unwrap_or_default();
                let state = match stored {
                    None => State::Disabled,
                    Some(d) if d == digest => State::Enabled,
                    Some(_) => State::Modified,
                };
                Plugin { dir: dir.into(), state, manifest: Some(manifest), digest, error: None }
            }
            Err(e) => Plugin { dir: dir.into(), state: State::Invalid, manifest: None, digest: String::new(), error: Some(format!("{e:#}")) },
        }
    }

    /// Włącza plugin w wersji, którą użytkownik widział (`digest`), a nie w tej, która jest na dysku teraz.
    pub fn enable(&self, id: &str, digest: &str) -> Result<()> {
        let p = self.list().into_iter().find(|p| p.manifest.as_ref().is_some_and(|m| m.id == id)).context("Nie ma takiego pluginu.")?;
        if p.digest != digest {
            bail!("Pliki pluginu zmieniły się w międzyczasie. Sprawdź je i włącz ponownie.");
        }
        self.db.with(|c| {
            c.execute(
                "INSERT INTO plugins(id,digest,enabled_at) VALUES(?1,?2,?3)
                 ON CONFLICT(id) DO UPDATE SET digest=excluded.digest, enabled_at=excluded.enabled_at",
                params![id, digest, now_ms()],
            )
        })?;
        Ok(())
    }

    pub fn disable(&self, id: &str) -> Result<()> {
        self.db.with(|c| c.execute("DELETE FROM plugins WHERE id=?1", [id]))?;
        Ok(())
    }

    /// Polecenia włączonych i niezmienionych pluginów.
    pub fn commands(&self) -> Vec<Command> {
        self.list().into_iter().filter(|p| p.state == State::Enabled).filter_map(|p| p.manifest).flat_map(|m| m.commands).collect()
    }
}

fn read(dir: &Path) -> Result<(Manifest, String)> {
    let digest = digest(dir)?;
    let raw = std::fs::read(dir.join("plugin.json"))?;
    let m: Manifest = serde_json::from_slice(&raw).context("Nieprawidłowy plugin.json")?;
    if m.api != API_VERSION {
        bail!("Plugin wymaga API {}, a CMDK obsługuje API {API_VERSION}.", m.api);
    }
    if !valid_name(&m.id) {
        bail!("Nieprawidłowy identyfikator pluginu.");
    }
    for c in &m.commands {
        if !valid_name(&c.name) {
            bail!("Nieprawidłowa nazwa polecenia: {}", c.name);
        }
        if c.run.trim().is_empty() || c.run.contains(['\r', '\n']) {
            bail!("Polecenie /{} musi mieć jeden niepusty wiersz.", c.name);
        }
    }
    if !m.commands.is_empty() && !m.permissions.contains(&Permission::TerminalRun) {
        bail!("Plugin dodaje polecenia, ale nie deklaruje uprawnienia terminal.run.");
    }
    Ok((m, digest))
}

/// Skrót obejmuje nazwy i treść wszystkich plików.
fn digest(dir: &Path) -> Result<String> {
    let mut files = vec![];
    let mut stack = vec![dir.to_owned()];
    let mut total = 0;
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d)? {
            let e = e?;
            let t = e.file_type()?;
            if t.is_symlink() {
                bail!("Plugin zawiera dowiązanie symboliczne: {}", e.path().display());
            }
            if t.is_dir() {
                stack.push(e.path());
            } else {
                total += e.metadata()?.len();
                if total > MAX_BYTES {
                    bail!("Plugin przekracza 8 MB.");
                }
                files.push(e.path());
            }
        }
    }
    files.sort();
    let mut all = String::new();
    for f in files {
        let rel = f.strip_prefix(dir)?.to_string_lossy().into_owned();
        all.push_str(&format!("{rel}\0{}\n", cmdk_security::sha256_hex(&std::fs::read(&f)?)));
    }
    Ok(cmdk_security::sha256_hex(all.as_bytes()))
}
