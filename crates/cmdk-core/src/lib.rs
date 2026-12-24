//! Silnik CMDK. Interfejs zna tylko dwie rzeczy: [`Engine::call`] (metoda + JSON)
//! i strumień zdarzeń przekazany do [`Engine::start`]. Program konsolowy i testy
//! korzystają z dokładnie tego samego kodu.
#![cfg(windows)]
mod api;
mod settings;

use anyhow::{Context, Result};
use cmdk_database::{params, Database};
use cmdk_diagnostics::Log;
use cmdk_discovery::{env_path, monitor, Report};
use cmdk_history::History;
use cmdk_plugin_api::Plugins;
use cmdk_projects::Projects;
use cmdk_security::job::ChildProcess;
use cmdk_terminal::{Event, Session, SessionInfo, Shell, SpawnOptions, State};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

pub use cmdk_discovery::probe::halt;
pub use settings::Settings;

pub type Emit = Arc<dyn Fn(Value) + Send + Sync>;

pub struct Config {
    pub data_dir: PathBuf,
}

impl Config {
    /// `%LOCALAPPDATA%\dev.cmdk.desktop\data`, a przy ustawionym `CMDK_DATA_DIR` wskazany katalog.
    pub fn from_env() -> Result<Self> {
        let dir = match std::env::var_os("CMDK_DATA_DIR") {
            Some(d) => PathBuf::from(d),
            // Nie `%LOCALAPPDATA%\CMDK`: tam instalator kładzie sam program. Ten katalog usuwa dezinstalator,
            // gdy użytkownik zaznaczy usunięcie danych.
            None => PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Brak zmiennej LOCALAPPDATA")?).join(r"dev.cmdk.desktop\data"),
        };
        Ok(Self { data_dir: dir })
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct SavedSession {
    pub shell: Shell,
    pub cwd: String,
    pub running: Option<String>,
}

pub struct Engine {
    me: Weak<Engine>,
    data_dir: PathBuf,
    db: Database,
    history: History,
    projects: Projects,
    plugins: Plugins,
    log: Log,
    emit: Emit,
    settings: Mutex<Settings>,
    sessions: Mutex<Vec<Arc<Session>>>,
    /// (sesja, numer polecenia) → wpis w historii
    pending: Mutex<HashMap<(String, u64), i64>>,
    last_cwd: Mutex<HashMap<String, PathBuf>>,
    tools: Mutex<HashMap<String, Report>>,
    scanning: AtomicBool,
    next_id: AtomicU32,
    stopping: AtomicBool,
    /// (PID, chwila startu) tego procesu
    owner: (u32, i64),
    recovery: Mutex<Vec<SavedSession>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Engine {
    pub fn start(cfg: Config, emit: Emit) -> Result<Arc<Self>> {
        std::fs::create_dir_all(&cfg.data_dir)
            .with_context(|| format!("Nie można utworzyć katalogu danych {}", cfg.data_dir.display()))?;
        let log = Log::open(&cfg.data_dir.join("logs"))?;
        log.install_panic_hook();
        let (db, corrupt) = Database::open(&cfg.data_dir.join("cmdk.db")).context("Nie można otworzyć bazy danych")?;
        if let Some(p) = &corrupt {
            log.write("ERROR", &format!("Uszkodzona baza odłożona jako {}", p.display()));
        }
        let settings = db.get::<Settings>("settings")?.unwrap_or_default().normalized();
        let plugin_dir = cfg.data_dir.join("plugins");
        let _ = std::fs::create_dir_all(&plugin_dir);

        let recovery = Self::take_unfinished(&db)?;
        let tools = Self::load_tools(&db)?;
        let history = History::new(db.clone());
        history.trim(settings.history_limit)?;
        log.write("INFO", &format!("Start {} (sesje do odtworzenia: {})", env!("CARGO_PKG_VERSION"), recovery.len()));

        let pid = std::process::id();
        let engine = Arc::new_cyclic(|me| Self {
            me: me.clone(),
            history,
            projects: Projects::new(db.clone()),
            plugins: Plugins::new(db.clone(), plugin_dir),
            db,
            data_dir: cfg.data_dir,
            log,
            emit,
            settings: Mutex::new(settings),
            sessions: Mutex::default(),
            pending: Mutex::default(),
            last_cwd: Mutex::default(),
            tools: Mutex::new(tools),
            scanning: AtomicBool::new(false),
            next_id: AtomicU32::new(1),
            stopping: AtomicBool::new(false),
            owner: (pid, ChildProcess::open(pid).and_then(|p| p.started()).unwrap_or(0)),
            recovery: Mutex::new(recovery),
        });
        engine.write_doskey()?;
        engine.start_monitor();
        Ok(engine)
    }

    /// Wpisy procesu, który już nie działa, oznaczają niekontrolowane zakończenie.
    /// CMDK może być otwarty w kilku konsolach naraz, więc wpisy żywych procesów zostawiamy im.
    fn take_unfinished(db: &Database) -> Result<Vec<SavedSession>> {
        db.with(|c| {
            let owners: Vec<(Option<u32>, Option<i64>)> = c
                .prepare("SELECT DISTINCT owner_pid,owner_start FROM open_sessions")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<cmdk_database::rusqlite::Result<_>>()?;
            for (pid, start) in owners {
                let alive = pid.filter(|p| *p != std::process::id()).and_then(ChildProcess::open);
                let running = alive.is_some_and(|p| p.exit_code().is_none() && p.started() == start);
                if !running {
                    c.execute("UPDATE open_sessions SET owner_pid=NULL WHERE owner_pid IS ?1 AND owner_start IS ?2", params![pid, start])?;
                }
            }
            let mut st = c.prepare("SELECT shell,cwd,running FROM open_sessions WHERE owner_pid IS NULL ORDER BY updated_at")?;
            let rows: Vec<SavedSession> = st
                .query_map([], |r| {
                    let shell: String = r.get(0)?;
                    let shell = if shell == "powershell" { Shell::PowerShell } else { Shell::Cmd };
                    Ok(SavedSession { shell, cwd: r.get(1)?, running: r.get(2)? })
                })?
                .collect::<Result<_, _>>()?;
            c.execute("DELETE FROM open_sessions WHERE owner_pid IS NULL", [])?;
            Ok(rows)
        })
    }

    fn load_tools(db: &Database) -> Result<HashMap<String, Report>> {
        let rows: Vec<String> = db.with(|c| {
            let mut st = c.prepare("SELECT report FROM tool_cache")?;
            let it = st.query_map([], |r| r.get(0))?;
            it.collect()
        })?;
        Ok(rows.iter().filter_map(|r| serde_json::from_str::<Report>(r).ok()).map(|r| (r.id.clone(), r)).collect())
    }

    /// Skanowanie startowe rusza z opóźnieniem, żeby nie konkurować z otwieraniem okna.
    fn start_monitor(&self) {
        let me = self.me.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1200));
            let mut last = monitor::fingerprint();
            if let Some(e) = me.upgrade() {
                let first_run = lock(&e.tools).is_empty();
                if first_run || lock(&e.settings).scan_on_start {
                    e.scan();
                }
            }
            loop {
                std::thread::sleep(Duration::from_secs(20));
                let Some(e) = me.upgrade() else { return };
                if e.stopping.load(Ordering::Relaxed) {
                    return;
                }
                if !lock(&e.settings).monitor {
                    continue;
                }
                let now = monitor::fingerprint();
                if now != last {
                    last = now;
                    e.scan();
                }
            }
        });
    }

    /// Uruchamia skanowanie w tle. Zwraca `false`, gdy poprzednie jeszcze trwa.
    pub fn scan(&self) -> bool {
        if self.scanning.swap(true, Ordering::AcqRel) {
            return false;
        }
        let Some(me) = self.me.upgrade() else { return false };
        std::thread::spawn(move || {
            (me.emit)(json!({ "type": "scan", "running": true }));
            let start = std::time::Instant::now();
            let store = |r: Report| {
                if let Ok(raw) = serde_json::to_string(&r) {
                    let _ = me.db.with(|c| c.execute("INSERT OR REPLACE INTO tool_cache(id,report) VALUES(?1,?2)", params![r.id, raw]));
                }
                (me.emit)(json!({ "type": "tool", "report": &r }));
                lock(&me.tools).insert(r.id.clone(), r);
            };
            cmdk_agents::scan_installed(store);
            cmdk_discovery::scan(cmdk_discovery::catalog::TOOLS, store);
            me.log.write("INFO", &format!("Skanowanie narzędzi: {} ms", start.elapsed().as_millis()));
            me.scanning.store(false, Ordering::Release);
            (me.emit)(json!({ "type": "scan", "running": false }));
        });
        true
    }

    fn session(&self, id: &str) -> Result<Arc<Session>> {
        lock(&self.sessions).iter().find(|s| s.id == id).cloned().context("Tej sesji już nie ma.")
    }

    pub fn open_session(&self, shell: Option<Shell>, cwd: Option<&Path>, size: (u16, u16), run: Option<String>) -> Result<SessionInfo> {
        let settings = lock(&self.settings).clone();
        let home = || std::env::var_os("USERPROFILE").map(PathBuf::from).filter(|p| p.is_dir());
        let cwd = match cwd {
            Some(c) => c.to_owned(),
            None => self.projects.last_dir().or_else(home).unwrap_or_else(|| r"C:\".into()),
        };
        let id = format!("s{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let me = self.me.clone();
        let session = Session::spawn(
            SpawnOptions {
                id,
                shell: shell.unwrap_or(settings.default_shell),
                cwd,
                size,
                env: vec![("PATH".into(), env_path::joined())],
                utf8: settings.utf8,
                doskey: Some(self.doskey_file()).filter(|p| p.is_file()),
                memory_limit: (settings.memory_limit_mb > 0).then(|| (settings.memory_limit_mb as usize) << 20),
                run,
            },
            Arc::new(move |id, ev| {
                if let Some(e) = me.upgrade() {
                    e.on_event(id, ev);
                }
            }),
        )?;
        let info = session.info();
        self.save_session(&info);
        lock(&self.sessions).push(session);
        (self.emit)(json!({ "type": "sessions" }));
        Ok(info)
    }

    fn save_session(&self, s: &SessionInfo) {
        // Treść uruchomionego polecenia może zawierać sekret, więc zapisujemy wersję zamaskowaną.
        let running = s.running.as_ref().map(|r| cmdk_security::secrets::mask(r).unwrap_or_else(|| r.clone()));
        let shell = if s.shell == Shell::PowerShell { "powershell" } else { "cmd" };
        let r = self.db.with(|c| {
            c.execute(
                "INSERT OR REPLACE INTO open_sessions(id,shell,cwd,title,running,updated_at,owner_pid,owner_start) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                params![format!("{}-{}", self.owner.0, s.id), shell, s.cwd, s.title, running, s.started_at, self.owner.0, self.owner.1],
            )
        });
        self.note(r.map(|_| ()));
    }

    fn forget_session(&self, id: &str) {
        self.note(self.db.with(|c| c.execute("DELETE FROM open_sessions WHERE id=?1", [format!("{}-{id}", self.owner.0)])).map(|_| ()));
    }

    /// Błąd zapisu w tle nie może przerwać pracy terminala, ale ma zostawić ślad.
    fn note(&self, r: Result<()>) {
        if let Err(e) = r {
            self.log.write("ERROR", &format!("{e:#}"));
        }
    }

    fn on_event(&self, id: &str, ev: Event) {
        match ev {
            Event::Output { seq, data } => (self.emit)(json!({ "type": "output", "id": id, "seq": seq, "data": data })),
            Event::State { state, cwd } => {
                (self.emit)(json!({ "type": "state", "id": id, "state": state, "cwd": cwd }));
                if self.stopping.load(Ordering::Relaxed) || state == State::Exited {
                    return;
                }
                if let Ok(s) = self.session(id) {
                    self.save_session(&s.info());
                }
                if state == State::Prompt {
                    let changed = lock(&self.last_cwd).insert(id.to_owned(), cwd.clone()).as_ref() != Some(&cwd);
                    if changed {
                        self.note(self.projects.visit(&cwd).map(|_| ()));
                        (self.emit)(json!({ "type": "projects" }));
                    }
                }
            }
            Event::CommandStarted { token, command, cwd, started_at } => {
                if !lock(&self.settings).record_history {
                    return;
                }
                let shell = self.session(id).map(|s| s.shell.title()).unwrap_or("cmd.exe");
                match self.history.begin(&command, &cwd.to_string_lossy(), shell, id, started_at) {
                    Ok(row) => {
                        lock(&self.pending).insert((id.to_owned(), token), row);
                        (self.emit)(json!({ "type": "history" }));
                    }
                    Err(e) => self.note(Err(e)),
                }
            }
            Event::CommandFinished { token, command, duration, exit_code } => {
                let Some(row) = lock(&self.pending).remove(&(id.to_owned(), token)) else { return };
                if let Some(c) = command {
                    self.note(self.history.correct(row, &c));
                }
                self.note(self.history.finish(row, duration.as_millis() as i64, exit_code));
                (self.emit)(json!({ "type": "history" }));
            }
            Event::Exited { code } => {
                if !self.stopping.load(Ordering::Relaxed) {
                    self.forget_session(id);
                }
                (self.emit)(json!({ "type": "exited", "id": id, "code": code }));
            }
        }
    }

    fn close_session(&self, id: &str) -> Result<()> {
        let s = self.session(id)?;
        lock(&self.sessions).retain(|x| x.id != id);
        lock(&self.last_cwd).remove(id);
        self.forget_session(id);
        s.close();
        (self.emit)(json!({ "type": "sessions" }));
        Ok(())
    }

    /// Wykonuje polecenie w podanej sesji, a gdy jest zajęta, w nowej z tym samym katalogiem.
    fn run_in(&self, session: Option<&str>, command: &str, size: (u16, u16)) -> Result<Value> {
        let current = session.and_then(|id| self.session(id).ok());
        if let Some(s) = current.as_ref().filter(|s| s.is_ready()) {
            s.run(command)?;
            return Ok(json!({ "id": s.id, "opened": false }));
        }
        let cwd = current.map(|s| s.cwd());
        let info = self.open_session(None, cwd.as_deref(), size, Some(command.to_owned()))?;
        Ok(json!({ "id": info.id, "opened": true }))
    }

    fn doskey_file(&self) -> PathBuf {
        self.data_dir.join("aliases.doskey")
    }

    fn aliases(&self) -> Result<Vec<(String, String)>> {
        self.db.with(|c| {
            let mut st = c.prepare_cached("SELECT name,command FROM aliases ORDER BY name")?;
            let it = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            it.collect()
        })
    }

    /// Aliasy działają też bezpośrednio w cmd: ładujemy je przez doskey przy starcie sesji.
    fn write_doskey(&self) -> Result<()> {
        let list = self.aliases()?;
        let path = self.doskey_file();
        if list.is_empty() {
            let _ = std::fs::remove_file(path);
            return Ok(());
        }
        let body: String = list.iter().map(|(n, c)| format!("{n}={c}\r\n")).collect();
        std::fs::write(path, body)?;
        Ok(())
    }

    /// Kontrolowane zamknięcie: po nim następny start nie proponuje odtwarzania sesji.
    pub fn shutdown(&self) {
        if self.stopping.swap(true, Ordering::AcqRel) {
            return;
        }
        let sessions = std::mem::take(&mut *lock(&self.sessions));
        std::thread::scope(|s| {
            for x in &sessions {
                s.spawn(|| x.close_blocking(Duration::from_millis(800)));
            }
        });
        self.note(self.db.with(|c| c.execute("DELETE FROM open_sessions WHERE owner_pid=?1", [self.owner.0])).map(|_| ()));
        self.log.write("INFO", "Zamknięto");
    }

    pub fn log(&self) -> &Log {
        &self.log
    }
}
