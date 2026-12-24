//! Wpis katalogu programu w PATH użytkownika, dzięki któremu w każdym CMD działa polecenie `cmdk`.
//! Robi to program, a nie instalator: NSIS obcina długie wartości, a skrócony PATH to zepsuty system.
use anyhow::{bail, Context, Result};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Nowa wartość PATH albo `None`, gdy nie ma czego zmieniać. Pozostałych wpisów nie rusza.
fn edit(path: &str, dir: &str, add: bool) -> Option<String> {
    // Pełna zmiana wielkości liter, bo nazwa użytkownika może mieć polskie znaki.
    let norm = |p: &str| p.trim().trim_matches('"').trim_end_matches('\\').to_lowercase();
    let same = |p: &str| norm(p) == norm(dir);
    match (add, path.split(';').any(same)) {
        (true, false) if path.is_empty() => Some(dir.into()),
        (true, false) => Some(format!("{};{dir}", path.trim_end_matches(';'))),
        (false, true) => Some(path.split(';').filter(|p| !same(p)).collect::<Vec<_>>().join(";")),
        _ => None,
    }
}

pub fn path(add: bool) -> Result<()> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().context("Program nie ma katalogu.")?.to_string_lossy().into_owned();
    let (key, name) = (wide("Environment"), wide("Path"));
    unsafe {
        let mut h: HKEY = null_mut();
        if RegCreateKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, null(), 0, KEY_READ | KEY_WRITE, null(), &mut h, null_mut()) != ERROR_SUCCESS {
            bail!("Nie można otworzyć zmiennych środowiskowych użytkownika.");
        }
        let (mut kind, mut bytes) = (REG_EXPAND_SZ, 0u32);
        let found = RegQueryValueExW(h, name.as_ptr(), null(), &mut kind, null_mut(), &mut bytes);
        let mut buf = vec![0u16; bytes as usize / 2 + 1];
        let read = if found == ERROR_SUCCESS { RegQueryValueExW(h, name.as_ptr(), null(), &mut kind, buf.as_mut_ptr().cast(), &mut bytes) } else { found };
        let known = matches!(kind, REG_SZ | REG_EXPAND_SZ);
        // Przy każdej wątpliwości zostawiamy PATH bez zmian.
        if !(read == ERROR_SUCCESS && known || read == ERROR_FILE_NOT_FOUND) {
            RegCloseKey(h);
            bail!("Nie można odczytać PATH użytkownika. Nic nie zmieniono.");
        }
        let old = if read == ERROR_SUCCESS { String::from_utf16(&buf[..bytes as usize / 2]) } else { Ok(String::new()) };
        let Ok(old) = old else {
            RegCloseKey(h);
            bail!("PATH użytkownika zawiera nieprawidłowe znaki. Nic nie zmieniono.");
        };
        let mut written = ERROR_SUCCESS;
        if let Some(new) = edit(old.trim_end_matches('\0'), &dir, add) {
            let v = wide(&new);
            written = RegSetValueExW(h, name.as_ptr(), 0, kind, v.as_ptr().cast(), v.len() as u32 * 2);
        }
        RegCloseKey(h);
        if written != ERROR_SUCCESS {
            bail!("Nie można zapisać PATH użytkownika (błąd {written}).");
        }
        // Eksplorator czyta zmienne ponownie, więc nowe okna konsoli od razu znają `cmdk`.
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, key.as_ptr() as isize, SMTO_ABORTIFHUNG, 3000, null_mut());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_entry_is_added_once_and_removed_alone() {
        let d = r"C:\Users\Zoś\AppData\Local\CMDK";
        let old = r"%USERPROFILE%\bin;C:\Tools;;";
        let new = edit(old, d, true).unwrap();
        assert_eq!(new, format!(r"%USERPROFILE%\bin;C:\Tools;{d}"));
        assert_eq!(edit(&new, d, true), None);
        assert_eq!(edit(&new.to_uppercase(), &format!("{d}\\"), true), None);
        assert_eq!(edit(&new, d, false).unwrap(), r"%USERPROFILE%\bin;C:\Tools");
        assert_eq!(edit(old, d, false), None);
        assert_eq!(edit("", d, true).unwrap(), d);
    }
}
