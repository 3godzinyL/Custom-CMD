//! Warstwa 3: wzorce znanych lokalizacji. `*` działa w obrębie jednego segmentu ścieżki.
use crate::env_path::expand_vars;
use std::path::PathBuf;

pub fn expand(pattern: &str) -> Vec<PathBuf> {
    let full = expand_vars(pattern);
    if full.contains('%') {
        return vec![]; // zmienna (np. JAVA_HOME) nie jest ustawiona
    }
    let mut parts = full.split('\\');
    let mut level = vec![PathBuf::from(format!("{}\\", parts.next().unwrap_or_default()))];
    for part in parts.filter(|p| !p.is_empty()) {
        level = if part.contains('*') {
            level
                .iter()
                .filter_map(|d| std::fs::read_dir(d).ok())
                .flat_map(|rd| rd.flatten())
                .filter(|e| matches(part, &e.file_name().to_string_lossy()))
                .map(|e| e.path())
                .collect()
        } else {
            level.into_iter().map(|d| d.join(part)).collect()
        };
    }
    level.retain(|p| p.is_file());
    level.sort_by(|a, b| b.cmp(a)); // nowsze wersje zwykle sortują się wyżej
    level
}

fn matches(pattern: &str, name: &str) -> bool {
    let (p, n) = (pattern.to_lowercase(), name.to_lowercase());
    let mut parts = p.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = n.strip_prefix(first) else { return false };
    let parts: Vec<&str> = parts.collect();
    for (i, part) in parts.iter().enumerate() {
        if i + 1 == parts.len() {
            return rest.ends_with(part);
        }
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.is_empty()
}

#[test]
fn wildcard() {
    assert!(matches("Python3*", "Python312"));
    assert!(matches("*64", "ucrt64") && matches("*", "x") && matches("a*b*c", "aXbYc"));
    assert!(!matches("v*", "node") && !matches("abc", "abcd"));
}
