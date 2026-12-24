//! Warstwa 4: potwierdzenie, że plik naprawdę działa, i odczyt wersji.
use anyhow::{bail, Context, Result};
use cmdk_security::job::{Job, JobOptions};
use std::io::Read;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const TIMEOUT: Duration = Duration::from_secs(12);

/// Ile procesów jest właśnie w trakcie uruchamiania i czy wolno zaczynać następne.
static STARTING: AtomicUsize = AtomicUsize::new(0);
static CLOSING: AtomicBool = AtomicBool::new(false);

/// Wywołać tuż przed końcem programu. Windows tworzy proces wstrzymany i wznawia go z naszego wątku.
/// Koniec programu pomiędzy tymi krokami zostawiłby w pamięci proces, który nigdy nie ruszy.
pub fn halt() {
    CLOSING.store(true, Ordering::SeqCst);
    let start = Instant::now();
    while STARTING.load(Ordering::SeqCst) > 0 && start.elapsed() < Duration::from_secs(1) {
        std::thread::sleep(Duration::from_millis(2));
    }
}

struct Starting;

impl Starting {
    fn begin() -> Self {
        STARTING.fetch_add(1, Ordering::SeqCst);
        if CLOSING.load(Ordering::SeqCst) {
            STARTING.fetch_sub(1, Ordering::SeqCst);
            // Wynik „nie działa” trafiłby do bazy, więc wątek po prostu czeka na koniec programu.
            loop {
                std::thread::park();
            }
        }
        Self
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        STARTING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Uruchamia narzędzie bez okna, z limitem czasu. Całe drzewo procesów ginie razem z grupą.
pub fn version(exe: &Path, args: &[&str]) -> Result<String> {
    let starting = Starting::begin();
    let mut child = Command::new(exe)
        .args(args)
        .env("PATH", crate::env_path::joined())
        .env("NO_COLOR", "1")
        .env("NO_UPDATE_NOTIFIER", "1")
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .env("DOTNET_NOLOGO", "1")
        .current_dir(std::env::temp_dir()) // lokalne .nvmrc czy global.json nie mogą zmienić wyniku
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .context("Nie udało się uruchomić pliku")?;
    let job = Job::new(JobOptions { kill_on_close: true, ..Default::default() })?;
    let _ = job.assign(child.as_raw_handle());
    drop(starting);

    let read = |s: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = vec![];
            if let Some(s) = s {
                let _ = s.take(64 << 10).read_to_end(&mut buf);
            }
            buf
        })
    };
    let out = read(child.stdout.take().map(|s| Box::new(s) as _));
    let err = read(child.stderr.take().map(|s| Box::new(s) as _));

    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if start.elapsed() > TIMEOUT {
            job.terminate();
            let _ = child.kill();
            bail!("Brak odpowiedzi przez {} s.", TIMEOUT.as_secs());
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    // Potomek, który przeżył rodzica, trzymałby potok otwarty bez końca.
    job.terminate();
    let text = decode(&out.join().unwrap_or_default()) + "\n" + &decode(&err.join().unwrap_or_default());
    // cl.exe bez argumentów kończy się różnie zależnie od wersji, więc liczy się samo wypisanie numeru.
    if !status.success() && !args.is_empty() {
        let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("bez komunikatu").trim();
        bail!("Kod wyjścia {}: {}", status.code().unwrap_or(-1), first.chars().take(160).collect::<String>());
    }
    parse_version(&text).context("Narzędzie nie podało numeru wersji.")
}

/// `wsl.exe` wypisuje UTF-16LE, reszta UTF-8 lub stronę kodową.
fn decode(b: &[u8]) -> String {
    if b.len() >= 4 && b[1] == 0 && b[3] == 0 {
        let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&u);
    }
    String::from_utf8_lossy(b).into_owned()
}

/// Pierwszy ciąg `liczba.liczba[.liczba…]`.
pub fn parse_version(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && (b[i].is_ascii_digit() || (b[i] == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit))) {
            i += 1;
        }
        if text[start..i].contains('.') {
            return Some(text[start..i].to_owned());
        }
    }
    // Wczesne wydania JDK podają samą liczbę: `javac 21`
    text.split_whitespace().nth(1).filter(|t| t.bytes().all(|c| c.is_ascii_digit())).map(str::to_owned)
}

pub fn file_version(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    let p: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let size = GetFileVersionInfoSizeW(p.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(p.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let (mut info, mut len) = (std::ptr::null_mut(), 0);
        let root = [b'\\' as u16, 0];
        if VerQueryValueW(data.as_ptr().cast(), root.as_ptr(), &mut info, &mut len) == 0 || info.is_null() {
            return None;
        }
        let i = &*(info as *const VS_FIXEDFILEINFO);
        let (ms, ls) = (i.dwProductVersionMS, i.dwProductVersionLS);
        let v = format!("{}.{}.{}", ms >> 16, ms & 0xffff, ls >> 16);
        (v != "0.0.0").then_some(v)
    }
}

#[test]
fn versions() {
    for (text, want) in [
        ("v22.24.0", Some("22.24.0")),
        ("git version 2.47.1.windows.2", Some("2.47.1")),
        ("go version go1.27.5 windows/amd64", Some("1.27.5")),
        ("Python 3.14.11", Some("3.14.11")),
        ("gcc.exe (MinGW-W64 x86_64) 14.2.0", Some("14.2.0")),
        ("javac 21", Some("21")),
        ("Microsoft (R) C/C++ Optimizing Compiler Version 19.44.35207 for x64", Some("19.44.35207")),
        ("command not found", None),
    ] {
        assert_eq!(parse_version(text).as_deref(), want, "{text}");
    }
}
