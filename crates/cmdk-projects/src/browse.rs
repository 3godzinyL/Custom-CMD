//! Przeglądanie dysków dla ekranu dodawania katalogów. Każda funkcja zwraca wynik albo błąd, nigdy nie czeka bez końca
//! na użytkownika i nie zmienia niczego na dysku.
use crate::MARKERS;
use anyhow::{bail, Result};
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use windows_sys::core::GUID;
use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Diagnostics::Debug::{SetThreadErrorMode, SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX};
use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Profile, SHGetKnownFolderPath};

const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
const REPARSE: u32 = 0x400;
/// Więcej podkatalogów naraz i tak nie da się przejrzeć; resztę znajdzie wyszukiwanie.
const MOST: usize = 1500;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    pub root: String,
    /// `fixed`, `removable`, `network`, `cd` albo `ram`.
    pub kind: &'static str,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Space { pub label: String, pub free: u64, pub total: u64 }

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Place { pub id: &'static str, pub path: String }

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub name: String,
    pub path: String,
    pub git: bool,
    pub stack: Option<&'static str>,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub items: Vec<Folder>,
    /// Ile pozycji pominięto ponad limit.
    pub more: usize,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Survey {
    /// Katalogi wyglądające na projekty, od ostatnio zmienianych.
    pub projects: Vec<Folder>,
    /// Wszystkie odwiedzone katalogi: z nich korzysta wyszukiwanie po nazwie.
    pub index: Vec<String>,
}

/// Bez tego pusty czytnik kart pokazałby okno „Włóż dysk”. Dotyczy tylko tego wątku.
fn quiet() {
    unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX, std::ptr::null_mut()) };
}

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}

/// Litery dysków i ich rodzaje. Nie dotyka samych dysków, więc odpowiada od razu nawet przy martwym udziale.
pub fn drives() -> Vec<Drive> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| mask >> i & 1 == 1).filter_map(|i| {
        let root = format!("{}:\\", (b'A' + i) as char);
        let kind = match unsafe { GetDriveTypeW(wide(Path::new(&root)).as_ptr()) } { 2 => "removable", 3 => "fixed", 4 => "network", 5 => "cd", 6 => "ram", _ => return None };
        Some(Drive { root, kind })
    }).collect()
}

/// Nazwa i zajętość dysku. Może czekać na sprzęt albo sieć, więc wołamy osobno dla każdego dysku.
pub fn space(root: &Path) -> Result<Space> {
    quiet();
    let path = wide(root);
    let (mut s, mut name) = (Space::default(), [0u16; 128]);
    if unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut s.free, &mut s.total, std::ptr::null_mut()) } == 0 {
        bail!("brak nośnika albo dostępu");
    }
    let null = std::ptr::null_mut;
    if unsafe { GetVolumeInformationW(path.as_ptr(), name.as_mut_ptr(), name.len() as u32, null(), null(), null(), std::ptr::null_mut(), 0) } != 0 {
        s.label = String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0).unwrap_or(0)]);
    }
    Ok(s)
}

fn known(id: &GUID) -> Option<PathBuf> {
    let mut p = std::ptr::null_mut();
    let hr = unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p) };
    let out = (hr >= 0 && !p.is_null()).then(|| unsafe {
        let len = (0..32_768).take_while(|i| *p.add(*i) != 0).count();
        PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(p, len)))
    });
    unsafe { CoTaskMemFree(p.cast()) };
    out
}

pub fn profile() -> Option<PathBuf> {
    known(&FOLDERID_Profile).or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from)).filter(|p| p.is_absolute())
}

/// Miejsca użytkownika. Pulpit i dokumenty mogą leżeć w OneDrive, dlatego pytamy system, a nie zgadujemy ścieżki.
pub fn places() -> Vec<Place> {
    let mut out: Vec<Place> = vec![];
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_absolute());
    for (id, path) in [("profile", profile()), ("desktop", known(&FOLDERID_Desktop)), ("documents", known(&FOLDERID_Documents)), ("downloads", known(&FOLDERID_Downloads)), ("onedrive", env("OneDrive"))] {
        let Some(path) = path else { continue };
        let path = path.to_string_lossy().trim_end_matches('\\').to_owned();
        if !out.iter().any(|p| p.path.eq_ignore_ascii_case(&path)) { out.push(Place { id, path }) }
    }
    out
}

fn badge(dir: &Path) -> (bool, Option<&'static str>) {
    (dir.join(".git").exists(), MARKERS.iter().find(|(f, _)| dir.join(f).is_file()).map(|m| m.1))
}

/// Podkatalogi jednego katalogu, alfabetycznie. `hidden` dokłada ukryte, systemowe i zaczynające się kropką.
pub fn children(dir: &Path, hidden: bool) -> Result<Listing> {
    quiet();
    let read = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) => bail!(match e.kind() {
            std::io::ErrorKind::PermissionDenied => "brak dostępu".to_owned(),
            std::io::ErrorKind::NotFound => "katalog już nie istnieje".into(),
            _ => format!("nie można otworzyć (kod {})", e.raw_os_error().unwrap_or(0)),
        }),
    };
    // Uszkodzony wpis pomijamy, reszta listy ma się pokazać.
    let mut items: Vec<Folder> = read.flatten().filter_map(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        let bits = e.metadata().map(|m| m.file_attributes()).unwrap_or(0);
        let folder = e.file_type().is_ok_and(|t| t.is_dir()) || bits & REPARSE != 0 && e.path().is_dir();
        let shy = bits & (HIDDEN | SYSTEM) != 0 || name.starts_with(['.', '$']);
        (folder && (hidden || !shy)).then(|| Folder { path: e.path().to_string_lossy().into_owned(), name, git: false, stack: None })
    }).collect();
    items.sort_by_cached_key(|f| f.name.to_lowercase());
    let more = items.len().saturating_sub(MOST);
    items.truncate(MOST);
    // Rozpoznanie projektu to kilka odczytów na katalog; przy wielkich listach i w sieci trwałoby zbyt długo.
    if items.len() <= 400 && !crate::is_network(dir) {
        let start = Instant::now();
        for f in &mut items {
            if start.elapsed() > Duration::from_millis(1500) { break }
            (f.git, f.stack) = badge(Path::new(&f.path));
        }
    }
    Ok(Listing { items, more })
}

/// Katalogi, w których nie ma projektów użytkownika, a które potrafią mieć setki tysięcy wpisów.
const SKIP: &[&str] = &[
    "windows", "program files", "program files (x86)", "programdata", "appdata", "node_modules", "target", "dist", "build", "out", "vendor", "venv", "env",
    "__pycache__", "site-packages", "system volume information", "recovery", "perflogs", "msocache", "$recycle.bin", "library", "steamapps", "obj", "bin",
];

/// Szuka projektów wszerz: najpierw profil, potem dyski stałe. Kończy po `limit` niezależnie od rozmiaru dysku.
pub fn survey(limit: Duration) -> Survey {
    let mut roots: Vec<(PathBuf, usize)> = profile().map(|p| (p, 6)).into_iter().collect();
    roots.extend(drives().into_iter().filter(|d| d.kind == "fixed").map(|d| (PathBuf::from(d.root), 5)));
    survey_in(roots, limit)
}

pub fn survey_in(roots: Vec<(PathBuf, usize)>, limit: Duration) -> Survey {
    quiet();
    let start = Instant::now();
    let key = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    let mut seen: HashSet<String> = roots.iter().map(|r| key(&r.0)).collect();
    let mut found: Vec<(SystemTime, Folder)> = vec![];
    let mut index = vec![];
    let count = roots.len();
    for (n, root) in roots.into_iter().enumerate() {
        // Każde miejsce dostaje równą część tego, co zostało z czasu.
        let until = start.elapsed() + (limit.saturating_sub(start.elapsed())) / (count - n) as u32;
        let mut queue = VecDeque::from([root]);
        while let Some((dir, depth)) = queue.pop_front() {
            if start.elapsed() > until || index.len() >= 60_000 || found.len() >= 300 { break }
            let Ok(read) = std::fs::read_dir(&dir) else { continue };
            for e in read.flatten() {
                if !e.file_type().is_ok_and(|t| t.is_dir()) { continue }
                let bits = e.metadata().map(|m| m.file_attributes()).unwrap_or(0);
                let name = e.file_name().to_string_lossy().into_owned();
                // Dowiązania mogą tworzyć pętle, a prawdziwy katalog i tak znajdziemy pod jego własną ścieżką.
                if bits & (HIDDEN | SYSTEM | REPARSE) != 0 || name.starts_with(['.', '$']) || SKIP.contains(&name.to_lowercase().as_str()) { continue }
                let path = e.path();
                if !seen.insert(key(&path)) { continue }
                let text = path.to_string_lossy().into_owned();
                index.push(text.clone());
                let (git, stack) = badge(&path);
                if git || stack.is_some() {
                    let when = std::fs::metadata(path.join(".git")).or_else(|_| std::fs::metadata(&path)).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                    found.push((when, Folder { name, path: text, git, stack }));
                } else if depth > 1 {
                    queue.push_back((path, depth - 1));
                }
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    Survey { projects: found.into_iter().map(|f| f.1).collect(), index }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn lists_folders_and_recognises_projects() {
        let t = tempfile::tempdir().unwrap();
        for d in ["Żółw", "app/.git", "rust/src", ".ukryty", "zwykły"] { fs::create_dir_all(t.path().join(d)).unwrap() }
        fs::write(t.path().join("rust/Cargo.toml"), "").unwrap();
        fs::write(t.path().join("plik.txt"), "").unwrap();
        let l = children(t.path(), false).unwrap();
        let names: Vec<&str> = l.items.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["app", "rust", "zwykły", "Żółw"]);
        assert!(l.items[0].git && l.items[1].stack == Some("Rust") && !l.items[2].git);
        assert_eq!(children(t.path(), true).unwrap().items.len(), 5);
        assert!(children(&t.path().join("nie ma"), false).is_err());
        assert!(children(&t.path().join("plik.txt"), false).is_err());
    }

    #[test]
    fn survey_finds_projects_and_respects_the_time_limit() {
        let t = tempfile::tempdir().unwrap();
        for d in ["praca/klient/strona/.git", "praca/klient/strona/podprojekt/.git", "node_modules/pakiet/.git", "a/b/c"] { fs::create_dir_all(t.path().join(d)).unwrap() }
        let s = survey_in(vec![(t.path().into(), 6)], Duration::from_secs(20));
        // Wnętrza projektu i `node_modules` nie przeglądamy.
        assert_eq!(s.projects.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["strona"]);
        assert!(s.index.iter().any(|p| p.ends_with("a\\b\\c")) && !s.index.iter().any(|p| p.contains("node_modules")));
        assert!(survey_in(vec![(t.path().into(), 6)], Duration::ZERO).index.len() <= 4);
    }

    #[test]
    fn drives_and_places_answer() {
        assert!(drives().iter().any(|d| d.root == "C:\\"));
        assert!(space(Path::new("C:\\")).unwrap().total > 0);
        assert!(space(Path::new("Q:\\")).is_err());
        assert!(places().iter().any(|p| p.id == "profile"));
    }
}
