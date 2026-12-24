//! Osobny plik, bo zmienna środowiskowa dotyczy całego procesu testowego.
#[path = "../common/mod.rs"]
mod common;
use common::*;
use serde_json::json;
use std::time::{Duration, Instant};

/// Powłoka bez znaczników i ktoś, kto pisze, gdy tylko zobaczy prompt.
#[test]
fn fast_typing_at_an_unmarked_prompt_is_recorded() {
    let r = Rig::new();
    let dir = r.mkdir("x");
    // Własny PROMPT ustawiony w sesji nadrzędnej, jak u kogoś, kto ma go w zmiennych użytkownika.
    std::env::set_var("CMDK_PLAIN_PROMPT", "1");
    let id = r.open(&dir);
    let prompt = format!("{}>", dir.display());
    for i in 1..=10 {
        r.write(&id, &format!("echo nr{i}\r"));
        let start = Instant::now();
        while !{ let t = r.plain(&id); t.contains(&format!("\nnr{i}")) && t.trim_end().ends_with(&prompt) } {
            assert!(start.elapsed() < Duration::from_secs(10), "{}", r.tail(&id));
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    r.ready(&id);
    let list = r.call("history.query", json!({}));
    let seen: Vec<_> = list.as_array().unwrap().iter().map(|h| h["command"].as_str().unwrap().to_owned()).collect();
    assert_eq!(seen.len(), 10, "{seen:?}");

    // Ten sam prompt nie może zakończyć świeżo wpisanego polecenia, więc katalog zawsze nadąża.
    for i in 1..=15 {
        let sub = format!("k{i}");
        std::fs::create_dir(dir.join(&sub)).unwrap();
        for (cmd, at) in [(format!("cd {sub}"), dir.join(&sub)), ("cd ..".into(), dir.clone())] {
            r.write(&id, &format!("{cmd}\r"));
            wait(&format!("katalog po „{cmd}”"), 5, || r.state(&id) == "prompt" && r.cwd(&id).eq_ignore_ascii_case(&at.to_string_lossy()));
        }
    }
}
