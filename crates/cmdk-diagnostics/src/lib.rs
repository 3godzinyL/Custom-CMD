//! Dziennik, raporty awarii i `/doctor`.
#![cfg(windows)]
use anyhow::Result;
use cmdk_discovery::{env_path, registry};
use serde::Serialize;
use serde_json::{json, Value};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Win32::System::SystemInformation::{GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, OSVERSIONINFOW, SYSTEM_INFO};
use windows_sys::Win32::UI::Shell::IsUserAnAdmin;

const MAX_LOG: u64 = 1 << 20;

#[derive(Clone)]
pub struct Log {
    dir: PathBuf,
    file: Arc<Mutex<File>>,
}

fn unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// `RRRR-MM-DD GG:MM:SS` w UTC, bez dodatkowej biblioteki.
pub fn timestamp(secs: u64) -> String {
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}Z", rem / 3600, rem / 60 % 60, rem % 60)
}

impl Log {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join("cmdk.log");
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG) {
            let _ = std::fs::rename(&path, dir.join("cmdk.old.log"));
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Self { dir: dir.into(), file: Arc::new(Mutex::new(file)) })
    }

    /// Do dziennika nie trafiają treści poleceń ani wyjście terminala.
    pub fn write(&self, level: &str, msg: &str) {
        if let Ok(mut f) = self.file.lock() {
            let _ = writeln!(f, "{} {level:<5} {msg}", timestamp(unix()));
        }
    }

    /// Każda panika w dowolnym wątku zostawia osobny plik z opisem i stosem.
    pub fn install_panic_hook(&self) {
        let log = self.clone();
        let default = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let trace = std::backtrace::Backtrace::force_capture();
            let name = format!("crash-{}.txt", unix());
            let body = format!("CMDK {}\n{}\n\n{info}\n\n{trace}\n", env!("CARGO_PKG_VERSION"), timestamp(unix()));
            let _ = std::fs::write(log.dir.join(&name), body);
            log.write("PANIC", &format!("{info} (raport: {name})"));
            default(info);
        }));
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn crashes(&self) -> usize {
        std::fs::read_dir(&self.dir)
            .map(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("crash-")).count())
            .unwrap_or(0)
    }
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Ok,
    Warn,
    Fail,
}

#[derive(Serialize, Clone, Debug)]
pub struct Check {
    pub name: String,
    pub level: Level,
    pub detail: String,
}

pub fn windows_version() -> (u32, u32, u32) {
    unsafe {
        let mut v: OSVERSIONINFOW = std::mem::zeroed();
        v.dwOSVersionInfoSize = std::mem::size_of::<OSVERSIONINFOW>() as u32;
        RtlGetVersion(&mut v);
        (v.dwMajorVersion, v.dwMinorVersion, v.dwBuildNumber)
    }
}

pub fn doctor(log: &Log, data_dir: &Path, db_integrity: Result<String>, cmd: Option<PathBuf>) -> Vec<Check> {
    let mut out = vec![];
    let mut add = |name: &str, level, detail: String| out.push(Check { name: name.into(), level, detail });
    use Level::*;

    let (maj, min, build) = windows_version();
    let ok = build >= 17_763;
    add("Windows i ConPTY", if ok { Ok } else { Fail },
        format!("Windows {maj}.{min}.{build}{}", if ok { "" } else { ". Wymagana kompilacja 17763 (1809) lub nowsza" }));
    match cmd {
        Some(p) => add("Powłoka", Ok, p.display().to_string()),
        None => add("Powłoka", Fail, "Brak cmd.exe w katalogu System32".into()),
    }
    match db_integrity {
        Result::Ok(s) if s == "ok" => add("Baza danych", Ok, "Kontrola spójności przeszła".into()),
        Result::Ok(s) => add("Baza danych", Fail, s),
        Err(e) => add("Baza danych", Fail, e.to_string()),
    }
    let probe = data_dir.join(".write-test");
    match std::fs::write(&probe, b"x").and_then(|_| std::fs::remove_file(&probe)) {
        Result::Ok(()) => add("Katalog danych", Ok, data_dir.display().to_string()),
        Err(e) => add("Katalog danych", Fail, format!("{}: {e}", data_dir.display())),
    }
    let dirs = env_path::dirs();
    let missing: Vec<String> = dirs.iter().filter(|d| !d.is_dir()).map(|d| d.display().to_string()).collect();
    if missing.is_empty() {
        add("PATH", Ok, format!("{} katalogów, wszystkie istnieją", dirs.len()));
    } else {
        add("PATH", Warn, format!("Nieistniejące katalogi ({} z {}): {}", missing.len(), dirs.len(), missing.join("; ")));
    }
    let autorun = [true, false].iter().find_map(|&m| registry::read_value(m, r"Software\Microsoft\Command Processor", "AutoRun"));
    match autorun.filter(|a| !a.trim().is_empty()) {
        Some(a) => add("AutoRun cmd.exe", Warn, format!("Każda sesja cmd zaczyna od: {a}. Jeśli zmienia PROMPT, CMDK może gorzej śledzić polecenia.")),
        None => add("AutoRun cmd.exe", Ok, "Brak".into()),
    }
    if unsafe { IsUserAnAdmin() } != 0 {
        add("Uprawnienia", Warn, "CMDK działa jako administrator. Wszystkie polecenia dziedziczą te uprawnienia.".into());
    } else {
        add("Uprawnienia", Ok, "Zwykły użytkownik".into());
    }
    match log.crashes() {
        0 => add("Raporty awarii", Ok, "Brak".into()),
        n => add("Raporty awarii", Warn, format!("{n} w {}", log.dir().display())),
    }
    out
}

pub fn system_info() -> Value {
    let (maj, min, build) = windows_version();
    let (cpus, total, free) = unsafe {
        let mut si: SYSTEM_INFO = std::mem::zeroed();
        GetSystemInfo(&mut si);
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        GlobalMemoryStatusEx(&mut m);
        (si.dwNumberOfProcessors, m.ullTotalPhys, m.ullAvailPhys)
    };
    let nt = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    json!({
        "product": registry::read_value(true, nt, "ProductName"),
        "release": registry::read_value(true, nt, "DisplayVersion"),
        "version": format!("{maj}.{min}.{build}"),
        "cpu": registry::read_value(true, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").map(|s| s.trim().to_owned()),
        "threads": cpus,
        "memoryTotal": total,
        "memoryFree": free,
        "computer": std::env::var("COMPUTERNAME").ok(),
        "user": std::env::var("USERNAME").ok(),
        "arch": std::env::consts::ARCH,
    })
}

#[test]
fn dates() {
    assert_eq!(timestamp(0), "1970-01-01 00:00:00Z");
    assert_eq!(timestamp(951_782_400), "2000-02-29 00:00:00Z");
    assert_eq!(timestamp(1_798_000_000), "2026-12-23 04:26:40Z");
}
