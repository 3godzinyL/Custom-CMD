//! Kontrola pliku wykonywalnego: typ, podpis Authenticode, podejrzana lokalizacja.
use crate::wide;
use serde::Serialize;
use std::io::{Read, Seek, SeekFrom};
use std::mem::{size_of, zeroed};
use std::path::Path;
use std::ptr::null_mut;
use windows_sys::Win32::Security::WinTrust::*;

#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Kind {
    Console,
    Gui,
    Script,
    StoreAlias,
    Unknown,
}

#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Signature {
    Valid,
    /// Brak podpisu w samym pliku. Pliki systemowe bywają podpisane przez katalog, więc to nie alarm.
    NotEmbedded,
    Invalid,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub kind: Kind,
    pub signature: Signature,
    pub sha256: Option<String>,
    pub size: u64,
    pub warnings: Vec<String>,
}

/// Podsystem z nagłówka PE (2 = okienkowy, 3 = konsolowy).
pub fn kind(path: &Path) -> Kind {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if matches!(ext.as_str(), "cmd" | "bat" | "ps1") {
        return Kind::Script;
    }
    if cmdk_native::is_app_exec_alias(path) {
        return Kind::StoreAlias;
    }
    pe_subsystem(path).map_or(Kind::Unknown, |s| match s {
        2 => Kind::Gui,
        3 => Kind::Console,
        _ => Kind::Unknown,
    })
}

fn pe_subsystem(path: &Path) -> Option<u16> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut dos = [0u8; 64];
    f.read_exact(&mut dos).ok()?;
    if &dos[..2] != b"MZ" {
        return None;
    }
    let pe = u32::from_le_bytes(dos[60..64].try_into().ok()?) as u64;
    let mut sig = [0u8; 4];
    f.seek(SeekFrom::Start(pe)).ok()?;
    f.read_exact(&mut sig).ok()?;
    if &sig != b"PE\0\0" {
        return None;
    }
    // sygnatura (4) + nagłówek COFF (20) + pole Subsystem w nagłówku opcjonalnym (68)
    let mut sub = [0u8; 2];
    f.seek(SeekFrom::Start(pe + 4 + 20 + 68)).ok()?;
    f.read_exact(&mut sub).ok()?;
    Some(u16::from_le_bytes(sub))
}

pub fn signature(path: &Path) -> Signature {
    const TRUST_E_NOSIGNATURE: i32 = 0x800B_0100_u32 as i32;
    const TRUST_E_SUBJECT_FORM_UNKNOWN: i32 = 0x800B_0003_u32 as i32;
    const TRUST_E_PROVIDER_UNKNOWN: i32 = 0x800B_0001_u32 as i32;
    let w = wide(path.as_os_str());
    unsafe {
        let mut file: WINTRUST_FILE_INFO = zeroed();
        file.cbStruct = size_of::<WINTRUST_FILE_INFO>() as u32;
        file.pcwszFilePath = w.as_ptr();
        let mut data: WINTRUST_DATA = zeroed();
        data.cbStruct = size_of::<WINTRUST_DATA>() as u32;
        data.dwUIChoice = WTD_UI_NONE;
        data.fdwRevocationChecks = WTD_REVOKE_NONE;
        data.dwUnionChoice = WTD_CHOICE_FILE;
        data.Anonymous.pFile = &mut file;
        data.dwStateAction = WTD_STATEACTION_VERIFY;
        data.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL; // żadnych zapytań sieciowych
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let status = WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast());
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast());
        match status {
            0 => Signature::Valid,
            TRUST_E_NOSIGNATURE | TRUST_E_SUBJECT_FORM_UNKNOWN | TRUST_E_PROVIDER_UNKNOWN => Signature::NotEmbedded,
            _ => Signature::Invalid,
        }
    }
}

/// Miejsca, w których prawidłowa instalacja narzędzia raczej się nie znajduje.
pub fn path_warnings(path: &Path) -> Vec<String> {
    let mut out = vec![];
    let low = path.to_string_lossy().to_lowercase();
    if !path.is_absolute() {
        out.push("Ścieżka względna: wynik zależy od bieżącego katalogu.".into());
    }
    if low.starts_with(r"\\") {
        out.push("Plik leży na udziale sieciowym.".into());
    }
    let temp = std::env::temp_dir().to_string_lossy().trim_end_matches('\\').to_lowercase();
    if (!temp.is_empty() && low.starts_with(&temp)) || low.contains(r"\downloads\") {
        out.push("Plik leży w katalogu tymczasowym lub w Pobranych.".into());
    }
    out
}

pub fn inspect(path: &Path) -> anyhow::Result<Report> {
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let kind = kind(path);
    let signature = match kind {
        Kind::Console | Kind::Gui => signature(path),
        _ => Signature::NotEmbedded,
    };
    let mut warnings = path_warnings(path);
    if signature == Signature::Invalid {
        warnings.push("Podpis cyfrowy jest nieprawidłowy: plik mógł zostać zmieniony.".into());
    }
    // Powyżej 300 MB liczenie skrótu trwa zauważalnie długo, więc je pomijamy.
    let sha256 = if size < 300 << 20 { std::fs::read(path).ok().map(|b| crate::sha256_hex(&b)) } else { None };
    Ok(Report { kind, signature, sha256, size, warnings })
}
