//! CMDK w konsoli: `cmdk [katalog]`. Działa wewnątrz okna CMD, w którym go uruchomiono.
#![cfg(windows)]
mod app;
mod bar;
mod draw;
mod edit;
mod folders;
mod page;
mod pages;
mod palette;
mod scene;
mod screen;
mod setup;
mod shelf;
mod term;
mod theme;
mod tty;
mod xmas;

use anyhow::{Context, Result};
use app::{App, Msg};
use cmdk_core::{Config, Engine};
use screen::{Frame, Painter};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, Once, OnceLock};
use std::time::{Duration, Instant};
use tty::Tty;
use windows_sys::Win32::System::Console::{SetConsoleCtrlHandler, CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT};

const HELP: &str = "CMDK: centrum developerskie w konsoli CMD

  cmdk               otwórz w bieżącym katalogu
  cmdk <katalog>     otwórz sesję w tym katalogu
  cmdk --no-intro    pomiń animację startową
  cmdk --version     pokaż wersję

Karuzela: ←→ obrót, ↓ zawartość sekcji, Enter otwórz, / paleta.
Tab albo pisanie rozwija CMD, Esc wraca do karuzeli.";

static ENGINE: OnceLock<Arc<Engine>> = OnceLock::new();
static EVENTS: OnceLock<Mutex<mpsc::Sender<Msg>>> = OnceLock::new();
static STOP: Once = Once::new();
/// Obraz już zniknął, trwa samo sprzątanie.
static GONE: AtomicBool = AtomicBool::new(false);

fn stop() {
    GONE.store(true, Ordering::Relaxed);
    STOP.call_once(|| if let Some(e) = ENGINE.get() {
        e.shutdown();
        cmdk_core::halt();
    });
}

/// Zamknięcie okna krzyżykiem: Windows daje pięć sekund. Najpierw animacja, potem sprzątanie.
unsafe extern "system" fn on_close(event: u32) -> i32 {
    if matches!(event, CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT) {
        if let (CTRL_CLOSE_EVENT, Some(tx)) = (event, EVENTS.get()) {
            let _ = tx.lock().unwrap_or_else(|p| p.into_inner()).send(Msg::Close);
            let start = Instant::now();
            while !GONE.load(Ordering::Relaxed) && start.elapsed() < Duration::from_millis(1900) {
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        stop();
        tty::console::restore();
    }
    1
}

fn main() {
    if let Err(e) = run() {
        tty::console::restore();
        eprintln!("CMDK: {e:#}");
        // Okno otwarte z Eksploratora znika razem z programem, więc dajemy czas na przeczytanie.
        if !tty::console::shared_console() {
            eprintln!("\nNaciśnij Enter, aby zamknąć.");
            let _ = std::io::stdin().read_line(&mut String::new());
        }
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    if has("--help") || has("-h") || has("/?") {
        println!("{HELP}");
        return Ok(());
    }
    if has("--version") {
        println!("CMDK {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    // Używa tego instalator.
    if has("--path-add") || has("--path-remove") {
        return setup::path(has("--path-add"));
    }
    let dir = match args.iter().find(|a| !a.starts_with("--")) {
        Some(d) => Some(std::path::absolute(d).ok().filter(|p| p.is_dir()).with_context(|| format!("Nie ma katalogu: {d}"))?),
        // Z Eksploratora katalogiem bieżącym jest folder programu, więc wtedy decyduje silnik (ostatni projekt).
        None => tty::console::shared_console().then(|| std::env::current_dir().ok()).flatten(),
    };
    let tty = match args.iter().find_map(|a| a.strip_prefix("--vt")) {
        Some(size) => {
            let size = size.trim_start_matches('=').split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
            Tty::Vt(tty::vt::Vt::open(size.unwrap_or((120, 30))))
        }
        None => Tty::Console(tty::console::Console::open()?),
    };
    let (tx, rx) = mpsc::channel();
    let events = tx.clone();
    let engine = Engine::start(Config::from_env()?, Arc::new(move |v| drop(events.send(Msg::Engine(v)))))?;
    let _ = ENGINE.set(engine.clone());
    // Raport zapisuje silnik; my najpierw oddajemy konsolę w stanie, w jakim ją zastaliśmy.
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        if std::thread::current().name() == Some("main") && !GUARDED.get() {
            tty::console::restore();
        }
        report(p);
    }));
    unsafe { SetConsoleCtrlHandler(Some(on_close), 1) };

    let _ = EVENTS.set(Mutex::new(tx.clone()));
    tty.listen(tx.clone());
    let mut app = App::new(engine.clone(), tty, tx, dir.map(|d| d.to_string_lossy().into_owned()), !has("--no-intro"))?;
    let result = main_loop(&mut app, &rx);
    stop();
    if let Tty::Vt(v) = &app.tty {
        v.write("\x1b[0m\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[?1004l\x1b[?25h\x1b[?1049l");
    }
    tty::console::restore();
    result
}

thread_local! {
    static GUARDED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Wykonuje kawałek pracy ekranu. Błąd w programie kończy tylko ten kawałek, a nie całą konsolę z sesjami.
fn guard<R>(f: impl FnOnce() -> R) -> Option<R> {
    GUARDED.set(true);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    GUARDED.set(false);
    r.ok()
}

/// Tyle błędów z rzędu oznacza, że powrót do karuzeli nie pomaga.
const FAULTS: u32 = 6;

/// Najdłuższy zapis klatki, jaki uznajemy za zwykłą powolność konsoli.
const SLOW: Duration = Duration::from_millis(80);

fn main_loop(app: &mut App, rx: &mpsc::Receiver<Msg>) -> Result<()> {
    let limit = std::env::var("CMDK_FPS").ok().and_then(|v| v.parse().ok()).unwrap_or(30).clamp(5, 60);
    let (mut frame, mut painter) = (Frame::new(app.size.0, app.size.1), Painter::new());
    let mut last = Instant::now();
    // Wolna konsola dostaje mniej klatek: zapis czeka, aż konsola go przetworzy, więc jego czas to dobra miara.
    let mut cost = Duration::ZERO;
    let (mut faults, mut fault) = (0, Instant::now());
    while !app.quit {
        let pace = app.pace().min(limit);
        let wait = if pace > 0 {
            Duration::from_secs_f32(1.0 / pace as f32).max(cost * 2).saturating_sub(last.elapsed())
        } else if app.dirty {
            Duration::from_millis(12).saturating_sub(last.elapsed())
        } else {
            app.deadline()
        };
        let mut next = if wait.is_zero() { rx.try_recv().ok() } else { rx.recv_timeout(wait).ok() };
        // Serię zdarzeń przetwarzamy razem, ale nie dłużej niż jedną klatkę.
        let busy = Instant::now();
        let mut fine = true;
        while let Some(m) = next {
            fine &= guard(|| app.handle(m)).is_some();
            next = if busy.elapsed() < Duration::from_millis(25) { rx.try_recv().ok() } else { None };
        }
        fine &= guard(|| app.tick()).is_some();
        let due = if pace > 0 { last.elapsed().as_secs_f32() >= 0.9 / pace as f32 } else { app.dirty };
        if fine && (!due || last.elapsed() < cost) {
            continue;
        }
        if let Some((w, h)) = app.tty.resized(app.size) {
            app.handle(Msg::Input(tty::Input::Resize(w, h)));
        }
        let now = Instant::now();
        // Po przerwie animacja rusza od miejsca, w którym stała.
        fine &= guard(|| app.step((now - last).as_secs_f32().min(0.1))).is_some();
        last = now;
        app.dirty = false;
        if (frame.w, frame.h) != app.size {
            frame = Frame::new(app.size.0, app.size.1);
            painter.reset();
            app.tty.write("\x1b[0m\x1b[2J");
        }
        fine &= guard(|| app.draw(&mut frame)).is_some();
        if !fine {
            if fault.elapsed() > Duration::from_secs(20) { faults = 0 }
            (faults, fault) = (faults + 1, Instant::now());
            if faults >= FAULTS { anyhow::bail!("Ekran nie daje się narysować. Raport jest w katalogu danych, w folderze logs.") }
            app.recover();
            painter.reset();
            app.dirty = true;
            continue;
        }
        let out = painter.paint(&frame);
        if !out.is_empty() {
            let t = Instant::now();
            app.tty.write(&out);
            // Zapis potrafi utknąć na długo (zaznaczanie tekstu w konsoli, uśpienie). To nie jest miara jej szybkości.
            cost = (cost * 3 + t.elapsed().min(SLOW)) / 4;
        }
    }
    Ok(())
}
