//! Uruchamianie rzeczy poza terminalem.
#![cfg(windows)]
use anyhow::{bail, Context, Result};
use std::path::Path;
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Uruchamia aplikację okienkową z folderem jako argumentem. Program żyje dalej po zamknięciu CMDK.
pub fn open_app(exe: &Path, folder: Option<&Path>) -> Result<()> {
    let mut cmd = Command::new(exe);
    if let Some(f) = folder {
        if !f.is_dir() {
            bail!("Katalog nie istnieje: {}", f.display());
        }
        cmd.arg(f).current_dir(f);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.spawn().with_context(|| format!("Nie udało się uruchomić {}", exe.display()))?;
    Ok(())
}

pub fn reveal(dir: &Path) -> Result<()> {
    if !dir.is_dir() {
        bail!("Katalog nie istnieje: {}", dir.display());
    }
    shell_open(&dir.to_string_lossy())
}

/// Tylko https. ShellExecute uruchomiłby też plik lub dowolny zarejestrowany protokół.
pub fn open_url(url: &str) -> Result<()> {
    if !url.starts_with("https://") || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        bail!("Dozwolone są tylko adresy https://");
    }
    shell_open(url)
}

fn shell_open(target: &str) -> Result<()> {
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let rc = unsafe {
        ShellExecuteW(null_mut(), w("open").as_ptr(), w(target).as_ptr(), null(), null(), SW_SHOWNORMAL)
    };
    if rc as usize <= 32 {
        bail!("Windows nie otworzył: {target} (kod {})", rc as usize);
    }
    Ok(())
}
