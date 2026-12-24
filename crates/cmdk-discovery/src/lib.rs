//! Intelligence Engine: wykrywanie narzędzi w pięciu warstwach.
//!
//! 1. [`env_path`] – `PATH` czytany z rejestru, więc widać zmiany bez restartu CMDK
//! 2. [`registry`] – App Paths, wpisy instalatorów, PythonCore
//! 3. [`glob`]     – typowe katalogi instalacyjne
//! 4. [`probe`]    – uruchomienie narzędzia i odczyt wersji
//! 5. [`monitor`]  – tani odcisk środowiska sprawdzany w tle
#![cfg(windows)]
pub mod catalog;
pub mod env_path;
pub mod glob;
pub mod monitor;
pub mod probe;
pub mod registry;

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    /// Plik jest, ale wersji nie dało się potwierdzić.
    Found,
    Verified,
    Outdated,
    Broken,
    NotAvailable,
    Conflict,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Probe {
    /// Uruchom z argumentami i odczytaj wersję z wyjścia.
    Run(&'static [&'static str]),
    /// Tak samo, ale niepowodzenie nie oznacza uszkodzonej instalacji.
    RunLenient(&'static [&'static str]),
    /// Aplikacja okienkowa: wersja z zasobów pliku, bez uruchamiania.
    FileInfo,
}

#[derive(Clone, Copy)]
pub struct Spec {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    /// Nazwy bez rozszerzenia, w kolejności preferencji.
    pub exes: &'static [&'static str],
    pub probe: Probe,
    /// Wzorce ze zmiennymi `%X%` i `*` w obrębie segmentu.
    pub known: &'static [&'static str],
    /// Początek nazwy wpisu w „Zainstalowane aplikacje”.
    pub uninstall: Option<&'static str>,
    /// Najstarsza wspierana wersja i data, od której starsze nie mają wsparcia.
    pub min: Option<(&'static [u32], &'static str)>,
    /// Polecenie do uruchomienia w terminalu.
    pub launch: &'static str,
    pub install_hint: &'static str,
}

impl Spec {
    pub const fn new(id: &'static str, name: &'static str, category: &'static str, exes: &'static [&'static str], probe: Probe) -> Self {
        Self { id, name, category, exes, probe, known: &[], uninstall: None, min: None, launch: exes[0], install_hint: "" }
    }
    pub const fn known(mut self, k: &'static [&'static str]) -> Self {
        self.known = k;
        self
    }
    pub const fn uninstall(mut self, u: &'static str) -> Self {
        self.uninstall = Some(u);
        self
    }
    pub const fn min(mut self, v: &'static [u32], note: &'static str) -> Self {
        self.min = Some((v, note));
        self
    }
    pub const fn launch(mut self, l: &'static str) -> Self {
        self.launch = l;
        self
    }
    pub const fn hint(mut self, h: &'static str) -> Self {
        self.install_hint = h;
        self
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "UPPERCASE")]
pub enum Source {
    Path,
    Registry,
    Known,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Install {
    pub path: PathBuf,
    pub source: Source,
    pub version: Option<String>,
    pub status: Status,
    pub problem: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub id: String,
    pub name: String,
    pub category: String,
    pub status: Status,
    pub version: Option<String>,
    pub executable: Option<PathBuf>,
    pub in_path: bool,
    pub note: Option<String>,
    pub launch: String,
    pub install_hint: String,
    pub installs: Vec<Install>,
}

/// Migawka środowiska wspólna dla całego skanowania.
pub struct Context {
    pub path_dirs: Vec<PathBuf>,
    pub apps: Vec<registry::InstalledApp>,
}

impl Context {
    pub fn capture() -> Self {
        Self { path_dirs: env_path::dirs(), apps: registry::installed_apps() }
    }
}

/// Skanuje wskazane narzędzia w kilku wątkach. `on_report` dostaje wyniki, gdy tylko są gotowe.
pub fn scan(specs: &[Spec], on_report: impl Fn(Report) + Sync) {
    let ctx = Context::capture();
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(2, 4);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                while let Some(spec) = specs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    on_report(detect(spec, &ctx));
                }
            });
        }
    });
}

/// Wszystkie pliki pasujące do narzędzia; najpierw PATH w kolejności rozwiązywania.
pub fn locate(spec: &Spec, ctx: &Context) -> Vec<(PathBuf, Source)> {
    let mut seen = HashSet::new();
    let mut out: Vec<(PathBuf, Source)> = vec![];
    let mut add = |p: PathBuf, s: Source| {
        // Kilka nazw w jednym katalogu (python.exe, python3.exe) to jedna instalacja.
        let key = p.parent().unwrap_or(&p).to_string_lossy().to_lowercase();
        if seen.insert(key) {
            out.push((p, s));
        }
    };
    for dir in &ctx.path_dirs {
        if let Some(p) = spec.exes.iter().find_map(|e| env_path::find_in(dir, e)) {
            add(p, Source::Path);
        }
    }
    for exe in spec.exes {
        for p in registry::app_paths(exe) {
            add(p, Source::Registry);
        }
    }
    if spec.id == "python" {
        for p in registry::python_core() {
            add(p, Source::Registry);
        }
    }
    if let Some(prefix) = spec.uninstall {
        for app in ctx.apps.iter().filter(|a| a.name.to_lowercase().starts_with(&prefix.to_lowercase())) {
            for sub in ["", "bin", "cmd"] {
                if let Some(p) = spec.exes.iter().find_map(|e| env_path::find_in(&app.location.join(sub), e)) {
                    add(p, Source::Registry);
                }
            }
        }
    }
    for pattern in spec.known {
        for p in glob::expand(pattern) {
            add(p, Source::Known);
        }
    }
    out
}

pub fn detect(spec: &Spec, ctx: &Context) -> Report {
    let installs: Vec<Install> = locate(spec, ctx).into_iter().map(|(p, s)| check(spec, p, s)).collect();
    summarize(spec, installs)
}

fn check(spec: &Spec, path: PathBuf, source: Source) -> Install {
    let done = |version, status, problem| Install { path: path.clone(), source, version, status, problem };
    let result = match spec.probe {
        Probe::FileInfo => {
            let v = probe::file_version(&path);
            let status = if v.is_some() { Status::Verified } else { Status::Found };
            return done(v, status, None);
        }
        Probe::Run(args) | Probe::RunLenient(args) => probe::version(&path, args),
    };
    match result {
        Ok(v) if is_outdated(&v, spec.min) => {
            let note = spec.min.map(|(_, n)| n.to_owned());
            done(Some(v), Status::Outdated, note)
        }
        Ok(v) => done(Some(v), Status::Verified, None),
        Err(e) if cmdk_native::is_app_exec_alias(&path) => {
            done(None, Status::Broken, Some(format!("Alias Sklepu Microsoft bez zainstalowanej aplikacji. {e}")))
        }
        Err(e) if matches!(spec.probe, Probe::RunLenient(_)) => done(None, Status::Found, Some(e.to_string())),
        Err(e) => done(None, Status::Broken, Some(e.to_string())),
    }
}

fn is_outdated(version: &str, min: Option<(&[u32], &str)>) -> bool {
    let Some((min, _)) = min else { return false };
    let v: Vec<u32> = version.split('.').map_while(|p| p.parse().ok()).collect();
    !v.is_empty() && v.as_slice() < min
}

/// Stan narzędzia wynika z instalacji, która faktycznie się uruchomi, czyli pierwszej w PATH.
pub fn summarize(spec: &Spec, installs: Vec<Install>) -> Report {
    let in_path: Vec<&Install> = installs.iter().filter(|i| i.source == Source::Path).collect();
    let active = in_path.first().copied().or_else(|| {
        installs.iter().find(|i| i.status != Status::Broken).or(installs.first())
    });
    let versions: HashSet<&str> = in_path.iter().filter_map(|i| i.version.as_deref()).collect();
    let mut note = active.and_then(|a| a.problem.clone());
    let status = match active {
        None => Status::NotAvailable,
        Some(a) if a.status == Status::Broken && installs.iter().any(|i| i.status != Status::Broken) => {
            note = Some(format!("Pierwszy w PATH jest uszkodzony plik {} i zasłania działającą instalację.", a.path.display()));
            Status::Conflict
        }
        Some(a) if versions.len() > 1 => {
            note = Some(format!(
                "W PATH są {} różne wersje. Uruchamia się {}, bo jej katalog jest pierwszy.",
                versions.len(),
                a.version.as_deref().unwrap_or("nieznana")
            ));
            Status::Conflict
        }
        Some(a) => a.status,
    };
    Report {
        id: spec.id.into(),
        name: spec.name.into(),
        category: spec.category.into(),
        status,
        version: active.and_then(|a| a.version.clone()),
        executable: active.map(|a| a.path.clone()),
        in_path: !in_path.is_empty(),
        note,
        launch: spec.launch.into(),
        install_hint: spec.install_hint.into(),
        installs,
    }
}

/// Szybkie rozwiązanie nazwy polecenia według aktualnego PATH.
pub fn which(name: &str) -> Option<PathBuf> {
    env_path::dirs().iter().find_map(|d| env_path::find_in(d, name))
}

pub fn is_same_dir(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches('\\'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NODE: Spec = Spec::new("node", "Node.js", "JavaScript", &["node"], Probe::Run(&["-v"])).min(&[22], "stara");

    fn install(path: &str, version: Option<&str>, status: Status, source: Source) -> Install {
        Install { path: path.into(), source, version: version.map(Into::into), status, problem: None }
    }

    #[test]
    fn status_rules() {
        assert_eq!(summarize(&NODE, vec![]).status, Status::NotAvailable);
        let a = install(r"C:\a\node.exe", Some("22.1.0"), Status::Verified, Source::Path);
        let b = install(r"C:\b\node.exe", Some("24.0.0"), Status::Verified, Source::Path);
        let known = install(r"C:\c\node.exe", Some("18.0.0"), Status::Outdated, Source::Known);
        let broken = install(r"C:\d\node.exe", None, Status::Broken, Source::Path);
        assert_eq!(summarize(&NODE, vec![a.clone(), known.clone()]).status, Status::Verified);
        let r = summarize(&NODE, vec![a.clone(), b]);
        assert_eq!((r.status, r.version.as_deref()), (Status::Conflict, Some("22.1.0")));
        assert_eq!(summarize(&NODE, vec![broken.clone(), a]).status, Status::Conflict);
        assert_eq!(summarize(&NODE, vec![broken]).status, Status::Broken);
        let r = summarize(&NODE, vec![known]);
        assert_eq!((r.status, r.in_path), (Status::Outdated, false));
    }

    #[test]
    fn outdated_comparison() {
        assert!(is_outdated("20.19.0", NODE.min));
        assert!(!is_outdated("22.0.0", NODE.min));
        assert!(is_outdated("3.9.1", Some((&[3, 11], ""))));
        assert!(!is_outdated("3.11", Some((&[3, 11], ""))));
    }
}
