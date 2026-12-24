//! Rejestr katalogów odwiedzanych w sesjach CMDK. Niczego nie skanuje: zapisuje tylko to,
//! co przeszło przez terminal.
pub mod browse;

use anyhow::{bail, Result};
use cmdk_database::{now_ms, Database};
use rusqlite::params;
use serde::Serialize;
use std::path::{Component, Path, PathBuf, Prefix};

#[derive(Clone)]
pub struct Projects {
    db: Database,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub path: String,
    pub name: String,
    pub is_git: bool,
    pub branch: Option<String>,
    pub stack: Vec<&'static str>,
    pub pinned: bool,
    pub visits: i64,
    pub last_opened: i64,
    pub last_dir: String,
    pub exists: bool,
}

const MARKERS: &[(&str, &str)] = &[
    ("Cargo.toml", "Rust"),
    ("package.json", "Node"),
    ("pyproject.toml", "Python"),
    ("requirements.txt", "Python"),
    ("go.mod", "Go"),
    ("CMakeLists.txt", "CMake"),
    ("composer.json", "PHP"),
    ("Gemfile", "Ruby"),
    ("pom.xml", "Java"),
    ("build.gradle", "Java"),
    ("build.gradle.kts", "Java"),
    ("Dockerfile", "Docker"),
];

impl Projects {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Zapisuje wejście do katalogu. Wewnątrz repozytorium liczy się katalog główny repo.
    /// Zwraca `true`, gdy powstał nowy wpis.
    pub fn visit(&self, dir: &Path) -> Result<bool> {
        self.db.set("lastDir", &dir.to_string_lossy())?;
        let git = git_root(dir);
        let root = git.clone().unwrap_or_else(|| dir.to_owned());
        if git.is_none() && is_uninteresting(&root) {
            return Ok(false);
        }
        self.upsert(&root, git.is_some(), dir)
    }

    pub fn add(&self, dir: &Path) -> Result<()> {
        if !dir.is_dir() {
            bail!("Katalog nie istnieje: {}", dir.display());
        }
        self.upsert(dir, dir.join(".git").exists(), dir).map(|_| ())
    }

    /// Dodaje wiele katalogów. Zwraca liczbę dodanych i te, których nie udało się dodać.
    pub fn add_many(&self, dirs: &[PathBuf]) -> (usize, Vec<String>) {
        let bad: Vec<String> = dirs.iter().filter(|d| self.add(d).is_err()).map(|d| d.to_string_lossy().into_owned()).collect();
        (dirs.len() - bad.len(), bad)
    }

    /// Same ścieżki z listy, bez zaglądania na dysk.
    pub fn paths(&self) -> Result<Vec<String>> {
        self.db.with(|c| c.prepare_cached("SELECT path FROM projects")?.query_map([], |r| r.get(0))?.collect())
    }

    fn upsert(&self, root: &Path, git: bool, dir: &Path) -> Result<bool> {
        let path = root.to_string_lossy();
        let name = root.file_name().map(|n| n.to_string_lossy()).unwrap_or(path.clone());
        self.db.with(|c| {
            let known: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE path=?1)", [&path], |r| r.get(0))?;
            c.execute(
                "INSERT INTO projects(path,name,is_git,last_opened,last_dir) VALUES(?1,?2,?3,?4,?5)
                 ON CONFLICT(path) DO UPDATE SET is_git=excluded.is_git, visits=visits+1,
                   last_opened=excluded.last_opened, last_dir=excluded.last_dir",
                params![path, name, git, now_ms(), dir.to_string_lossy()],
            )?;
            Ok(!known)
        })
    }

    pub fn last_dir(&self) -> Option<PathBuf> {
        self.db.get::<String>("lastDir").ok().flatten().map(PathBuf::from).filter(|p| p.is_dir())
    }

    pub fn list(&self, query: &str, limit: u32) -> Result<Vec<Project>> {
        let rows: Vec<Project> = self.db.with(|c| {
            let mut st = c.prepare_cached(
                "SELECT path,name,is_git,pinned,visits,last_opened,last_dir FROM projects
                 ORDER BY pinned DESC, last_opened DESC LIMIT 500",
            )?;
            let it = st.query_map([], |r| {
                Ok(Project {
                    path: r.get(0)?,
                    name: r.get(1)?,
                    is_git: r.get(2)?,
                    pinned: r.get(3)?,
                    visits: r.get(4)?,
                    last_opened: r.get(5)?,
                    last_dir: r.get(6)?,
                    branch: None,
                    stack: vec![],
                    exists: true,
                })
            })?;
            it.collect()
        })?;
        let parts: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        Ok(rows
            .into_iter()
            .filter(|p| {
                let low = p.path.to_lowercase();
                parts.iter().all(|q| low.contains(q.as_str()))
            })
            .take(limit as usize)
            .map(enrich)
            .collect())
    }

    pub fn pin(&self, path: &str, on: bool) -> Result<()> {
        self.db.with(|c| c.execute("UPDATE projects SET pinned=?2 WHERE path=?1", params![path, on]))?;
        Ok(())
    }

    /// Usuwa wpis z listy. Katalogu na dysku nie dotyka.
    pub fn remove(&self, path: &str) -> Result<()> {
        self.db.with(|c| c.execute("DELETE FROM projects WHERE path=?1", [path]))?;
        Ok(())
    }
}

fn enrich(mut p: Project) -> Project {
    let root = PathBuf::from(&p.path);
    // Niedostępny udział sieciowy potrafi blokować na kilkanaście sekund, więc go nie odpytujemy.
    if is_network(&root) {
        return p;
    }
    p.exists = root.is_dir();
    if !p.exists {
        return p;
    }
    p.branch = branch(&root);
    for (file, label) in MARKERS {
        if !p.stack.contains(label) && root.join(file).exists() {
            p.stack.push(label);
        }
    }
    p
}

fn is_network(p: &Path) -> bool {
    matches!(p.components().next(), Some(Component::Prefix(x)) if matches!(x.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..)))
}

pub fn git_root(dir: &Path) -> Option<PathBuf> {
    if is_network(dir) {
        return None;
    }
    dir.ancestors().find(|d| d.join(".git").exists()).map(Path::to_owned)
}

/// Czyta gałąź wprost z `.git/HEAD`, bez uruchamiania gita.
pub fn branch(root: &Path) -> Option<String> {
    let mut git = root.join(".git");
    if git.is_file() {
        // worktree / submoduł: plik `.git` zawiera `gitdir: <ścieżka>`
        let text = std::fs::read_to_string(&git).ok()?;
        git = root.join(text.trim().strip_prefix("gitdir:")?.trim());
    }
    let head = std::fs::read_to_string(git.join("HEAD")).ok()?;
    let head = head.trim();
    Some(match head.strip_prefix("ref: refs/heads/") {
        Some(b) => b.to_owned(),
        None => head.chars().take(7).collect(),
    })
}

/// Katalogi, w których się bywa, ale które nie są projektami.
fn is_uninteresting(p: &Path) -> bool {
    if p.parent().is_none() {
        return true;
    }
    let same = |a: &Path, b: &str| a.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(b.trim_end_matches('\\'));
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    let windir = env("SystemRoot");
    same(p, &env("USERPROFILE"))
        || (!windir.is_empty() && p.to_string_lossy().to_lowercase().starts_with(&windir.to_lowercase()))
}
