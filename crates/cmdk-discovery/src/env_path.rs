//! Warstwa 1: PATH. Czytamy go z rejestru, bo zmienne procesu zamrażają się przy jego starcie.
use crate::registry;
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Kolejność jak w Windows: PATH systemowy, PATH użytkownika, a na końcu to, co dostał sam proces.
pub fn dirs() -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = vec![];
    let sources = [
        registry::machine_env("Path").unwrap_or_default(),
        registry::user_env("Path").unwrap_or_default(),
        std::env::var("PATH").unwrap_or_default(),
    ];
    for part in sources.iter().flat_map(|s| s.split(';')) {
        let part = expand_vars(part.trim().trim_matches('"'));
        if part.is_empty() || !seen.insert(part.trim_end_matches('\\').to_lowercase()) {
            continue;
        }
        let dir = PathBuf::from(part);
        // Wpis względny (np. `.`) znaczyłby co innego w każdym katalogu, więc go nie używamy.
        if dir.is_absolute() {
            out.push(dir);
        }
    }
    out
}

/// PATH dla nowych sesji: świeżo zainstalowane narzędzia działają bez restartu CMDK.
pub fn joined() -> OsString {
    std::env::join_paths(dirs()).unwrap_or_else(|_| std::env::var_os("PATH").unwrap_or_default())
}

pub fn expand_vars(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('%') {
        let Some(b) = rest[a + 1..].find('%') else { break };
        let name = &rest[a + 1..a + 1 + b];
        out.push_str(&rest[..a]);
        match std::env::var(name) {
            Ok(v) if !name.is_empty() => out.push_str(&v),
            _ => out.push_str(&rest[a..a + b + 2]),
        }
        rest = &rest[a + b + 2..];
    }
    out + rest
}

/// Szuka programu w katalogu zgodnie z PATHEXT. Nazwę bez rozszerzenia (skrypt uniksowy
/// obok `npm.cmd`) pomijamy, bo cmd.exe też jej nie uruchomi.
pub fn find_in(dir: &Path, name: &str) -> Option<PathBuf> {
    let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    exts.split(';')
        .filter(|e| matches!(e.to_ascii_lowercase().as_str(), ".com" | ".exe" | ".bat" | ".cmd"))
        .map(|e| dir.join(format!("{name}{}", e.to_lowercase())))
        // symlink_metadata, bo alias Sklepu jest punktem ponownej analizy i `is_file` zwraca dla niego błąd
        .find(|p| std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir()))
}
