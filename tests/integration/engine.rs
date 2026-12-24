//! Silnik jako całość: trwałość, odtwarzanie po awarii, sekrety, pluginy, agenci, paleta.
#![cfg(windows)]
#[path = "../common/mod.rs"]
mod common;
use common::{start_engine, wait, Rig};
use serde_json::{json, Value};
use std::time::Duration;

#[test]
fn history_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    {
        let (engine, _) = start_engine(&data);
        let id = engine.call("session.create", json!({ "cwd": dir.path() })).unwrap()["id"].as_str().unwrap().to_owned();
        let ready = || engine.call("session.list", json!({})).unwrap()[0]["state"] == "prompt";
        wait("prompt", 15, ready);
        engine.call("session.write", json!({ "id": id, "data": "echo zapamiętaj\r" })).unwrap();
        wait("wpis z czasem", 10, || !engine.call("history.query", json!({})).unwrap()[0]["durationMs"].is_null());
        engine.shutdown();
    }
    let (engine, _) = start_engine(&data);
    let h = engine.call("history.query", json!({ "text": "ZAPAM echo" })).unwrap();
    assert_eq!(h[0]["command"], "echo zapamiętaj");
    let boot = engine.call("app.bootstrap", json!({})).unwrap();
    assert_eq!(boot["recovery"], json!([]), "po zwykłym zamknięciu nie ma czego odtwarzać");
    engine.shutdown();
}

#[test]
fn unfinished_sessions_are_offered_after_crash() {
    let r = Rig::new();
    let dir = r.mkdir("projekt");
    let id = r.open(&dir);
    r.write(&id, "ping -n 30 127.0.0.1\r");
    wait("ping", 5, || r.state(&id) == "running");
    std::thread::sleep(Duration::from_millis(200));
    // Kopia bazy z chwili „awarii”: proces nie zdążył posprzątać.
    let data2 = r.dir.path().join("data2");
    std::fs::create_dir_all(&data2).unwrap();
    for f in ["cmdk.db", "cmdk.db-wal"] {
        std::fs::copy(r.dir.path().join("data").join(f), data2.join(f)).unwrap();
    }
    let (engine, _) = start_engine(&data2);
    let boot = engine.call("app.bootstrap", json!({})).unwrap();
    assert_eq!(boot["recovery"].as_array().unwrap().len(), 1);
    assert_eq!(boot["recovery"][0]["running"], "ping -n 30 127.0.0.1");
    let restored = engine.call("recovery.restore", json!({})).unwrap();
    assert_eq!(restored[0]["cwd"].as_str().unwrap().to_lowercase(), dir.to_string_lossy().to_lowercase());
    // historia przerwanego polecenia też przetrwała
    assert_eq!(engine.call("history.query", json!({})).unwrap()[0]["command"], "ping -n 30 127.0.0.1");
    engine.shutdown();
}

#[test]
fn damaged_database_is_set_aside() {
    let dir = tempfile::tempdir().unwrap();
    let garbage = b"to nie jest baza SQLite, tylko uszkodzony plik".repeat(100);
    std::fs::write(dir.path().join("cmdk.db"), &garbage).unwrap();
    let (engine, _) = start_engine(dir.path());
    assert_eq!(engine.call("history.query", json!({})).unwrap(), json!([]));
    let kept = std::fs::read_dir(dir.path()).unwrap().flatten().find(|e| e.file_name().to_string_lossy().contains("corrupt-"));
    assert_eq!(std::fs::read(kept.expect("kopia uszkodzonej bazy").path()).unwrap(), garbage);
    engine.shutdown();
}

#[test]
fn secrets_never_reach_disk_in_plain_text() {
    let r = Rig::new();
    let id = r.open(&r.mkdir("x"));
    r.exec(&id, "set API_TOKEN=supertajne987");
    let h = r.last();
    assert_eq!(h["command"], "set API_TOKEN=••••••");
    assert_eq!(h["sensitive"], true);
    assert_eq!(r.call("history.reveal", json!({ "row": h["id"] })), "set API_TOKEN=supertajne987");
    for f in walk(&r.dir.path().join("data")) {
        let body = std::fs::read(&f).unwrap_or_default();
        assert!(!body.windows(12).any(|w| w == b"supertajne98"), "sekret w {}", f.display());
    }
}

fn walk(d: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(d).unwrap().flatten() {
        if e.path().is_dir() { out.extend(walk(&e.path())) } else { out.push(e.path()) }
    }
    out
}

#[test]
fn history_filters_favorites_and_rerun() {
    let r = Rig::new();
    let (a, b) = (r.mkdir("a"), r.mkdir("b"));
    let id = r.open(&a);
    r.exec(&id, "echo jeden");
    r.exec(&id, "echo jeden");
    r.exec(&id, "cmd /c exit 5");
    r.call("session.cd", json!({ "session": id, "path": b }));
    std::thread::sleep(Duration::from_millis(100));
    r.ready(&id);
    r.exec(&id, "echo dwa");

    let q = |f| r.call("history.query", f).as_array().unwrap().clone();
    let grouped = q(json!({ "text": "jeden" }));
    assert_eq!((grouped.len(), grouped[0]["runs"].as_i64()), (1, Some(2)));
    assert_eq!(q(json!({ "failed": true }))[0]["command"], "cmd /c exit 5");
    let here = q(json!({ "cwd": b }));
    assert_eq!((here.len(), here[0]["command"].as_str()), (1, Some("echo dwa")));
    assert!(q(json!({ "since": i64::MAX - 1 })).is_empty());

    r.call("history.favorite", json!({ "row": grouped[0]["id"], "on": true }));
    assert_eq!(q(json!({ "favorites": true })).len(), 1);
    r.call("history.clear", json!({}));
    assert_eq!(q(json!({})).len(), 1, "ulubione zostają");

    let res = r.call("history.run", json!({ "row": grouped[0]["id"], "session": id, "here": true }));
    assert_eq!((res["id"].as_str(), res["opened"].as_bool()), (Some(id.as_str()), Some(false)));
    wait("ponowne wykonanie", 5, || q(json!({ "text": "jeden", "allRuns": true })).len() == 3);
    r.ready(&id);
    // zajęta sesja: polecenie trafia do nowej karty z tym samym katalogiem
    r.write(&id, "ping -n 30 127.0.0.1\r");
    wait("ping", 5, || r.state(&id) == "running");
    let res = r.call("session.run", json!({ "session": id, "command": "echo obok" }));
    assert_eq!(res["opened"], true);
    let new = res["id"].as_str().unwrap();
    r.wait_output(new, "\nobok");
    assert_eq!(r.cwd(new).to_lowercase(), b.to_string_lossy().to_lowercase());
}

#[test]
fn projects_are_recorded_from_sessions() {
    let r = Rig::new();
    let repo = r.mkdir("Privoty");
    let sub = r.mkdir(r"Privoty\src");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    std::fs::write(repo.join(".git").join("HEAD"), "ref: refs/heads/feature/x\n").unwrap();
    std::fs::write(repo.join("package.json"), "{}").unwrap();
    r.open(&sub);
    let list = || r.call("projects.list", json!({}));
    wait("projekt na liście", 5, || !list().as_array().unwrap().is_empty());
    let p = &list()[0];
    assert_eq!((p["name"].as_str(), p["isGit"].as_bool(), p["branch"].as_str()), (Some("Privoty"), Some(true), Some("feature/x")));
    assert_eq!(p["stack"], json!(["Node"]));
    assert_eq!(p["lastDir"].as_str().unwrap().to_lowercase(), sub.to_string_lossy().to_lowercase());
    r.call("projects.remove", json!({ "path": p["path"] }));
    assert_eq!(list(), json!([]));
    assert!(repo.is_dir(), "usunięcie z listy nie rusza dysku");
}

#[test]
fn slash_palette_browses_directories() {
    let r = Rig::new();
    let root = r.mkdir("korzen");
    for d in ["alfa", "alba", "beta"] {
        r.mkdir(&format!(r"korzen\{d}"));
    }
    let id = r.open(&root);
    let labels = |q: String| -> Vec<String> {
        let v = r.call("palette.query", json!({ "query": q, "session": id }));
        v["items"].as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap().to_lowercase()).collect()
    };
    // Agent, którego nie ma na komputerze, nie może wyprzedzać działających poleceń.
    assert_eq!(labels("/co".into())[..], ["/commands", "/config", "/copy", "/codex"]);
    let base = root.to_string_lossy().to_lowercase();
    assert_eq!(labels(format!(r"/cd {}\al", root.display())), [format!(r"{base}\alba"), format!(r"{base}\alfa")]);
    assert_eq!(labels(r"/cd .\b".into()), [format!(r"{base}\beta")]);
}

#[test]
fn plugins_require_consent_and_detect_changes() {
    let r = Rig::new();
    let dir = r.dir.path().join(r"data\plugins\demo");
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = |run: &str| {
        json!({ "api": 1, "id": "demo", "name": "Demo", "version": "1.0.0", "permissions": ["terminal.run"],
                "commands": [{ "name": "demo", "description": "Test", "run": run }] }).to_string()
    };
    std::fs::write(dir.join("plugin.json"), manifest("echo a")).unwrap();
    let state = || r.call("plugins.list", json!({}))["items"][0].clone();
    let offered = || !r.call("palette.query", json!({ "query": "/demo" }))["items"].as_array().unwrap().is_empty();
    assert_eq!(state()["state"], "DISABLED");
    assert!(!offered());
    r.call("plugins.enable", json!({ "id": "demo", "digest": state()["digest"] }));
    assert!(offered());
    let old = state()["digest"].clone();
    std::fs::write(dir.join("plugin.json"), manifest("del /q *")).unwrap();
    assert_eq!(state()["state"], "MODIFIED");
    assert!(!offered(), "zmieniony plugin nie działa bez ponownej zgody");
    assert!(r.engine.call("plugins.enable", json!({ "id": "demo", "digest": old })).is_err());
    std::fs::write(dir.join("plugin.json"), manifest("echo a").replace("\"terminal.run\"", "")).unwrap();
    assert_eq!(state()["state"], "INVALID");
}

#[test]
fn cli_agent_starts_in_chosen_project() {
    let r = Rig::new();
    let bin = r.mkdir("bin agentow");
    std::fs::write(bin.join("claude.cmd"), "@echo off\r\nif \"%1\"==\"--version\" (echo 2.1.357) else (echo AGENT W %CD%)\r\n").unwrap();
    let path = std::env::var("PATH").unwrap();
    std::env::set_var("PATH", format!("{};{path}", bin.display()));
    let project = r.mkdir("moj projekt");
    r.call("tools.scan", json!({}));
    let agent = || {
        let v = r.call("agents.list", json!({}));
        v.as_array().unwrap().iter().find(|a| a["id"] == "claude").unwrap().clone()
    };
    wait("wykrycie agenta", 60, || !agent()["report"].is_null());
    assert_eq!((agent()["report"]["status"].as_str(), agent()["report"]["version"].as_str()), (Some("VERIFIED"), Some("2.1.357")));
    let s = r.call("agents.launch", json!({ "id": "claude", "path": project }));
    r.wait_output(s["id"].as_str().unwrap(), "AGENT W ");
    wait("katalog", 5, || r.plain(s["id"].as_str().unwrap()).replace("\r\n", "").to_lowercase().contains(&format!("agent w {}", project.display()).to_lowercase()));
    let err = r.engine.call("agents.launch", json!({ "id": "aider", "path": project })).unwrap_err().to_string();
    assert!(err.contains("uv tool install"), "{err}");
}

#[test]
fn unsafe_input_is_rejected() {
    let r = Rig::new();
    let bad = |m: &str, p| assert!(r.engine.call(m, p).is_err(), "{m} powinno odmówić");
    bad("shell.openUrl", json!({ "url": "file:///C:/windows/system32/cmd.exe" }));
    bad("shell.openUrl", json!({ "url": "https://x y" }));
    bad("tools.inspect", json!({ "path": r"C:\windows\system32\cmd.exe" }));
    bad("aliases.set", json!({ "name": "a&b", "command": "dir" }));
    bad("aliases.set", json!({ "name": "ok", "command": "dir\r\ndel" }));
    bad("session.create", json!({ "cwd": r"C:\nie\ma\takiego" }));
    bad("nie.ma", json!({}));
    let s = r.call("settings.set", json!({ "historyLimit": 1, "memoryLimitMb": 1 }));
    assert_eq!((s["historyLimit"].as_i64(), s["memoryLimitMb"].as_i64()), (Some(100), Some(256)));
}

/// Przykład z repozytorium musi przejść tę samą kontrolę co pluginy użytkownika.
#[test]
fn bundled_example_plugin_is_valid() {
    let r = Rig::new();
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/git-skroty/plugin.json");
    let dst = r.dir.path().join("data/plugins/git-skroty");
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::copy(src, dst.join("plugin.json")).unwrap();
    let p = &r.call("plugins.list", json!({}))["items"][0];
    assert_eq!((&p["state"], &p["error"]), (&json!("DISABLED"), &Value::Null), "{p}");
}

/// Druga konsola z tymi samymi danymi nie może przejąć ani skasować sesji pierwszej.
#[test]
fn sessions_of_another_running_console_are_left_alone() {
    let r = Rig::new();
    let data = r.dir.path().join("wspolne");
    let (engine, _) = start_engine(&data);
    engine.shutdown();
    let (db, _) = cmdk_database::Database::open(&data.join("cmdk.db")).unwrap();
    // Żywy proces udający drugą konsolę.
    let mut other = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
    let start = cmdk_security::job::ChildProcess::open(other.id()).unwrap().started().unwrap();
    let add = |id: &str, pid: u32, start: i64| {
        db.with(|c| c.execute("INSERT INTO open_sessions(id,shell,cwd,title,updated_at,owner_pid,owner_start) VALUES(?1,'cmd','C:\\','x',1,?2,?3)", cmdk_database::params![id, pid, start])).unwrap()
    };
    add("zywa", other.id(), start);
    add("martwa", other.id(), start - 1); // ten sam PID, ale wcześniejszy proces
    let (engine, _) = start_engine(&data);
    assert_eq!(engine.call("app.bootstrap", json!({})).unwrap()["recovery"].as_array().unwrap().len(), 1);
    engine.shutdown();
    let left: Vec<String> = db.with(|c| c.prepare("SELECT id FROM open_sessions")?.query_map([], |r| r.get(0))?.collect()).unwrap();
    assert_eq!(left, ["zywa"]);
    other.kill().unwrap();
}
