//! Zachowanie prawdziwego cmd.exe w ConPTY.
#![cfg(windows)]
#[path = "../common/mod.rs"]
mod common;
use common::{wait, Rig};
use serde_json::json;
use std::time::{Duration, Instant};

fn is_wine() -> bool {
    std::path::Path::new(r"C:\windows\system32\winecfg.exe").exists()
}

#[test]
fn builtins_and_environment() {
    let r = Rig::new();
    let dir = r.mkdir("a b");
    let id = r.open(&dir);
    r.exec(&id, "echo wynik-%CMDK_SESSION%");
    r.wait_output(&id, &format!("wynik-{id}"));
    r.exec(&id, "set CMDK_TEST=trwa");
    r.exec(&id, "echo [%CMDK_TEST%]");
    r.wait_output(&id, "[trwa]");
    r.exec(&id, "mkdir pod");
    r.exec(&id, "dir /b");
    r.wait_output(&id, "\r\npod\r\n");
    r.exec(&id, "where cmd");
    wait("where", 5, || r.output(&id).to_lowercase().contains("cmd.exe"));
}

#[test]
fn directory_changes_are_tracked() {
    let r = Rig::new();
    let dir = r.mkdir("start");
    let sub = r.mkdir(r"start\pod katalog");
    let id = r.open(&dir);
    r.exec(&id, "cd \"pod katalog\"");
    assert_eq!(r.cwd(&id).to_lowercase(), sub.to_string_lossy().to_lowercase());
    r.exec(&id, "cd ..");
    assert_eq!(r.cwd(&id).to_lowercase(), dir.to_string_lossy().to_lowercase());
    // /cd z palety: ścieżka ze spacją, względna i z ukośnikami uniksowymi
    r.call("session.cd", json!({ "session": id, "path": "pod katalog/." }));
    std::thread::sleep(Duration::from_millis(100));
    r.ready(&id);
    assert_eq!(r.cwd(&id).to_lowercase(), sub.to_string_lossy().to_lowercase());
}

#[test]
fn polish_characters() {
    let r = Rig::new();
    let dir = r.mkdir("zażółć gęślą");
    let id = r.open(&dir);
    assert!(r.cwd(&id).ends_with("zażółć gęślą"));
    r.exec(&id, "echo ZAŻÓŁĆ gęślą jaźń");
    assert!(r.output(&id).matches("ZAŻÓŁĆ gęślą jaźń").count() >= 2, "echo i wynik:\n{}", r.output(&id));
    assert_eq!(r.last()["command"], "echo ZAŻÓŁĆ gęślą jaźń");
}

#[test]
fn exit_codes_and_duration() {
    let r = Rig::new();
    let id = r.open(&r.mkdir("x"));
    r.exec(&id, "cmd /c exit 3");
    assert_eq!(r.last()["exitCode"], 3);
    r.exec(&id, "cmd /c exit 0");
    assert_eq!(r.last()["exitCode"], 0);
    r.exec(&id, "echo wbudowane");
    assert!(r.last()["exitCode"].is_null(), "polecenie wbudowane nie ma własnego kodu");
    r.exec(&id, "ping -n 3 127.0.0.1");
    let ms = r.last()["durationMs"].as_i64().unwrap();
    assert!((1500..8000).contains(&ms), "czas: {ms} ms");
}

#[test]
fn ctrl_c_interrupts() {
    let r = Rig::new();
    let id = r.open(&r.mkdir("x"));
    r.write(&id, "ping -n 60 127.0.0.1\r");
    wait("start ping", 5, || r.state(&id) == "running");
    std::thread::sleep(Duration::from_millis(1200));
    let t = Instant::now();
    r.write(&id, "\x03");
    if is_wine() {
        // cmd z Wine czasem gubi prompt, gdy jego obsługa Ctrl+C pisze równocześnie z nim. Enter go odtwarza.
        std::thread::sleep(Duration::from_secs(2));
        if r.state(&id) != "prompt" {
            r.write(&id, "\r");
        }
    }
    r.ready(&id);
    assert!(t.elapsed() < Duration::from_secs(5));
    r.exec(&id, "echo dalej-dziala");
    r.wait_output(&id, "\ndalej-dziala");
}

#[test]
fn interactive_program_reads_input() {
    let r = Rig::new();
    let id = r.open(&r.mkdir("x"));
    r.write(&id, "set /p IMIE=Podaj: \r");
    r.wait_output(&id, "Podaj:");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(r.state(&id), "running");
    r.write(&id, "Zofia\r");
    r.ready(&id);
    r.exec(&id, "echo [%IMIE%]");
    r.wait_output(&id, "[Zofia]");
    // odpowiedź dla programu nie jest poleceniem
    assert!(!r.history().iter().any(|h| h["command"] == "Zofia"));
}

#[test]
fn recalled_command_is_read_from_screen() {
    let r = Rig::new();
    let id = r.open(&r.mkdir("x"));
    r.exec(&id, "echo pierwsze");
    r.write(&id, "\x1b[A"); // strzałka w górę
    std::thread::sleep(Duration::from_millis(150));
    r.write(&id, "-x\r");
    std::thread::sleep(Duration::from_millis(100));
    r.ready(&id);
    assert_eq!(r.last()["command"], "echo pierwsze-x");
}

#[test]
fn pasted_lines_are_separate_commands() {
    let r = Rig::new();
    let id = r.open(&r.mkdir("x"));
    r.write(&id, "echo raz\recho dwa\recho trzy\r");
    wait("trzy wpisy", 10, || r.history().len() == 3);
    let got: Vec<_> = r.history().iter().rev().map(|h| h["command"].as_str().unwrap().to_owned()).collect();
    assert_eq!(got, ["echo raz", "echo dwa", "echo trzy"]);
    r.ready(&id);
}

#[test]
fn long_output_is_complete() {
    let r = Rig::new();
    let id = r.open(&r.mkdir("x"));
    r.write(&id, "for /l %i in (1,1,3000) do @echo wiersz-%i-koniec\r");
    wait("ostatni wiersz", 60, || r.output(&id).contains("wiersz-3000-koniec"));
    r.ready(&id);
    let out = r.output(&id);
    for i in [1, 2, 777, 1500, 2999] {
        assert!(out.contains(&format!("wiersz-{i}-koniec")), "brak wiersza {i}");
    }
    // odtworzenie widoku po przeładowaniu interfejsu
    let snap = r.call("session.snapshot", json!({ "id": id }));
    assert!(snap["data"].as_str().unwrap().contains("wiersz-3000-koniec"));
}

/// Nie jest samodzielnym testem: `resize_reaches_the_shell` uruchamia ten plik wewnątrz sesji,
/// żeby odczytać rozmiar tak, jak widzi go program w konsoli.
#[test]
fn print_console_size() {
    use windows_sys::Win32::System::Console::{GetConsoleScreenBufferInfo, GetStdHandle, STD_OUTPUT_HANDLE};
    if std::env::var_os("CMDK_PRINT_SIZE").is_none() {
        return;
    }
    let mut i = unsafe { std::mem::zeroed() };
    assert_ne!(unsafe { GetConsoleScreenBufferInfo(GetStdHandle(STD_OUTPUT_HANDLE), &mut i) }, 0);
    println!("rozmiar={}x{}.", i.srWindow.Right - i.srWindow.Left + 1, i.srWindow.Bottom - i.srWindow.Top + 1);
}

#[test]
fn resize_reaches_the_shell() {
    let r = Rig::new();
    let id = r.open(&r.mkdir("x"));
    r.exec(&id, "set CMDK_PRINT_SIZE=1");
    let probe = format!("\"{}\" --exact print_console_size --nocapture", std::env::current_exe().unwrap().display());
    for (cols, rows) in [(100, 30), (63, 20), (141, 44)] {
        r.call("session.resize", json!({ "id": id, "cols": cols, "rows": rows }));
        std::thread::sleep(Duration::from_millis(200));
        r.exec(&id, &probe);
        r.wait_output(&id, &format!("rozmiar={cols}x{rows}."));
        if is_wine() {
            eprintln!("NIE SPRAWDZONO zmiany rozmiaru: ResizePseudoConsole w Wine to atrapa. Uruchom na Windows.");
            return;
        }
    }
}

#[test]
fn parallel_sessions_are_isolated() {
    let r = Rig::new();
    let ids: Vec<String> = (0..4).map(|i| r.open(&r.mkdir(&format!("d{i}")))).collect();
    for (i, id) in ids.iter().enumerate() {
        r.write(id, &format!("set NR=sesja{i}\r"));
    }
    for (i, id) in ids.iter().enumerate() {
        std::thread::sleep(Duration::from_millis(60));
        r.ready(id);
        r.exec(id, "echo =%NR%=");
        r.wait_output(id, &format!("=sesja{i}="));
        assert!(r.cwd(id).ends_with(&format!("d{i}")));
    }
}

#[test]
fn closing_a_session_ends_child_processes() {
    let r = Rig::new();
    let id = r.open(&r.mkdir("x"));
    r.write(&id, "ping -n 100 127.0.0.1\r");
    let pids = || {
        let v = r.call("session.processes", json!({ "id": id }));
        v.as_array().unwrap().iter().map(|p| (p["name"].as_str().unwrap().to_lowercase(), p["pid"].as_u64().unwrap() as u32)).collect::<Vec<_>>()
    };
    wait("proces ping", 5, || pids().iter().any(|p| p.0 == "ping.exe"));
    let ping = pids().into_iter().find(|p| p.0 == "ping.exe").unwrap().1;
    let handle = cmdk_security::job::ChildProcess::open(ping).unwrap();
    assert!(handle.exit_code().is_none());
    r.call("session.close", json!({ "id": id }));
    wait("koniec ping", 6, || handle.exit_code().is_some());
}

#[test]
fn killing_a_child_returns_the_prompt() {
    let r = Rig::new();
    let id = r.open(&r.mkdir("x"));
    r.write(&id, "ping -n 100 127.0.0.1\r");
    let find = || {
        let v = r.call("session.processes", json!({ "id": id }));
        v.as_array().unwrap().iter().find(|p| p["name"].as_str().unwrap().eq_ignore_ascii_case("ping.exe")).map(|p| p["pid"].clone())
    };
    wait("proces ping", 5, || find().is_some());
    // cmd.exe z Wine uruchamia program ponownie, jeśli zginął przed końcem startu, więc czekamy na jego pierwszy napis.
    r.wait_output(&id, "127.0.0.1 [");
    let pid = find().unwrap();
    assert!(r.engine.call("session.kill", json!({ "id": id, "pid": 4 })).is_err(), "obcy proces");
    r.call("session.kill", json!({ "id": id, "pid": pid }));
    r.ready(&id);
}

#[test]
fn exit_reports_shell_code() {
    let r = Rig::new();
    let id = r.open(&r.mkdir("x"));
    r.write(&id, "exit 7\r");
    wait("zdarzenie exited", 8, || r.events.lock().unwrap().iter().any(|e| e["type"] == "exited" && e["id"] == id.as_str() && e["code"] == 7));
}

#[test]
fn custom_prompt_without_markers_still_works() {
    let r = Rig::new();
    let id = r.open(&r.mkdir("x"));
    r.write(&id, "prompt $P$G\r"); // usuwa niewidoczne znaczniki
    std::thread::sleep(Duration::from_millis(100));
    r.ready(&id);
    r.exec(&id, "echo bez-znacznikow");
    assert_eq!(r.last()["command"], "echo bez-znacznikow");
    assert!(!r.last()["durationMs"].is_null());
}

/// Polecenia wysyłane natychmiast po powrocie promptu: spóźniony znacznik nie może zakończyć następnego.
#[test]
fn rapid_commands_keep_their_exit_codes() {
    let r = Rig::new();
    let id = r.open(&r.mkdir("katalog o dość długiej nazwie"));
    for i in 1..=25 {
        let cmd = format!("cmd /d /c exit {i}");
        r.write(&id, &format!("{cmd}\r"));
        let start = Instant::now();
        while !(r.last()["command"] == cmd.as_str() && r.last()["durationMs"].is_i64()) {
            assert!(start.elapsed() < Duration::from_secs(10), "„{cmd}” nie skończyło się: {}\n{}", r.last(), r.log(&id));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(r.last()["exitCode"], i, "{}", r.last());
    }
}

/// Zawinięcie wiersza przerysowuje prompt razem ze znacznikiem; to nie jest nowy prompt.
#[test]
fn wrapped_command_line_is_not_a_new_prompt() {
    let r = Rig::new();
    let id = r.open(&r.mkdir("katalog o bardzo długiej nazwie, żeby prompt zajął ponad jeden wiersz ekranu sesji"));
    let cmd = format!("cmd /d /c \"echo {} & ping -n 2 127.0.0.1 >nul & exit 9\"", "x".repeat(110));
    r.write(&id, &format!("{cmd}\r"));
    wait("koniec polecenia", 15, || r.last()["command"] == cmd.as_str() && r.last()["durationMs"].is_i64());
    assert_eq!(r.last()["exitCode"], 9, "{}", r.last());
}
