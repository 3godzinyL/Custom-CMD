//! Bezpieczne opakowanie modułu C++ (`native/windows`).
#![cfg(windows)]
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

extern "C" {
    fn cmdk_process_cwd(pid: u32, buffer: *mut u16, capacity: u32) -> i32;
    fn cmdk_process_parent(pid: u32) -> u32;
    fn cmdk_is_app_exec_alias(path: *const u16) -> i32;
}

/// Bieżący katalog innego procesu. Działa nawet wtedy, gdy użytkownik zmienił `PROMPT`.
pub fn process_cwd(pid: u32) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32_768];
    let n = unsafe { cmdk_process_cwd(pid, buf.as_mut_ptr(), buf.len() as u32) };
    if n <= 0 {
        return None;
    }
    let mut text = &buf[..n as usize];
    // PEB trzyma ścieżkę z końcowym `\`; zostawiamy go tylko dla katalogu głównego (`C:\`).
    if text.len() > 3 && text.last() == Some(&(b'\\' as u16)) {
        text = &text[..text.len() - 1];
    }
    Some(PathBuf::from(OsString::from_wide(text)))
}

pub fn process_parent(pid: u32) -> Option<u32> {
    match unsafe { cmdk_process_parent(pid) } {
        0 => None,
        p => Some(p),
    }
}

pub fn is_app_exec_alias(path: &Path) -> bool {
    let w: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe { cmdk_is_app_exec_alias(w.as_ptr()) != 0 }
}
