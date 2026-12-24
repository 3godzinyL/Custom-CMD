//! Pomocnik testów: silnik z własnym katalogiem danych i zapisem zdarzeń.
#![allow(dead_code)]
use cmdk_core::{Config, Engine};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Rig {
    pub engine: Arc<Engine>,
    pub events: Arc<Mutex<Vec<Value>>>,
    pub dir: tempfile::TempDir,
}

pub fn start_engine(data: &Path) -> (Arc<Engine>, Arc<Mutex<Vec<Value>>>) {
    let events = Arc::new(Mutex::new(vec![]));
    let sink = events.clone();
    let engine = Engine::start(Config { data_dir: data.into() }, Arc::new(move |v| sink.lock().unwrap().push(v))).unwrap();
    (engine, events)
}

impl Rig {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (engine, events) = start_engine(&dir.path().join("data"));
        Self { engine, events, dir }
    }

    pub fn call(&self, method: &str, p: Value) -> Value {
        self.engine.call(method, p).unwrap_or_else(|e| panic!("{method}: {e:#}"))
    }

    pub fn mkdir(&self, name: &str) -> PathBuf {
        let p = self.dir.path().join(name);
        std::fs::create_dir_all(&p).unwrap();
        // Na Windows runnerach TEMP bywa skrótem 8.3, a powłoka zwraca pełną nazwę.
        PathBuf::from(std::fs::canonicalize(&p).unwrap().to_string_lossy().trim_start_matches(r"\\?\"))
    }

    pub fn open(&self, cwd: &Path) -> String {
        let s = self.call("session.create", json!({ "cwd": cwd, "cols": 100, "rows": 30 }));
        let id = s["id"].as_str().unwrap().to_owned();
        self.ready(&id);
        id
    }

    pub fn state(&self, id: &str) -> String {
        let list = self.call("session.list", json!({}));
        let s = list.as_array().unwrap().iter().find(|s| s["id"] == id).map(|s| s["state"].as_str().unwrap().to_owned());
        s.unwrap_or_else(|| "gone".into())
    }

    pub fn cwd(&self, id: &str) -> String {
        let list = self.call("session.list", json!({}));
        list.as_array().unwrap().iter().find(|s| s["id"] == id).unwrap()["cwd"].as_str().unwrap().to_owned()
    }

    pub fn ready(&self, id: &str) {
        let start = Instant::now();
        while self.state(id) != "prompt" {
            assert!(start.elapsed() < Duration::from_secs(20), "sesja {id} nie wróciła do promptu. Ekran:\n{}\nZdarzenia: {}", self.tail(id), self.log(id));
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn write(&self, id: &str, data: &str) {
        self.call("session.write", json!({ "id": id, "data": data }));
    }

    /// Wpisuje polecenie i czeka na powrót promptu.
    pub fn exec(&self, id: &str, cmd: &str) {
        self.write(id, &format!("{cmd}\r"));
        std::thread::sleep(Duration::from_millis(60));
        self.ready(id);
    }

    pub fn output(&self, id: &str) -> String {
        let ev = self.events.lock().unwrap();
        ev.iter().filter(|e| e["type"] == "output" && e["id"] == id).map(|e| e["data"].as_str().unwrap()).collect()
    }

    /// Wyjście bez sekwencji sterujących.
    pub fn plain(&self, id: &str) -> String {
        let raw = self.output(id);
        let mut out = String::new();
        let mut it = raw.chars().peekable();
        while let Some(c) = it.next() {
            if c != '\x1b' {
                out.push(c);
                continue;
            }
            match it.next() {
                Some('[') => while it.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                Some(']') => while let Some(c) = it.next() {
                    if c == '\x07' || (c == '\x1b' && it.next().is_some()) {
                        break;
                    }
                },
                _ => {}
            }
        }
        out
    }

    /// Ostatnie zdarzenia sesji w kolejności, do opisu niepowodzenia.
    pub fn log(&self, id: &str) -> String {
        let ev = self.events.lock().unwrap();
        let ev: Vec<_> = ev.iter().filter(|e| e["id"] == id).map(|e| format!("\n  {e}")).collect();
        let procs = self.engine.call("session.processes", json!({ "id": id })).unwrap_or_default();
        format!("{}\n  procesy: {procs}", ev[ev.len().saturating_sub(12)..].concat())
    }

    pub fn tail(&self, id: &str) -> String {
        let text = self.plain(id);
        let skip = text.chars().count().saturating_sub(900);
        text.chars().skip(skip).collect()
    }

    pub fn wait_output(&self, id: &str, needle: &str) {
        wait(&format!("„{needle}” w wyjściu"), 15, || self.plain(id).contains(needle));
    }

    pub fn history(&self) -> Vec<Value> {
        self.call("history.query", json!({ "allRuns": true })).as_array().unwrap().clone()
    }

    pub fn last(&self) -> Value {
        self.history().first().cloned().unwrap_or_default()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.engine.shutdown();
    }
}

pub fn wait(what: &str, secs: u64, mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < Duration::from_secs(secs), "przekroczono czas: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
