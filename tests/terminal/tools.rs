//! Prawdziwe narzędzia w prawdziwym cmd: git, npm, cargo i python.
//! Brak narzędzia oznacza niezaliczony test. Pominąć je można tylko jawnie:
//! `CMDK_SKIP_TOOLS=python,cargo`.
#![cfg(windows)]
#[path = "../common/mod.rs"]
mod common;
use common::{wait, Rig};
use std::path::Path;

fn have(tool: &str) -> bool {
    if std::env::var("CMDK_SKIP_TOOLS").is_ok_and(|s| s.split(',').any(|t| t == tool)) {
        eprintln!("pominięto na życzenie: {tool}");
        return false;
    }
    let ok = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .any(|d| ["exe", "cmd"].iter().any(|e| d.join(format!("{tool}.{e}")).is_file()));
    assert!(ok, "Brak „{tool}” w PATH. Zainstaluj je albo ustaw CMDK_SKIP_TOOLS={tool}.");
    true
}

/// Czeka na zakończenie polecenia i zwraca kod z historii.
fn run(r: &Rig, id: &str, cmd: &str, secs: u64) -> i64 {
    r.write(id, &format!("{cmd}\r"));
    let start = std::time::Instant::now();
    while !(r.last()["command"] == cmd && r.last()["durationMs"].is_i64()) {
        assert!(start.elapsed().as_secs() < secs, "„{cmd}” trwa zbyt długo. Ekran:\n{}", r.tail(id));
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    r.last()["exitCode"].as_i64().unwrap_or_else(|| panic!("„{cmd}” bez kodu wyjścia: {}", r.last()))
}

fn ok(r: &Rig, id: &str, cmd: &str, secs: u64) {
    let code = run(r, id, cmd, secs);
    assert_eq!(code, 0, "„{cmd}” zwróciło {code}. Wyjście:\n{}", r.tail(id));
}

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).unwrap();
}

#[test]
fn git_repository() {
    if !have("git") {
        return;
    }
    let r = Rig::new();
    let dir = r.mkdir("repozytorium żółte");
    let id = r.open(&dir);
    ok(&r, &id, "git init -b główna", 30);
    write(&dir, "plik.txt", "treść\n");
    ok(&r, &id, "git add .", 30);
    ok(&r, &id, r#"git -c user.name=Test -c user.email=t@example.com commit -m "zażółć gęślą jaźń""#, 30);
    ok(&r, &id, "git --no-pager -c i18n.logOutputEncoding=utf-8 log --oneline", 30);
    r.wait_output(&id, "1 file changed");
    // Kod błędu i gałąź mają trafić do historii oraz na kartę projektów.
    assert_ne!(run(&r, &id, "git checkout nie-ma-takiej", 30), 0);
    let p = r.call("projects.list", serde_json::json!({ "query": "żółte" }));
    assert_eq!(p[0]["branch"], "główna", "{p}");
}

#[test]
fn npm_scripts_and_install() {
    if !have("npm") || !have("node") {
        return;
    }
    let r = Rig::new();
    let dir = r.mkdir("app");
    write(&r.mkdir("app/dep"), "package.json", r#"{"name":"dep","version":"1.2.3"}"#);
    write(&dir, "package.json", r#"{"name":"app","version":"1.0.0","scripts":{"hello":"node hello.js","fail":"node -e \"process.exit(7)\""}}"#);
    write(&dir, "hello.js", "console.log('skrypt', 6 * 7, process.stdout.isTTY)");
    let id = r.open(&dir);
    // npm.cmd to plik wsadowy: sesja musi wrócić do promptu i zachować kod wyjścia.
    ok(&r, &id, "npm run hello", 60);
    r.wait_output(&id, "skrypt 42 true");
    ok(&r, &id, "npm install ./dep --offline --no-audit --no-fund", 90);
    assert!(dir.join("node_modules/dep/package.json").exists());
    assert_ne!(run(&r, &id, "npm run fail", 60), 0);
}

#[test]
fn cargo_new_and_check() {
    if !have("cargo") {
        return;
    }
    let r = Rig::new();
    let dir = r.mkdir("rust");
    let id = r.open(&dir);
    // Zmienne kompilacji samych testów nie mogą wpłynąć na projekt.
    for v in ["RUSTC_WRAPPER", "CARGO_TARGET_DIR", "CARGO_BUILD_TARGET", "RUSTUP_TOOLCHAIN"] {
        r.exec(&id, &format!("set {v}="));
    }
    ok(&r, &id, "cargo new demo --vcs none", 60);
    r.exec(&id, "cd demo");
    ok(&r, &id, "cargo check --offline", 180);
    r.wait_output(&id, "Finished");
    write(&dir.join("demo/src"), "main.rs", "fn main() { let x: u8 = \"nie\"; }");
    assert_eq!(run(&r, &id, "cargo check --offline", 180), 101);
    r.wait_output(&id, "E0308");
}

#[test]
fn python_script_repl_and_interrupt() {
    if !have("python") {
        return;
    }
    let r = Rig::new();
    let dir = r.mkdir("py");
    write(&dir, "skrypt.py", "import sys\nprint('zażółć', 6 * 7)\nsys.exit(5)\n");
    write(&dir, "petla.py", "import time\nprint('start', flush=True)\nwhile True: time.sleep(0.05)\n");
    let id = r.open(&dir);
    assert_eq!(run(&r, &id, "python skrypt.py", 30), 5);
    r.wait_output(&id, "zażółć 42");

    // Program interaktywny: dopisujemy do REPL, a historia cmd ma o tym nie wiedzieć.
    r.write(&id, "python -q\r");
    wait("REPL", 20, || r.plain(&id).contains(">>>"));
    r.write(&id, "print('wynik', 21 * 2)\r");
    r.wait_output(&id, "wynik 42");
    std::thread::sleep(std::time::Duration::from_millis(700)); // REPL przełącza tryb konsoli przed kolejnym promptem
    r.write(&id, "raise SystemExit\r");
    r.ready(&id);
    assert!(!r.history().iter().any(|h| h["command"].as_str().unwrap().starts_with("print(")));

    r.write(&id, "python petla.py\r");
    r.wait_output(&id, "start");
    r.write(&id, "\x03");
    r.ready(&id);
    r.wait_output(&id, "KeyboardInterrupt");
}
