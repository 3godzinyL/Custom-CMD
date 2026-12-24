//! Stan programu i reakcje na zdarzenia. Rysowanie jest w `draw.rs`.
use crate::bar::{Bar, Hold};
use crate::edit::Edit;
use crate::page::Page;
use crate::pages::{self, Kind, Query, Shelf};
use crate::palette::Palette;
use crate::scene::icons::Art;
use crate::scene::{vanish, Ring, Spots, INTRO};
use crate::screen::{Frame, Rect};
use crate::term::{State, Term};
use crate::theme::Section;
use crate::tty::{self, Button, Code, Input, Key, Mouse, Tty};
use anyhow::Result;
use cmdk_core::{Engine, Settings};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub enum Msg {
    /// Okno konsoli się zamyka: pokazujemy animację i kończymy.
    Close,
    Input(Input), Engine(Value),
    Job(Box<dyn FnOnce(&mut App) + Send>),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Ask { Alias, Number(&'static str, &'static str) }

/// Skutek wybrania wiersza albo przycisku.
#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    None,
    /// Metoda silnika, po której przechodzimy do sesji.
    Open(&'static str, Value),
    /// Metoda silnika i komunikat po powodzeniu.
    Call(&'static str, Value, String),
    Do(String),
    Palette(String),
    Copy(String, String),
    Reveal(i64),
    Session(String),
    Close(String),
    Set(String, Value),
    Ask(Ask, String),
    Inspect(String),
    Record(String),
    Shortcut(String, String),
    /// Drzewo katalogów: rozwinięcie węzła, dodanie do Projektów i cofnięcie dodania.
    Fold(String, String),
    Add(Vec<String>),
    Unadd(String),
    Note(String),
    Expand,
    /// Wymaga drugiego naciśnięcia.
    Sure(Box<Act>),
}

/// Obszary klikalne; o trafieniu decyduje ostatni narysowany.
#[derive(Clone, PartialEq, Debug)]
pub enum Hit { None, Home, Session(String), New, Spot(Section), Tab(Section), Chip(u8), Row(usize), Side(usize), Button(usize), Item(usize), Close, Term, Strip, Fold, Tile(usize), Slide(i32), Bar, CloseTab(String), Quit }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode { Hub, Page, Term }

pub struct Prompt { pub ask: Ask, pub label: String, pub hint: String, pub edit: Edit }

pub struct App {
    pub engine: Arc<Engine>,
    pub tty: Tty,
    tx: Sender<Msg>,
    writer: Sender<(String, String)>,
    pub size: (i32, i32),
    pub settings: Settings,
    pub folders: crate::folders::Folders,
    pub mode: Mode,
    pub ring: Ring,
    pub spots: Spots,
    pub time: f32,
    pub intro: f32,
    /// 0 = karuzela, 1 = lista.
    pub open: f32,
    /// 0 = pasek CMD na dole, 1 = CMD rozwinięty na całą wysokość.
    pub rise: f32,
    /// Bieżąca wysokość paska CMD; na pozycji Terminal jest wyższy.
    pub strip: f32,
    pub pages: Vec<Page>,
    pub terms: Vec<Term>,
    pub active: Option<String>,
    pub palette: Option<Palette>,
    pub prompt: Option<Prompt>,
    pub toast: Option<(String, bool, Instant)>,
    pub shelves: Vec<Shelf>,
    /// Strzałki wybierają na półce, a nie na karuzeli.
    pub focus: bool,
    pub picks: [usize; Section::COUNT],
    /// Pierwszy widoczny kafelek: cel i położenie w ruchu.
    pub slides: [(usize, f32); Section::COUNT],
    /// Sekundy od zmiany sekcji; prowadzi wjazd kafelków.
    pub deal: f32,
    pub shelf_rows: usize,
    pub bar: Option<Bar>,
    pub hold: Option<Hold>,
    wheel: Instant,
    /// Co było pod kursorem w poprzedniej klatce.
    pub under: Hit,
    pub emblem: Option<&'static Art>,
    /// Czas od początku zamykania i ostatni zwykły obraz.
    pub closing: Option<(f32, Option<Frame>)>,
    /// Zmiana wyglądu w toku: postęp i poprzedni obraz.
    pub curtain: Option<(f32, Frame)>,
    /// Ile sekund pada śnieg.
    pub snowed: f32,
    /// Tytuł: poprzedni, bieżący i postęp zmiany.
    pub titles: (Option<(String, Section)>, (String, Section), f32),
    pub hits: Vec<(Rect, Hit)>,
    pub mouse: (i32, i32),
    grab: Option<(i32, f32)>,
    pub focused: bool,
    pub scanning: bool,
    pub recording: Option<String>,
    refresh_at: Option<Instant>,
    leave: Option<Instant>,
    leave_tab: Option<(String, Instant)>,
    /// Zamknięte karty. Silnik kończy je jeszcze przez chwilę, a spóźnione zdarzenie nie może ich przywrócić.
    shut: HashSet<String>,
    pub quit: bool,
    pub dirty: bool,
}

impl App {
    pub fn new(engine: Arc<Engine>, tty: Tty, tx: Sender<Msg>, cwd: Option<String>, intro: bool) -> Result<Self> {
        let boot = engine.call("app.bootstrap", json!({}))?;
        let settings: Settings = serde_json::from_value(boot["settings"].clone())?;
        let (writer, jobs) = mpsc::channel::<(String, String)>();
        // Jeden wątek na wszystkie klawisze: do powłoki docierają w kolejności wpisania.
        let (e, back) = (engine.clone(), tx.clone());
        std::thread::spawn(move || {
            for (id, data) in jobs {
                if let Err(err) = e.call("session.write", json!({ "id": id, "data": data })) {
                    let _ = back.send(Msg::Job(Box::new(move |app| app.error(&err))));
                }
            }
        });
        let still = settings.reduce_motion || !intro;
        crate::theme::set_festive(settings.festive);
        let start = Section::Terminal;
        let mut app = Self {
            size: tty.size(), engine, tty, tx, writer, settings, folders: Default::default(), mode: Mode::Hub, ring: Ring::new(start), spots: vec![], time: 0.0,
            intro: if still { INTRO } else { 0.0 }, open: 0.0, rise: 0.0, strip: -1.0, pages: vec![], terms: vec![], active: None, palette: None, prompt: None,
            toast: None, shelves: vec![], focus: false, picks: [0; Section::COUNT], slides: [(0, 0.0); Section::COUNT], deal: 0.0, shelf_rows: 0, bar: None, hold: None,
            wheel: Instant::now(), under: Hit::None, emblem: None, closing: None, curtain: None, snowed: 0.0, leave_tab: None, shut: HashSet::new(), titles: (None, (start.name().into(), start), 0.0), hits: vec![], mouse: (-1, -1), grab: None,
            focused: true, scanning: boot["scanning"] == true, recording: None, refresh_at: Some(Instant::now()), leave: None, quit: false, dirty: true,
        };
        let (cols, rows) = app.term_size();
        let mut p = json!({ "cols": cols, "rows": rows });
        if let Some(c) = cwd { p["cwd"] = c.into() }
        let info = app.engine.call("session.create", p)?;
        app.active = info["id"].as_str().map(str::to_owned);
        app.sync_sessions();
        Ok(app)
    }

    pub fn still(&self) -> bool {
        self.settings.reduce_motion
    }
    /// Dwa górne wiersze zajmują karty i nagłówek CMD, a dwie prawe kolumny pasek przewijania.
    pub fn term_area(&self) -> Rect {
        Rect::new(0, 2, (self.size.0 - 2).max(20), (self.size.1 - 2).max(4))
    }
    pub fn term_size(&self) -> (i32, i32) {
        let a = self.term_area();
        (a.w, a.h)
    }
    pub fn term(&self) -> Option<&Term> {
        self.terms.iter().find(|t| Some(&t.id) == self.active.as_ref())
    }
    pub fn term_mut(&mut self) -> Option<&mut Term> {
        self.terms.iter_mut().find(|t| Some(&t.id) == self.active.as_ref())
    }
    pub fn page(&mut self) -> Option<&mut Page> {
        self.pages.last_mut()
    }

    // ── Praca w tle ──

    pub fn job<R: Send + 'static>(&self, work: impl FnOnce(&Engine) -> R + Send + 'static, done: impl FnOnce(&mut App, R) + Send + 'static) {
        let (e, tx) = (self.engine.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let r = work(&e);
            let _ = tx.send(Msg::Job(Box::new(move |app| done(app, r))));
        });
    }

    pub fn note(&mut self, s: impl Into<String>) {
        let s = s.into();
        if !s.is_empty() { self.toast = Some((s, false, Instant::now())) }
    }
    pub fn error(&mut self, e: &anyhow::Error) {
        self.toast = Some((format!("{e:#}"), true, Instant::now()));
    }

    pub fn load(&mut self, keep: bool) {
        if self.page().is_some_and(|p| p.kind == Kind::Folders) { return self.load_folders(keep) }
        let cwd = self.term().map(|t| t.cwd.clone()).filter(|c| !c.is_empty());
        let Some(p) = self.page() else { return };
        p.ticket += 1;
        p.outdated |= !keep;
        let (ticket, kind, q) = (p.ticket, p.kind, Query { text: p.query.text.trim().into(), flags: p.flags, cwd });
        self.job(move |e| pages::build(e, kind, &q), move |app, r| {
            let Some(p) = app.pages.iter_mut().find(|p| p.kind == kind && p.ticket == ticket) else { return };
            let enter = std::mem::take(&mut p.enter);
            // Wynik odświeżenia zastępuje listę dla zmienionego filtra, więc też zaczyna od góry.
            let keep = keep && !p.outdated;
            match r {
                Ok(d) => {
                    p.install(d, keep);
                    if enter && app.mode == Mode::Page && app.page().is_some_and(|p| p.kind == kind) { app.page_enter() }
                }
                Err(e) => app.error(&e),
            }
        });
    }

    /// Dane w silniku się zmieniły. Kilka zmian naraz daje jedno odświeżenie.
    pub fn stale(&mut self) {
        self.refresh_at.get_or_insert(Instant::now() + Duration::from_millis(150));
    }

    pub fn tick(&mut self) {
        self.tick_folders();
        if self.refresh_at.is_some_and(|t| t <= Instant::now()) {
            self.refresh_at = None;
            self.job(|e| pages::shelves(e), |app, r| match r { Ok(s) => app.install_shelves(s), Err(e) => app.error(&e) });
            if self.mode == Mode::Page { self.load(true) }
        }
        if self.toast.as_ref().is_some_and(|t| t.2.elapsed() > Duration::from_secs(if t.1 { 7 } else { 4 })) {
            self.toast = None;
            self.dirty = true;
        }
    }
    /// Kiedy najpóźniej trzeba się obudzić, gdy nic się nie dzieje.
    pub fn deadline(&self) -> Duration {
        let until = |t: Instant| t.saturating_duration_since(Instant::now());
        let toast = self.toast.as_ref().map(|t| until(t.2 + Duration::from_millis(if t.1 { 7010 } else { 4010 })));
        self.refresh_at.map(until).into_iter().chain(toast).min().unwrap_or(Duration::from_secs(5)).max(Duration::from_millis(1))
    }

    // ── Sesje ──

    fn sync_sessions(&mut self) {
        let Ok(list) = self.engine.call("session.list", json!({})) else { return };
        let mut list = list.as_array().cloned().unwrap_or_default();
        list.retain(|s| s["id"].as_str().is_some_and(|id| !self.shut.contains(id)));
        let size = self.term_size();
        self.terms.retain(|t| list.iter().any(|s| s["id"] == t.id.as_str()));
        for s in &list {
            let t = self.term_entry(s["id"].as_str().unwrap_or(""), size);
            t.shell = s["shell"].as_str().unwrap_or("cmd").into();
            if t.cwd.is_empty() { t.cwd = s["cwd"].as_str().unwrap_or("").into() }
        }
        if self.term().is_none() {
            self.active = self.terms.last().map(|t| t.id.clone());
        }
    }

    /// Wyjście potrafi wyprzedzić odpowiedź na utworzenie sesji, więc wpis powstaje przy pierwszej wzmiance.
    fn term_entry(&mut self, id: &str, size: (i32, i32)) -> &mut Term {
        let i = self.terms.iter().position(|t| t.id == id).unwrap_or_else(|| {
            self.terms.push(Term::new(id, size));
            self.terms.len() - 1
        });
        &mut self.terms[i]
    }

    pub fn show_session(&mut self, id: &str) {
        self.active = Some(id.into());
        self.mode = Mode::Term;
        self.palette = None;
    }

    /// Metoda, która pracuje w sesji: dokładamy bieżącą i przechodzimy do tej, która odpowiedziała.
    pub fn launch(&mut self, method: &'static str, mut p: Value) {
        let (cols, rows) = self.term_size();
        p["cols"] = cols.into();
        p["rows"] = rows.into();
        if p["session"].is_null() { p["session"] = self.active.clone().into() }
        self.job(move |e| e.call(method, p), |app, r| match r {
            Ok(v) => match v["id"].as_str() {
                Some(id) => { app.sync_sessions(); app.show_session(id) }
                None => app.note("Uruchomiono"),
            },
            Err(e) => app.error(&e),
        });
    }

    fn new_session(&mut self, shell: &str) {
        let cwd = self.term().map(|t| t.cwd.clone()).filter(|c| !c.is_empty());
        self.launch("session.create", json!({ "shell": shell, "cwd": cwd }));
    }

    fn send(&mut self, data: String) {
        let Some(id) = self.active.clone() else { return };
        let _ = self.writer.send((id, data));
    }

    fn close_session(&mut self, id: String) {
        self.drop_term(&id);
        self.job(move |e| (id.clone(), e.call("session.close", json!({ "id": id }))), |app, (id, r)| {
            if let Err(e) = r {
                app.shut.remove(&id);
                app.error(&e);
            }
            app.sync_sessions();
            if app.terms.is_empty() { app.new_session("cmd") }
            app.load(true);
        });
    }

    /// Zdejmuje kartę z ekranu; aktywna zostaje sąsiednia.
    fn drop_term(&mut self, id: &str) -> Option<Term> {
        self.shut.insert(id.into());
        let i = self.terms.iter().position(|t| t.id == id)?;
        let t = self.terms.remove(i);
        if self.active.as_deref() == Some(id) {
            self.active = self.terms.get(i.min(self.terms.len().saturating_sub(1))).map(|t| t.id.clone());
        }
        Some(t)
    }

    fn exited(&mut self, id: &str, code: i64) {
        let Some(t) = self.drop_term(id) else { return };
        let gone = id.to_owned();
        self.job(move |e| e.call("session.close", json!({ "id": gone })), |_, _| {});
        if t.born.elapsed() < Duration::from_millis(1500) {
            self.toast = Some((format!("Powłoka zakończyła się od razu (kod {code}). Szczegóły: /doctor"), true, Instant::now()));
        } else if self.terms.is_empty() {
            // Jak w zwykłym CMD: `exit` w ostatniej sesji zamyka konsolę.
            self.begin_close();
        }
        if self.active.is_none() { self.home() }
    }

    // ── Akcje ──

    pub fn open_page(&mut self, k: Kind) {
        if let Kind::Section(_) = k {
            self.pages.clear();
        }
        self.pages.retain(|p| p.kind != k);
        self.ring.go(k.section());
        self.ring.touch();
        self.pages.push(Page::new(k));
        self.mode = Mode::Page;
        self.focus = false;
        self.load(false);
    }

    /// CMD zwija się i wraca to, co było nad nim: karuzela albo otwarta lista.
    fn leave_term(&mut self) {
        self.mode = if self.pages.is_empty() { Mode::Hub } else { Mode::Page };
        self.ring.touch();
        if let Some(t) = self.term_mut() { t.scroll(-1_000_000) }
        if self.mode == Mode::Page { self.load(true) }
    }

    /// Obraz wpada do środka, a potem program się kończy.
    pub fn begin_close(&mut self) {
        if self.still() || self.intro < INTRO - 0.5 { self.quit = true }
        self.closing.get_or_insert((0.0, None));
    }

    fn back(&mut self) {
        self.pages.pop();
        self.ring.touch();
        if self.pages.is_empty() { self.mode = Mode::Hub } else { self.load(true) }
    }

    /// Po błędzie w programie: zamykamy to, co było otwarte, i wracamy do karuzeli. Sesje działają dalej.
    pub fn recover(&mut self) {
        (self.palette, self.prompt, self.curtain, self.hold, self.recording) = (None, None, None, None, None);
        self.bar = None;
        self.hits.clear();
        self.home();
        self.toast = Some(("Ten ekran się wywrócił, więc wracasz do karuzeli. Sesje CMD działają. Raport: /doctor".into(), true, Instant::now()));
    }

    pub fn home(&mut self) {
        self.pages.clear();
        self.focus = false;
        self.mode = Mode::Hub;
        self.ring.touch();
    }

    pub fn palette_action(&mut self, kind: &str, t: &dyn Fn(&str) -> String) {
        let cwd = self.term().map(|t| t.cwd.clone()).unwrap_or_default();
        match kind {
            "cd" => self.launch("session.cd", json!({ "path": t("path") })),
            "agent" => self.launch("agents.launch", json!({ "id": t("id"), "path": t("path") })),
            "run" => self.launch("session.run", json!({ "command": t("command") })),
            "card" => self.open_page(Kind::Section(Section::from_id(&t("value")))),
            "panel" => self.open_page(Kind::panel(&t("value"))),
            "copy-cwd" => self.copy(&cwd, "Skopiowano bieżący katalog"),
            "reveal-cwd" => self.act(Act::Call("shell.reveal", json!({ "path": cwd }), String::new())),
            "fill" => self.open_palette(&t("text")),
            "new" => self.action("new-terminal"),
            other => self.action(other),
        }
    }

    pub fn action(&mut self, id: &str) {
        match id {
            "new-terminal" => self.new_session("cmd"),
            "new-powershell" => self.new_session("powershell"),
            "open-project" => self.open_page(Kind::Section(Section::Projects)),
            "search-history" => self.open_page(Kind::Section(Section::Commands)),
            "home" => self.home(),
            #[cfg(debug_assertions)]
            "fault" => panic!("błąd wywołany przez test"),
            "add-project" => self.open_folders(),
            "festive" => self.set("festive", (!self.settings.festive).into()),
            "aliases" | "plugins" | "settings" | "doctor" | "system" => self.open_page(Kind::panel(id)),
            "scan" => {
                self.job(|e| e.call("tools.scan", json!({})), |app, r| match r {
                    Ok(v) => app.note(if v == true { "Skanuję w tle" } else { "Skanowanie już trwa" }),
                    Err(e) => app.error(&e),
                });
            }
            "clear" => {
                self.mode = Mode::Term;
                if self.term().is_some_and(|t| t.state == State::Prompt) { self.send("cls\r".into()) }
            }
            "restore" => {
                let (cols, rows) = self.term_size();
                self.job(move |e| e.call("recovery.restore", json!({ "cols": cols, "rows": rows })), |app, r| match r {
                    Ok(v) => {
                        app.sync_sessions();
                        if let Some(id) = v.as_array().and_then(|l| l.last()).and_then(|s| s["id"].as_str()) { app.show_session(id) }
                    }
                    Err(e) => app.error(&e),
                });
            }
            "quit" => {
                let busy = self.terms.iter().filter(|t| t.state == State::Running).count();
                if busy == 0 || self.leave.is_some_and(|t| t.elapsed() < Duration::from_secs(8)) {
                    self.begin_close();
                } else {
                    self.leave = Some(Instant::now());
                    self.note(format!("Działają jeszcze polecenia ({busy}). Zamknij jeszcze raz, aby je zakończyć."));
                }
            }
            _ => {}
        }
    }

    fn copy(&mut self, s: &str, note: &str) {
        let ok = self.tty.copy(s);
        self.toast = Some((if ok { note } else { "Schowek jest zajęty przez inny program." }.into(), !ok, Instant::now()));
    }

    pub fn act(&mut self, a: Act) {
        match a {
            Act::None => {}
            Act::Open(m, p) => self.launch(m, p),
            Act::Call(m, p, note) => self.job(move |e| e.call(m, p), move |app, r| {
                match r { Ok(_) => app.note(note), Err(e) => app.error(&e) }
                app.stale();
                app.load(true);
            }),
            Act::Do(id) => self.action(&id),
            Act::Palette(t) => self.open_palette(&t),
            Act::Copy(s, note) => self.copy(&s, &note),
            Act::Reveal(row) => self.job(move |e| e.call("history.reveal", json!({ "row": row })), |app, r| match r {
                Ok(v) => app.copy(v.as_str().unwrap_or(""), "Skopiowano polecenie"),
                Err(e) => app.error(&e),
            }),
            Act::Session(id) => self.show_session(&id),
            Act::Close(id) => self.close_session(id),
            Act::Set(key, v) => self.set(&key, v),
            Act::Ask(ask, text) => {
                let (label, hint) = match &ask {
                    Ask::Alias => ("Alias", "np. gs = git status $*  ($* wstawia argumenty)".to_owned()),
                    Ask::Number(_, name) => (*name, "liczba".to_owned()),
                };
                self.prompt = Some(Prompt { label: label.into(), hint, edit: Edit::new(&text), ask });
            }
            Act::Inspect(path) => {
                let name = path.rsplit('\\').next().unwrap_or("").to_owned();
                self.job(move |e| e.call("tools.inspect", json!({ "path": path })), move |app, r| match r {
                    Ok(v) => {
                        let sig = match v["signature"].as_str() { Some("VALID") => "podpis prawidłowy", Some("INVALID") => "podpis NIEPRAWIDŁOWY", _ => "bez podpisu w pliku" };
                        let warn: Vec<&str> = v["warnings"].as_array().into_iter().flatten().filter_map(|w| w.as_str()).collect();
                        app.toast = Some((format!("{name}: {sig}, {}. {}", pages::time::bytes(v["size"].as_f64().unwrap_or(0.0)), warn.join(" ")), !warn.is_empty(), Instant::now()));
                    }
                    Err(e) => app.error(&e),
                });
            }
            Act::Record(id) => {
                self.recording = Some(id);
                self.note("Naciśnij nowy skrót. Esc anuluje.");
            }
            Act::Shortcut(id, key) => {
                let mut all = json!(self.settings.shortcuts);
                all[id] = key.into();
                self.set("shortcuts", all);
            }
            Act::Fold(id, path) => self.fold(id, path),
            Act::Add(paths) => self.add_folders(paths),
            Act::Unadd(path) => self.unadd_folder(path),
            Act::Note(s) => self.note(s),
            Act::Expand => if let Some(p) = self.page() { p.toggle() },
            Act::Sure(a) => {
                let r = self.page().and_then(|p| p.confirm(Act::Sure(a)));
                if let Some(a) = r { self.act(a) }
            }
        }
    }

    fn set(&mut self, key: &str, v: Value) {
        let mut s = json!(self.settings);
        s[key] = v;
        match self.engine.call("settings.set", s).and_then(|s| Ok(serde_json::from_value(s)?)) {
            Ok(s) => self.settings = s,
            Err(e) => self.error(&e),
        }
        self.stale();
        self.load(true);
    }

    fn submit(&mut self) {
        let Some(p) = self.prompt.take() else { return };
        let text = p.edit.text.trim().to_owned();
        match &p.ask {
            Ask::Alias => match text.split_once('=') {
                Some((n, c)) => {
                    let (name, command) = (n.trim().to_owned(), c.trim().to_owned());
                    let note = format!("Zapisano alias {name}");
                    let r = self.engine.call("aliases.set", json!({ "name": name, "command": command }));
                    match r {
                        Ok(_) => { self.note(note); self.load(true) }
                        Err(e) => { self.error(&e); self.prompt = Some(p) }
                    }
                }
                None => { self.error(&anyhow::anyhow!("Wpisz: nazwa = polecenie")); self.prompt = Some(p) }
            },
            Ask::Number(key, _) => match text.parse::<u32>() {
                Ok(n) => self.set(key, n.into()),
                Err(_) => { self.error(&anyhow::anyhow!("To musi być liczba.")); self.prompt = Some(p) }
            },
        }
    }

    // ── Zdarzenia ──

    pub fn handle(&mut self, m: Msg) {
        match m {
            Msg::Close => self.begin_close(),
            // Podczas zamykania klawisz tylko pomija resztę animacji.
            Msg::Input(Input::Key(_)) if self.closing.is_some() => self.quit = self.closing.as_ref().is_some_and(|c| c.0 > 0.25),
            Msg::Input(Input::Mouse(_) | Input::Paste(_)) if self.closing.is_some() => {}
            Msg::Engine(v) => self.engine_event(v),
            Msg::Job(f) => f(self),
            Msg::Input(i) => self.input(i),
        }
        self.dirty = true;
    }

    fn engine_event(&mut self, v: Value) {
        let id = v["id"].as_str().unwrap_or("").to_owned();
        match v["type"].as_str().unwrap_or("") {
            "output" => {
                let data = v["data"].as_str().unwrap_or("");
                let size = self.term_size();
                let replies = if self.shut.contains(&id) { vec![] } else { self.term_entry(&id, size).feed(data) };
                for r in replies { let _ = self.writer.send((id.clone(), r)); }
                let _ = self.engine.call("session.ack", json!({ "id": id, "bytes": data.len() }));
            }
            "state" if self.shut.contains(&id) => {}
            "state" => {
                let s = match v["state"].as_str() { Some("prompt") => State::Prompt, Some("running") => State::Running, Some("exited") => State::Exited, _ => State::Starting };
                let size = self.term_size();
                self.term_entry(&id, size).set_state(s, v["cwd"].as_str().unwrap_or(""));
            }
            "exited" => self.exited(&id, v["code"].as_i64().unwrap_or(0)),
            "scan" => { self.scanning = v["running"] == true; self.stale() }
            _ => self.stale(),
        }
    }

    fn input(&mut self, i: Input) {
        match i {
            Input::Key(k) => self.key(k),
            Input::Mouse(m) => self.on_mouse(m),
            Input::Paste(s) => self.paste(&s),
            Input::Focus(f) => self.focused = f,
            Input::Closed => self.quit = true,
            Input::Resize(w, h) => {
                self.size = (w.max(1), h.max(1));
                let (cols, rows) = self.term_size();
                for t in &mut self.terms {
                    t.resize(cols, rows);
                    let _ = self.engine.call("session.resize", json!({ "id": t.id, "cols": cols, "rows": rows }));
                }
            }
        }
    }

    fn paste(&mut self, s: &str) {
        if let Some(p) = &mut self.prompt {
            p.edit.insert(s);
        } else if let Some(p) = &mut self.palette {
            p.edit.insert(s);
            self.palette_changed();
        } else if self.mode == Mode::Page {
            if self.page().is_some_and(|p| p.query.insert(s)) { self.load(false) }
        } else {
            self.mode = Mode::Term;
            let Some(t) = self.term_mut() else { return };
            t.typed();
            t.line_lost();
            let s = s.replace("\r\n", "\r").replace('\n', "\r");
            let s = if t.bracketed_paste() { format!("\x1b[200~{s}\x1b[201~") } else { s };
            self.send(s);
        }
    }

    fn key(&mut self, k: Key) {
        self.intro = self.intro.max(INTRO);
        if let Some(id) = self.recording.take() { return self.record(id, k) }
        if self.prompt.is_some() {
            match k.code {
                Code::Esc => self.prompt = None,
                Code::Enter => self.submit(),
                Code::Char('v') if k.ctrl => if let Some(s) = self.tty.paste() { self.paste(&s) },
                _ => { self.prompt.as_mut().unwrap().edit.key(k); }
            }
            return;
        }
        if self.palette.is_some() { return self.palette_key(k) }
        let chord = k.chord();
        if k.ctrl || k.alt || matches!(k.code, Code::F(_)) {
            if let Some(id) = self.settings.shortcuts.iter().find(|(_, v)| **v == chord).map(|(id, _)| id.clone()) {
                return self.action(&id);
            }
            if let (true, Code::Char(d @ '1'..='9')) = (k.alt && !k.ctrl, k.code) {
                if let Some(id) = self.terms.get(d as usize - '1' as usize).map(|t| t.id.clone()) { return self.show_session(&id) }
            }
        }
        if k.is(Code::F(12)) {
            return if self.mode == Mode::Term { self.leave_term() } else { self.mode = Mode::Term };
        }
        match self.mode {
            Mode::Hub => self.hub_key(k),
            Mode::Page => self.page_key(k),
            Mode::Term => self.term_key(k),
        }
    }

    fn record(&mut self, id: String, k: Key) {
        let c = k.chord();
        if k.code == Code::Esc {
            self.toast = None;
            return;
        }
        let name = |id: &str| pages::ACTIONS.iter().find(|a| a.0 == id).map_or("", |a| a.1);
        let problem = if !(k.ctrl || k.alt || matches!(k.code, Code::F(_))) {
            Some("Skrót musi zawierać Ctrl lub Alt albo być klawiszem F1–F11.".to_owned())
        } else if ["Ctrl+C", "Ctrl+V", "Ctrl+Z", "Ctrl+D", "F12", "Alt+F4", "F7", "Ctrl+M", "Ctrl+H", "Ctrl+I"].contains(&c.as_str()) {
            Some(format!("{c} jest potrzebny terminalowi albo CMDK."))
        } else {
            self.settings.shortcuts.iter().find(|(i, v)| **v == c && **i != id).map(|(i, _)| format!("{c} ma już akcja „{}”.", name(i)))
        };
        match problem {
            Some(p) => self.toast = Some((p, true, Instant::now())),
            None => {
                self.note(format!("{}: {c}", name(&id)));
                self.act(Act::Shortcut(id, c));
            }
        }
    }

    fn hub_key(&mut self, k: Key) {
        match k.code {
            // Trzy piętra: karuzela, półka z zawartością i CMD. Góra i dół przechodzą między nimi.
            Code::Left | Code::Right if !k.ctrl => {
                let by = if k.code == Code::Left { -1 } else { 1 };
                if self.focus && self.ring.selected() != Section::Commands { self.shelf_step(by); } else { self.focus = false; self.ring.turn(by) }
                self.ring.touch();
            }
            Code::Down => {
                let moved = if !self.focus { self.shelf_focus() } else { self.ring.selected() == Section::Commands && self.shelf_step(1) };
                if !moved { self.mode = Mode::Term }
                self.ring.touch();
            }
            Code::Up => {
                if !(self.focus && self.ring.selected() == Section::Commands && self.shelf_step(-1)) { self.focus = false }
                self.ring.touch();
            }
            Code::Enter if self.focus => self.shelf_enter(self.picks[self.ring.selected().index()], false),
            Code::Enter => self.open_page(Kind::Section(self.ring.selected())),
            Code::Tab => self.mode = Mode::Term,
            Code::Char('/') if k.typed().is_some() => self.open_palette("/"),
            Code::Esc => { self.focus = false; self.ring.touch() }
            Code::Home | Code::End | Code::PgUp | Code::PgDn | Code::F(_) => self.ring.touch(),
            // Wszystko inne to pisanie: trafia do CMD razem z tym klawiszem.
            _ => { self.mode = Mode::Term; self.term_key(k) }
        }
    }

    fn page_key(&mut self, k: Key) {
        if self.page().is_some_and(|p| p.kind == Kind::Folders) && !k.ctrl && !k.alt && self.folder_key(&k) { return }
        let rows = self.size.1 - 16;
        let Some(p) = self.page() else { return };
        let count = p.current().map_or(0, |r| r.buttons.len());
        p.enter = false;
        match k.code {
            Code::Enter if p.outdated => p.enter = true,
            Code::Esc if p.open => p.toggle(),
            Code::Esc if !p.query.text.is_empty() => { p.query.set(""); self.load(false) }
            Code::Esc => self.back(),
            Code::Up => p.step_selection(-1),
            Code::Down => p.step_selection(1),
            Code::PgUp => p.step_selection(-rows.max(1)),
            Code::PgDn => p.step_selection(rows.max(1)),
            Code::Home => p.select(0),
            Code::End => p.select(usize::MAX),
            Code::Tab => self.mode = Mode::Term,
            Code::Char(' ') if k.typed().is_some() && p.query.text.is_empty() => p.toggle(),
            Code::Left | Code::Right => {
                let by = if k.code == Code::Left { -1 } else { 1 };
                if p.open && count > 1 {
                    p.button = (p.button as i32 + by).rem_euclid(count as i32) as usize;
                    p.sure = None;
                } else {
                    self.ring.turn(by);
                    self.open_page(Kind::Section(self.ring.selected()));
                }
            }
            Code::Enter => self.page_enter(),
            Code::F(n) => self.chip(n),
            Code::Char('v') if k.ctrl => if let Some(s) = self.tty.paste() { self.paste(&s) },
            Code::Char('c') if k.ctrl => self.back(),
            Code::Char('/') if p.query.text.is_empty() => self.open_palette("/"),
            _ => if p.query.key(k) == Some(true) { self.load(false) },
        }
    }

    fn page_enter(&mut self) {
        let Some(p) = self.page() else { return };
        let Some(r) = p.current() else { return };
        let act = if p.open { r.buttons.get(p.button).map(|b| b.act.clone()).or(r.enter.clone()) } else { r.enter.clone() };
        self.act(act.unwrap_or(Act::Expand));
    }

    fn chip(&mut self, n: u8) {
        let Some(p) = self.page() else { return };
        if !pages::chips(p.kind, &p.flags).iter().any(|c| c.0 == n) { return }
        match (p.kind, n) {
            (Kind::Folders, 2) => return self.toggle_hidden(),
            (Kind::Folders, _) => return self.refresh_folders(true),
            (Kind::Section(Section::Projects), _) => return self.open_folders(),
            (Kind::Section(Section::Tools), 5) => return self.action("scan"),
            (Kind::Section(Section::Commands), 2) => p.flags[2] = (p.flags[2] + 1) % 3,
            _ => p.flags[n as usize] ^= 1,
        }
        self.load(false);
    }

    fn term_key(&mut self, k: Key) {
        let Some(t) = self.term_mut() else { return };
        match k.code {
            Code::PgUp if k.shift => return if t.at_top() { self.leave_term() } else { t.scroll(15) },
            Code::PgDn if k.shift => return t.scroll(-15),
            Code::Char('/') if k.typed().is_some() && t.at_empty_prompt() => return self.open_palette("/"),
            Code::Esc if t.scrolled() > 0 => return t.scroll(-1_000_000),
            Code::Esc if t.has_selection() => { t.take_selection(); return }
            Code::Esc if t.at_empty_prompt() => return self.leave_term(),
            Code::Char('c') if k.ctrl && t.has_selection() => {
                if let Some(s) = t.take_selection() { self.copy(&s, "Skopiowano") }
                return;
            }
            Code::Char('v') if k.ctrl => {
                if let Some(s) = self.tty.paste() { self.paste(&s) }
                return;
            }
            // Polskie nazwy ekranów działają jak polecenia; do powłoki zamiast Enter idzie skasowanie wpisu.
            Code::Enter => if let Some(go) = t.line().and_then(screen_word) {
                let erase = "\x7f".repeat(t.line().map_or(0, |l| l.chars().count()));
                t.typed();
                t.track(&k);
                self.send(erase);
                return go(self);
            },
            _ => {}
        }
        t.typed();
        t.track(&k);
        let data = k.encode(t.app_cursor());
        self.send(data);
    }

    // ── Mysz ──

    pub fn hit(&self, x: i32, y: i32) -> Hit {
        self.hits.iter().rev().find(|(r, _)| r.has(x, y)).map_or(Hit::None, |(_, h)| h.clone())
    }

    fn on_mouse(&mut self, m: Mouse) {
        self.mouse = (m.x, m.y);
        if matches!(m.act, tty::Act::Down | tty::Act::Wheel(_)) { self.intro = self.intro.max(INTRO) }
        let blocked = self.prompt.is_some() || self.palette.is_some();
        if let Some(h) = self.hold {
            match m.act {
                tty::Act::Up => self.hold = None,
                tty::Act::Drag => if let (Hold::Thumb(grip), Some(b)) = (h, self.bar) { self.scroll_to(b.drag(m.y, grip)) },
                _ => {}
            }
            return;
        }
        // Obracanie karuzeli przeciąganiem.
        if let Some((x, start)) = self.grab {
            match m.act {
                tty::Act::Drag => {
                    let by = (m.x - x) as f32 / (self.size.0 as f32 * 0.30);
                    self.ring.drag(self.ring.pos - (start - by));
                    return;
                }
                tty::Act::Up => {
                    self.grab = None;
                    let dragged = std::mem::take(&mut self.ring.dragging);
                    self.ring.touch();
                    if dragged { return }
                }
                _ => {}
            }
        }
        let hit = self.hit(m.x, m.y);
        if hit == Hit::Term && !blocked && self.mode == Mode::Term {
            return self.term_mouse(m);
        }
        if let tty::Act::Wheel(n) = m.act {
            // Ciąg dalszy tego samego ruchu kółkiem po wyjściu z CMD nie obraca już karuzeli.
            let fresh = self.wheel.elapsed() > Duration::from_millis(300);
            self.wheel = Instant::now();
            if let Some(p) = &mut self.palette {
                let n = (p.sel as i32 - n).clamp(0, p.items.len().saturating_sub(1) as i32);
                p.sel = n as usize;
            } else if self.prompt.is_none() {
                match self.mode {
                    Mode::Hub | Mode::Page if hit == Hit::Strip => if n < 0 { self.mode = Mode::Term },
                    Mode::Hub => {
                        self.ring.touch();
                        match hit {
                            Hit::Tile(_) | Hit::Slide(_) if self.ring.selected() != Section::Commands => self.shelf_slide(-n.signum()),
                            _ => if fresh || self.rise < 0.01 { self.ring.turn(-n.signum()) },
                        }
                    }
                    Mode::Page => if let (Some(b), Some(p)) = (self.bar, self.pages.last_mut()) { p.scroll_to((b.at - n as f32 * 3.0).clamp(0.0, (b.total - b.view).max(0.0))) },
                    Mode::Term => match hit {
                        Hit::Bar => if let Some(t) = self.term_mut() { t.scroll(n * 3) },
                        _ => if n > 0 { self.leave_term() },
                    },
                }
            }
            return;
        }
        if m.act != tty::Act::Down || m.button != Button::Left { return }
        match hit {
            Hit::None => if self.mode == Mode::Hub && !blocked { self.grab = Some((m.x, self.ring.pos)) },
            Hit::Close => { self.palette = None; self.prompt = None }
            Hit::Home => self.home(),
            Hit::Session(id) => self.show_session(&id),
            Hit::New => self.action("new-terminal"),
            Hit::Spot(s) => {
                self.grab = Some((m.x, self.ring.pos));
                if s != self.ring.selected() { self.ring.go(s) } else if self.ring.settled() { self.grab = None; self.open_page(Kind::Section(s)) }
                self.ring.touch();
            }
            Hit::Tab(s) => {
                if s == self.ring.selected() { self.open_page(Kind::Section(s)) } else { self.ring.go(s) }
                self.ring.touch();
            }
            Hit::Chip(n) => self.chip(n),
            Hit::Row(_) | Hit::Side(_) if self.page().is_some_and(|p| p.kind == Kind::Folders) => self.folder_click(m.x, m.y, matches!(hit, Hit::Side(_))),
            Hit::Side(i) => {
                let Some(p) = self.page() else { return };
                p.select(i);
                if let Some(a) = p.current().and_then(|r| r.side.as_ref()).map(|b| b.act.clone()) { self.act(a) }
            }
            Hit::Row(i) => if let Some(p) = self.page() {
                // Wiersz z przyciskami tylko się rozwija; akcje i wiersze bez przycisków działają od razu.
                p.select(i);
                let bare = p.current().is_some_and(|r| r.info.is_empty() && r.buttons.is_empty());
                if bare || p.kind == Kind::Section(Section::Actions) && !p.open { self.page_enter() } else { p.toggle() }
            },
            Hit::Button(b) => {
                if let Some(p) = self.page() { p.button = b }
                self.page_enter();
            }
            Hit::Item(i) => {
                if let Some(p) = &mut self.palette { p.sel = i }
                self.palette_accept();
            }
            Hit::Term | Hit::Strip => self.mode = Mode::Term,
            Hit::Fold => self.leave_term(),
            Hit::Tile(i) => { self.ring.touch(); self.shelf_enter(i, true) }
            Hit::Slide(by) => { self.ring.touch(); self.shelf_slide(by * 3) }
            Hit::Bar => if let Some(b) = self.bar {
                let h = b.grab(m.y);
                if let Hold::Repeat(p, _) = h { self.scroll_to(b.step(p)) }
                self.hold = Some(h);
            },
            Hit::CloseTab(id) => {
                let busy = self.terms.iter().any(|t| t.id == id && t.state == State::Running);
                if busy && !self.leave_tab.as_ref().is_some_and(|(i, t)| *i == id && t.elapsed() < Duration::from_secs(5)) {
                    self.leave_tab = Some((id, Instant::now()));
                    self.note("Na tej karcie działa polecenie. Kliknij × jeszcze raz, aby je zakończyć.");
                } else {
                    self.close_session(id);
                }
            }
            Hit::Quit => self.action("quit"),
        }
    }

    fn term_mouse(&mut self, m: Mouse) {
        let area = self.term_area();
        let fresh = self.wheel.elapsed() > Duration::from_millis(300);
        if let tty::Act::Wheel(_) = m.act { self.wheel = Instant::now() }
        let Some(t) = self.term_mut() else { return };
        // Nad początkiem wyjścia jest karuzela. Rozpędzone kółko zatrzymuje się na krawędzi, żeby jej nie przeskoczyć.
        if matches!(m.act, tty::Act::Wheel(n) if n > 0) && t.at_top() {
            if fresh || t.history == 0 { self.leave_term() }
            return;
        }
        if let Some(data) = t.mouse(m, area) { return self.send(data) }
        // Jak w CMD: prawy przycisk kopiuje zaznaczenie albo wkleja.
        if m.act == tty::Act::Down && m.button == Button::Right {
            match t.take_selection() {
                Some(s) => self.copy(&s, "Skopiowano"),
                None => if let Some(s) = self.tty.paste() { self.paste(&s) },
            }
        }
    }

    fn scroll_to(&mut self, at: f32) {
        match self.mode {
            Mode::Page => if let Some(p) = self.page() { p.scroll_to(at) },
            _ => if let Some(t) = self.term_mut() { t.scroll_to(at) },
        }
    }

    // ── Animacje ──

    /// Ile klatek na sekundę jest teraz potrzebnych; 0 = rysuj tylko po zdarzeniach.
    pub fn pace(&self) -> u32 {
        let near = |a: f32, b: f32| (a - b).abs() < 0.001;
        let changing = !near(self.open, self.open_goal()) || !near(self.rise, self.rise_goal()) || self.titles.2 < 1.0
            || self.pages.last().is_some_and(Page::moving) || self.palette.as_ref().is_some_and(|p| p.rise < 1.0) || !self.ring.settled();
        if changing || self.curtain.is_some() || self.hold.is_some() || self.closing.is_some() || !near(self.strip, self.strip_goal()) { return 30 }
        if self.still() || !self.focused { return 0 }
        match self.mode {
            Mode::Hub => 30,
            Mode::Page => 15,
            Mode::Term if self.settings.festive && !self.term().is_some_and(Term::alternate) => 8,
            Mode::Term => if self.scanning { 6 } else { 0 },
        }
    }
    fn strip_goal(&self) -> f32 {
        crate::draw::strip(self.size, self.mode, self.pages.is_empty(), self.ring.selected()) as f32
    }
    fn open_goal(&self) -> f32 {
        if self.pages.is_empty() { 0.0 } else { 1.0 }
    }
    fn rise_goal(&self) -> f32 {
        if self.mode == Mode::Term { 1.0 } else { 0.0 }
    }

    pub fn step(&mut self, dt: f32) {
        let still = self.still();
        let toward = |v: f32, goal: f32, speed: f32| {
            if still { return goal }
            let n = v + (goal - v) * (1.0 - (-speed * dt).exp());
            if (goal - n).abs() < 0.004 { goal } else { n }
        };
        self.time += dt;
        self.intro += dt;
        self.snowed += dt;
        if let Some((t, _)) = &mut self.curtain {
            *t += dt / 1.1;
            if *t >= 1.0 { self.curtain = None }
        }
        if let Some((t, _)) = &mut self.closing {
            *t += dt;
            if *t >= vanish::TIME { self.quit = true }
            return;
        }
        // Przytrzymana strzałka albo tor przewija dalej.
        if let (Some(Hold::Repeat(p, wait)), Some(b)) = (&mut self.hold, self.bar) {
            *wait -= dt;
            if *wait <= 0.0 && b.part(self.mouse.1) == *p {
                let to = b.step(*p);
                *wait = 0.05;
                self.scroll_to(to);
            }
        }
        self.strip = if self.strip < 0.0 { self.strip_goal() } else { toward(self.strip, self.strip_goal(), 9.0) };
        if (self.strip - self.strip_goal()).abs() < 0.04 { self.strip = self.strip_goal() }
        self.step_shelf(dt);
        self.open = toward(self.open, self.open_goal(), 9.0);
        self.rise = toward(self.rise, self.rise_goal(), 11.0);
        let hovering = self.mode == Mode::Hub && matches!(self.hit(self.mouse.0, self.mouse.1), Hit::Spot(_) | Hit::Tab(_) | Hit::Tile(_) | Hit::Slide(_) | Hit::Strip);
        let auto = self.mode == Mode::Hub && !still && self.intro >= INTRO && self.palette.is_none() && self.focused && !hovering && !self.focus;
        let before = self.ring.selected();
        self.ring.step(dt, auto, still);
        if self.ring.selected() != before { self.focus = false }
        let emblem = self.pages.last().and_then(|p| p.current()).and_then(|r| r.icon);
        if emblem.map(|a| a as *const _) != self.emblem.map(|a| a as *const _) {
            if self.open > 0.5 { self.ring.flip() }
            self.emblem = emblem;
        }
        let now = match self.pages.last() { Some(p) => (p.kind.title().to_owned(), p.kind.section()), None => (self.ring.selected().name().to_owned(), self.ring.selected()) };
        if now != self.titles.1 {
            if now.1 != self.titles.1 .1 { self.deal = 0.0 }
            self.titles = (Some(std::mem::replace(&mut self.titles.1, now)), self.titles.1.clone(), 0.0);
        }
        if self.intro >= INTRO - 0.7 {
            self.titles.2 = if still { 1.0 } else { (self.titles.2 + dt / 0.62).min(1.0) };
        }
        if let Some(p) = self.pages.last_mut() { p.step(dt, still) }
        if let Some(p) = &mut self.palette { p.rise = if still { 1.0 } else { (p.rise + dt / 0.14).min(1.0) } }
    }
}

/// Słowo wpisane w CMD, które otwiera ekran CMDK. Tylko polskie nazwy, bo te nie kolidują z programami.
fn screen_word(line: &str) -> Option<fn(&mut App)> {
    let go: fn(&mut App) = match line.trim().to_lowercase().as_str() {
        "paleta" => |a| a.open_palette("/"),
        "karuzela" => App::home,
        #[cfg(debug_assertions)]
        "awaria-testowa" => |a| a.action("fault"),
        "dodaj" | "katalogi" => App::open_folders,
        "polecenia" | "historia" => |a| a.open_page(Kind::Section(Section::Commands)),
        "projekty" => |a| a.open_page(Kind::Section(Section::Projects)),
        "agenci" => |a| a.open_page(Kind::Section(Section::Agents)),
        "środowiska" | "srodowiska" => |a| a.open_page(Kind::Section(Section::Tools)),
        "akcje" => |a| a.open_page(Kind::Section(Section::Actions)),
        "święta" | "swieta" => |a| a.action("festive"),
        "ustawienia" => |a| a.open_page(Kind::Section(Section::Settings)),
        _ => return None,
    };
    Some(go)
}
