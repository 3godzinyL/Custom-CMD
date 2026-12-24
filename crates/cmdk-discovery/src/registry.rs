//! Warstwa 2: rejestr Windows (tylko odczyt).
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::*;

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn open(root: HKEY, path: &str, view: u32) -> Option<Key> {
    let mut k = null_mut();
    let rc = unsafe { RegOpenKeyExW(root, w(path).as_ptr(), 0, KEY_READ | view, &mut k) };
    (rc == ERROR_SUCCESS).then_some(Key(k))
}

fn read(key: &Key, name: &str) -> Option<String> {
    let (name, mut kind, mut bytes) = (w(name), 0, 0);
    unsafe {
        if RegQueryValueExW(key.0, name.as_ptr(), null(), &mut kind, null_mut(), &mut bytes) != ERROR_SUCCESS
            || !matches!(kind, REG_SZ | REG_EXPAND_SZ)
        {
            return None;
        }
        let mut buf = vec![0u16; (bytes as usize).div_ceil(2) + 1];
        let mut bytes = (buf.len() * 2) as u32;
        if RegQueryValueExW(key.0, name.as_ptr(), null(), &mut kind, buf.as_mut_ptr().cast(), &mut bytes) != ERROR_SUCCESS {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

fn subkeys(key: &Key) -> Vec<String> {
    let mut out = vec![];
    let mut buf = [0u16; 256];
    for i in 0.. {
        let mut len = buf.len() as u32;
        let rc = unsafe {
            RegEnumKeyExW(key.0, i, buf.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut())
        };
        if rc != ERROR_SUCCESS {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    out
}

pub fn read_value(root_machine: bool, path: &str, name: &str) -> Option<String> {
    let root = if root_machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
    read(&open(root, path, 0)?, name)
}

pub fn machine_env(name: &str) -> Option<String> {
    read_value(true, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment", name)
}

pub fn user_env(name: &str) -> Option<String> {
    read_value(false, "Environment", name)
}

const VIEWS: [(HKEY, u32); 4] = [
    (HKEY_CURRENT_USER, KEY_WOW64_64KEY),
    (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
    (HKEY_CURRENT_USER, KEY_WOW64_32KEY),
    (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
];

fn existing(p: String) -> Option<PathBuf> {
    let p = PathBuf::from(crate::env_path::expand_vars(p.trim().trim_matches('"')));
    p.is_file().then_some(p)
}

pub fn app_paths(exe: &str) -> Vec<PathBuf> {
    let path = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{exe}.exe");
    VIEWS.iter().filter_map(|&(root, view)| existing(read(&open(root, &path, view)?, "")?)).collect()
}

pub fn python_core() -> Vec<PathBuf> {
    let base = r"Software\Python\PythonCore";
    let mut out = vec![];
    for (root, view) in VIEWS {
        let Some(key) = open(root, base, view) else { continue };
        for ver in subkeys(&key) {
            let Some(k) = open(root, &format!(r"{base}\{ver}\InstallPath"), view) else { continue };
            let exe = read(&k, "ExecutablePath").or_else(|| read(&k, "").map(|d| format!(r"{}\python.exe", d.trim_end_matches('\\'))));
            out.extend(exe.and_then(existing));
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct InstalledApp {
    pub name: String,
    pub location: PathBuf,
}

/// Lista „Zainstalowane aplikacje” ograniczona do wpisów z podanym katalogiem.
pub fn installed_apps() -> Vec<InstalledApp> {
    let base = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut out = vec![];
    for (root, view) in VIEWS {
        let Some(key) = open(root, base, view) else { continue };
        for sub in subkeys(&key) {
            let Some(k) = open(root, &format!(r"{base}\{sub}"), view) else { continue };
            if let (Some(name), Some(loc)) = (read(&k, "DisplayName"), read(&k, "InstallLocation")) {
                let loc = loc.trim().trim_matches('"').to_owned();
                if !loc.is_empty() {
                    out.push(InstalledApp { name, location: loc.into() });
                }
            }
        }
    }
    out
}
