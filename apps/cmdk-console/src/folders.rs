//! Ekran „Dodaj katalog”: dyski, profil i znalezione projekty jako drzewo.
//! Dysk czyta zawsze wątek roboczy, a ten moduł tylko składa wiersze z tego, co już przyszło.
use crate::app::{Act, App};
use crate::page::{span, Button, Node, Row, Tone};
use crate::pages::{time, Data, Kind};
use crate::scene::icons;
use crate::screen::Rect;
use crate::tty::{Code, Key};
use anyhow::{anyhow, Result};
use cmdk_core::Engine;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::{Duration, Instant};

/// Ile znalezionych projektów widać bez rozwijania reszty.
const FIRST: usize = 6;
const MATCHES: usize = 200;

#[derive(Clone, Debug, Default)]
struct Item { name: String, path: String, git: bool, stack: Option<String> }

enum Dir { Wait(Instant), Ready(Vec<Item>, usize), Bad(String) }

struct Drive { root: String, kind: String, space: Option<Result<(String, f64, f64), String>> }

#[derive(Default)]
pub struct Folders {
    drives: Vec<Drive>,
    places: Vec<(String, String)>,
    dirs: HashMap<String, Dir>,
    /// Rozwinięte węzły: identyfikator wiersza → ścieżka.
    open: HashMap<String, String>,
    /// Co jest już w Projektach, a co dodano przed chwilą na tym ekranie.
    listed: HashSet<String>,
    fresh: HashSet<String>,
    hidden: bool,
    found: Vec<Item>,
    /// Ścieżka i ta sama ścieżka małymi literami.
    index: Vec<(String, String)>,
    surveying: bool,
    ready: bool,
    redraw: Option<Instant>,
    /// Ktoś już klika albo pisze na tym ekranie, więc lista nie może się sama rozwinąć.
    touched: bool,
    /// Wiersze ostatnio narysowane, a przez chwilę po zmianie z tła także te sprzed niej.
    seen: Vec<(Rect, String)>,
    prior: Option<(Instant, Vec<(Rect, String)>)>,
    pushed: bool,
}

/// Tyle trwa, zanim człowiek zauważy, że lista się przesunęła, i wstrzyma kliknięcie.
const REACTION: Duration = Duration::from_millis(350);

fn at(rows: &[(Rect, String)], x: i32, y: i32) -> Option<&String> {
    rows.iter().rev().find(|(r, _)| r.has(x, y)).map(|(_, id)| id)
}

fn key(path: &str) -> String {
    path.trim_end_matches('\\').to_lowercase()
}
fn name(path: &str) -> &str {
    let p = path.trim_end_matches('\\');
    p.rsplit('\\').next().filter(|n| !n.is_empty()).unwrap_or(p)
}
fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_owned()
}
fn item(v: &Value) -> Item {
    Item { name: text(v, "name"), path: text(v, "path"), git: v["git"] == true, stack: v["stack"].as_str().map(str::to_owned) }
}

/// Wpisana ścieżka jako (katalog, początek nazwy). `None`, gdy to zwykłe szukanie po nazwie.
fn as_path(q: &str) -> Option<(String, String)> {
    let q = q.trim().trim_matches('"').replace('/', "\\");
    let b = q.as_bytes();
    let share = q.starts_with("\\\\");
    if !share && !(b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':') { return None }
    if b.len() == 2 { return Some((q.to_uppercase() + "\\", String::new())) }
    let cut = q.rfind('\\')?;
    let (dir, rest) = (&q[..=cut], &q[cut + 1..]);
    // `\\serwer\udział` to najkrótsza ścieżka sieciowa, którą da się otworzyć.
    if share && dir.trim_matches('\\').matches('\\').count() < 1 { return Some((String::new(), String::new())) }
    Some((dir.to_owned(), rest.to_owned()))
}

/// Praca w tle, która zawsze oddaje wynik: nawet błąd w programie wraca jako komunikat w drzewie.
fn safely(e: &Engine, method: &str, p: Value) -> Result<Value> {
    catch_unwind(AssertUnwindSafe(|| e.call(method, p))).unwrap_or_else(|_| Err(anyhow!("nieoczekiwany błąd, szczegóły w dzienniku")))
}

impl Folders {
    fn side(&self, path: &str) -> Button {
        let k = key(path);
        if self.fresh.contains(&k) { return Button { label: "√ dodano".into(), act: Act::Unadd(path.into()) } }
        if self.listed.contains(&k) { return Button { label: "√ na liście".into(), act: Act::Note(format!("{} jest już w Projektach. Usuniesz go tam.", name(path))) } }
        Button { label: "+ dodaj".into(), act: Act::Add(vec![path.into()]) }
    }

    /// Wiersz zwykłego katalogu.
    fn row(&self, id: String, guide: &str, it: &Item, parent: Option<String>, full: bool) -> Row {
        let open = self.open.contains_key(&id);
        // Wczytany i pusty katalog nie udaje, że można go rozwinąć.
        let empty = matches!(self.dirs.get(&key(&it.path)), Some(Dir::Ready(v, _)) if v.is_empty());
        let project = it.git || it.stack.is_some();
        let mut main = vec![span(format!("{guide}{}", if empty { "·" } else if open { "▼" } else { "►" }), Tone::Dim), span(&it.name, if project { Tone::Hue } else { Tone::Bright }).bold()];
        if full { main[1].pad = 26; main.push(span(&it.path, Tone::Dim).tail()) }
        let kind = match (&it.stack, it.git) { (Some(s), true) => format!("{s}, Git"), (Some(s), _) => s.clone(), (_, true) => "Git".into(), _ => String::new() };
        let side = self.side(&it.path);
        Row {
            main,
            meta: if kind.is_empty() { vec![] } else { vec![span(kind, Tone::Text)] },
            icon: it.stack.as_ref().and_then(|s| icons::get(&s.to_lowercase())).or_else(|| icons::get(if it.git { "repo" } else { "folder" })),
            enter: Some(side.act.clone()),
            side: Some(side),
            node: Some(Node { path: it.path.clone(), open, parent, fold: !empty }),
            id,
            ..Row::default()
        }
    }

    /// Zawartość rozwiniętego węzła, razem z podpowiedziami o wczytywaniu i błędach.
    fn branch(&self, out: &mut Vec<Row>, id: &str, path: &str, guide: &str, group: &Option<String>) {
        if !self.open.contains_key(id) { return }
        let info = |t: String, tone| Row { id: format!("{id}|?"), group: group.clone(), main: vec![span(format!("{guide}└─"), Tone::Dim), span(t, tone)], enter: Some(Act::None), node: Some(Node { parent: Some(id.into()), ..Node::default() }), ..Row::default() };
        match self.dirs.get(&key(path)) {
            None => {}
            Some(Dir::Wait(t)) => out.push(info(match t.elapsed().as_secs() { 0..=2 => "wczytuję…".into(), n => format!("dysk nie odpowiada od {n} s, nadal czekam. Możesz robić coś innego.") }, Tone::Dim)),
            Some(Dir::Bad(e)) => out.push(info(format!("{e}   F5 próbuje ponownie"), Tone::Warn)),
            Some(Dir::Ready(items, more)) => {
                if items.is_empty() { out.push(info("brak podkatalogów, ale sam katalog możesz dodać".into(), Tone::Dim)) }
                for (n, it) in items.iter().enumerate() {
                    let last = n + 1 == items.len() && *more == 0;
                    let child = format!("{id}|{}", it.name.to_lowercase());
                    let mut r = self.row(child.clone(), &format!("{guide}{} ", if last { "└─" } else { "├─" }), it, Some(id.into()), false);
                    r.group = group.clone();
                    out.push(r);
                    self.branch(out, &child, &it.path, &format!("{guide}{}  ", if last { " " } else { "│" }), group);
                }
                if *more > 0 { out.push(info(format!("i jeszcze {more}. Wpisz nazwę albo ścieżkę, aby je znaleźć."), Tone::Dim)) }
            }
        }
    }

    /// Wyniki przeglądu dysków. Gdy ktoś już pracuje na liście, zostają zwinięte, żeby nic nie uciekło spod kursora.
    fn land(&mut self, found: Vec<Item>, index: Vec<(String, String)>) {
        if self.touched && self.found.is_empty() { self.open.remove("found"); }
        (self.found, self.index) = (found, index);
    }

    /// Zapamiętuje, co naprawdę widać na ekranie.
    pub fn drawn(&mut self, rows: Vec<(Rect, String)>) {
        let old = std::mem::replace(&mut self.seen, rows);
        if std::mem::take(&mut self.pushed) && !old.is_empty() && old != self.seen { self.prior = Some((Instant::now(), old)) }
    }

    /// Wiersz, w który ktoś celował. `None`, gdy wyniki z tła właśnie podstawiły pod kursor inny katalog.
    fn aim(&self, x: i32, y: i32) -> Option<&str> {
        let id = at(&self.seen, x, y)?;
        match &self.prior {
            Some((when, old)) if when.elapsed() < REACTION && old.iter().any(|(r, _)| r.y == y) && !old.iter().any(|(r, o)| r.y == y && o == id) => None,
            _ => Some(id),
        }
    }

    pub fn build(&self, query: &str, cwd: &str) -> Data {
        let mut rows = vec![];
        let empty = match as_path(query) {
            Some((dir, rest)) => { self.path_rows(&mut rows, &dir, &rest); if dir.is_empty() { "Dopisz nazwę udziału, np. \\\\serwer\\udział\\" } else { "W tym katalogu nic tak się nie zaczyna." } }
            None if query.trim().is_empty() => { self.tree_rows(&mut rows, cwd); "Wczytuję dyski…" }
            None => { self.search_rows(&mut rows, query); if self.surveying { "Jeszcze przeglądam dyski…" } else { "Nie ma takiego katalogu wśród przejrzanych. Możesz wkleić pełną ścieżkę." } }
        };
        Data { rows, summary: "Wybierz katalog, a trafi do Projektów. Możesz też wpisać nazwę albo wkleić ścieżkę.".into(), empty: empty.into() }
    }

    fn tree_rows(&self, out: &mut Vec<Row>, cwd: &str) {
        let group = Some("Od razu".to_owned());
        let new: Vec<String> = self.found.iter().filter(|p| !self.listed.contains(&key(&p.path))).map(|p| p.path.clone()).collect();
        let open = self.open.contains_key("found");
        out.push(Row {
            id: "found".into(),
            group: group.clone(),
            main: vec![span(if open { "▼" } else { "►" }, Tone::Dim), span("Projekty znalezione na dyskach", Tone::Bright).bold()],
            meta: vec![span(match (self.surveying, self.found.len(), new.len()) {
                (true, ..) => "szukam…".into(),
                (_, 0, _) => "nic nowego".into(),
                (_, n, 0) => format!("{n}, wszystkie już na liście"),
                (_, _, n) => format!("do dodania: {n}"),
            }, if new.is_empty() { Tone::Dim } else { Tone::Good })],
            icon: icons::get("search-history"),
            side: (new.len() > 1).then(|| Button { label: "+ dodaj wszystkie".into(), act: Act::Sure(Box::new(Act::Add(new))) }),
            enter: Some(Act::Fold("found".into(), String::new())),
            node: Some(Node { path: String::new(), open, parent: None, fold: true }),
            ..Row::default()
        });
        if open {
            let all = self.open.contains_key("found+");
            let shown = if all || self.found.len() <= FIRST + 1 { self.found.len() } else { FIRST };
            for (n, it) in self.found.iter().take(shown).enumerate() {
                let last = n + 1 == self.found.len();
                let id = format!("found|{}", key(&it.path));
                let mut r = self.row(id.clone(), if last { "└─ " } else { "├─ " }, it, Some("found".into()), true);
                r.group = group.clone();
                out.push(r);
                self.branch(out, &id, &it.path, if last { "   " } else { "│  " }, &group);
            }
            if shown < self.found.len() {
                out.push(Row {
                    id: "found+".into(), group: group.clone(),
                    main: vec![span("└─", Tone::Dim), span(format!("pokaż pozostałe: {}", self.found.len() - shown), Tone::Text)],
                    enter: Some(Act::Fold("found+".into(), String::new())),
                    node: Some(Node { path: String::new(), open: false, parent: Some("found".into()), fold: true }),
                    ..Row::default()
                });
            }
        }
        if !cwd.is_empty() { self.place(out, "cwd", "Bieżący katalog w CMD", cwd, &group) }

        let group = Some("Dyski".to_owned());
        for d in &self.drives {
            let id = format!("drive|{}", d.root);
            let open = self.open.contains_key(&id);
            let kind = match d.kind.as_str() { "removable" => "wymienny", "network" => "sieciowy", "cd" => "CD/DVD", "ram" => "RAM", _ => "dysk" };
            let (label, meta) = match &d.space {
                None => (String::new(), vec![span("sprawdzam…", Tone::Dim)]),
                Some(Err(e)) => (String::new(), vec![span(e, Tone::Dim)]),
                Some(Ok((label, free, total))) => {
                    let used = if *total > 0.0 { 1.0 - free / total } else { 0.0 };
                    let full = (used * 20.0).round() as usize;
                    let tone = if used > 0.92 { Tone::Bad } else if used > 0.8 { Tone::Warn } else { Tone::Hue };
                    (label.clone(), vec![span("■".repeat(full.min(20)) + &"·".repeat(20 - full.min(20)), tone), span(format!("wolne {} z {}", time::bytes(*free), time::bytes(*total)), Tone::Dim).pad(26)])
                }
            };
            out.push(Row {
                main: vec![span(if open { "▼" } else { "►" }, Tone::Dim), span(d.root.trim_end_matches('\\'), Tone::Bright).bold(), span(if label.is_empty() { kind.into() } else { format!("{label}   {kind}") }, Tone::Text)],
                meta, group: group.clone(), icon: icons::get("disk"),
                enter: Some(Act::Fold(id.clone(), d.root.clone())),
                node: Some(Node { path: d.root.clone(), open, parent: None, fold: true }),
                id: id.clone(),
                ..Row::default()
            });
            self.branch(out, &id, &d.root, "", &group);
        }

        let group = Some("Twój profil".to_owned());
        for (id, path) in &self.places {
            let label = match id.as_str() { "profile" => "Folder użytkownika", "desktop" => "Pulpit", "documents" => "Dokumenty", "downloads" => "Pobrane", _ => "OneDrive" };
            self.place(out, id, label, path, &group);
        }
    }

    fn place(&self, out: &mut Vec<Row>, id: &str, label: &str, path: &str, group: &Option<String>) {
        let mut r = self.row(id.into(), "", &Item { name: label.into(), path: path.into(), ..Item::default() }, None, true);
        r.group = group.clone();
        out.push(r);
        self.branch(out, id, path, "", group);
    }

    fn path_rows(&self, out: &mut Vec<Row>, dir: &str, rest: &str) {
        if dir.is_empty() { return }
        let group = Some(dir.to_owned());
        let push = |out: &mut Vec<Row>, it: &Item| {
            let mut r = self.row(format!("path|{}", key(&it.path)), "", it, None, false);
            r.group = group.clone();
            // Strzałka w prawo wchodzi głębiej, zamiast rozwijać.
            if let Some(n) = &mut r.node { n.open = false }
            out.push(r);
        };
        match self.dirs.get(&key(dir)) {
            None | Some(Dir::Wait(_)) => out.push(Row { id: "path?".into(), group: group.clone(), main: vec![span("wczytuję…", Tone::Dim)], enter: Some(Act::None), ..Row::default() }),
            Some(Dir::Bad(e)) => out.push(Row { id: "path?".into(), group: group.clone(), main: vec![span(e, Tone::Warn)], enter: Some(Act::None), ..Row::default() }),
            Some(Dir::Ready(items, _)) => {
                // Sam wpisany katalog, o ile nie jest całym dyskiem.
                if rest.is_empty() && dir.trim_end_matches('\\').contains('\\') { push(out, &Item { name: format!("{} (ten katalog)", name(dir)), path: dir.trim_end_matches('\\').into(), ..Item::default() }) }
                let low = rest.to_lowercase();
                let (starts, others): (Vec<&Item>, Vec<&Item>) = items.iter().filter(|i| i.name.to_lowercase().contains(&low)).partition(|i| i.name.to_lowercase().starts_with(&low));
                for it in starts.into_iter().chain(others) { push(out, it) }
            }
        }
    }

    fn search_rows(&self, out: &mut Vec<Row>, query: &str) {
        let q = query.trim().to_lowercase();
        let words: Vec<&str> = q.split_whitespace().collect();
        let mut seen = HashSet::new();
        let mut hits: Vec<(u8, usize, Item)> = vec![];
        let mut look = |it: Item, low: &str| {
            if !words.iter().all(|w| low.contains(w)) || !seen.insert(low.trim_end_matches('\\').to_owned()) { return }
            let n = name(low);
            let rank = match () { _ if n == q => 0, _ if n.starts_with(words[0]) => 1, _ if words.iter().all(|w| n.contains(w)) => 2, _ => 3 };
            hits.push((rank, it.path.len(), it));
        };
        for it in &self.found { look(it.clone(), &it.path.to_lowercase()) }
        for d in self.dirs.values() {
            if let Dir::Ready(v, _) = d { for it in v { look(it.clone(), &it.path.to_lowercase()) } }
        }
        for (path, low) in &self.index { look(Item { name: name(path).into(), path: path.clone(), ..Item::default() }, low) }
        hits.sort_by(|a, b| (a.0, a.1, &a.2.path).cmp(&(b.0, b.1, &b.2.path)));
        for (.., it) in hits.into_iter().take(MATCHES) {
            let id = format!("hit|{}", key(&it.path));
            out.push(self.row(id.clone(), "", &it, None, true));
            self.branch(out, &id, &it.path, "", &None);
        }
    }

    fn waiting(&self) -> bool {
        self.dirs.values().any(|d| matches!(d, Dir::Wait(_)))
    }
}

impl App {
    /// Wejście na ekran. Drzewo z poprzedniego razu pokazuje się od razu, a świeże dane dochodzą w tle.
    pub fn open_folders(&mut self) {
        if !self.folders.ready {
            self.folders.ready = true;
            self.folders.open.insert("found".into(), String::new());
            self.survey();
        }
        self.folders.fresh.clear();
        self.folders.touched = false;
        self.folders.seen.clear();
        self.folders.prior = None;
        self.job(|e| safely(e, "projects.paths", json!({})), |app, r| match r {
            Ok(v) => {
                app.folders.listed = v.as_array().into_iter().flatten().filter_map(|p| p.as_str()).map(key).collect();
                app.show_folders();
            }
            Err(e) => app.error(&e),
        });
        self.job(|e| safely(e, "folders.roots", json!({})), |app, r| match r {
            Ok(v) => app.install_roots(&v),
            Err(e) => app.error(&e),
        });
        self.open_page(Kind::Folders);
    }

    fn install_roots(&mut self, v: &Value) {
        let old = std::mem::take(&mut self.folders.drives);
        let mut old: HashMap<String, Drive> = old.into_iter().map(|d| (d.root.clone(), d)).collect();
        self.folders.drives = v["drives"].as_array().into_iter().flatten().map(|d| {
            let root = text(d, "root");
            Drive { space: old.remove(&root).and_then(|d| d.space), kind: text(d, "kind"), root }
        }).collect();
        let first = self.folders.places.is_empty();
        self.folders.places = v["places"].as_array().into_iter().flatten().map(|p| (text(p, "id"), text(p, "path"))).collect();
        // Każdy dysk osobno: uśpiony albo sieciowy nie wstrzymuje pozostałych.
        for root in self.folders.drives.iter().map(|d| d.root.clone()).collect::<Vec<_>>() {
            let to = root.clone();
            self.job(move |e| safely(e, "folders.space", json!({ "path": root })), move |app, r| {
                let s = r.map(|v| (text(&v, "label"), v["free"].as_f64().unwrap_or(0.0), v["total"].as_f64().unwrap_or(0.0))).map_err(|e| e.to_string());
                if let Some(d) = app.folders.drives.iter_mut().find(|d| d.root == to) { d.space = Some(s) }
                app.show_folders();
            });
        }
        if let (true, Some((id, path))) = (first, self.folders.places.iter().find(|p| p.0 == "profile").cloned()) {
            self.folders.open.insert(id, path.clone());
            self.fetch(&path);
        }
        self.show_folders();
    }

    fn survey(&mut self) {
        if std::mem::replace(&mut self.folders.surveying, true) { return }
        self.job(|e| {
            // Testy sprawdzają w ten sposób komputer z powolnym dyskiem.
            #[cfg(debug_assertions)]
            if let Some(ms) = std::env::var("CMDK_SLOW_SURVEY").ok().and_then(|v| v.parse().ok()) { std::thread::sleep(Duration::from_millis(ms)) }
            safely(e, "folders.survey", json!({}))
        }, |app, r| {
            app.folders.surveying = false;
            match r {
                Ok(v) => {
                    let found = v["projects"].as_array().into_iter().flatten().map(item).collect();
                    let index = v["index"].as_array().into_iter().flatten().filter_map(|p| p.as_str()).map(|p| (p.to_owned(), p.to_lowercase())).collect();
                    app.folders.land(found, index);
                }
                Err(e) => app.error(&e),
            }
            app.show_folders();
        });
    }

    fn fetch(&mut self, path: &str) {
        let k = key(path);
        if path.is_empty() || self.folders.dirs.contains_key(&k) { return }
        self.folders.dirs.insert(k.clone(), Dir::Wait(Instant::now()));
        let (hidden, path) = (self.folders.hidden, path.to_owned());
        self.job(move |e| safely(e, "folders.list", json!({ "path": path, "on": hidden })), move |app, r| {
            // Odpowiedź sprzed odświeżenia albo zmiany filtra już nas nie dotyczy.
            if app.folders.hidden != hidden || !app.folders.dirs.contains_key(&k) { return }
            app.folders.dirs.insert(k, match r {
                Ok(v) => Dir::Ready(v["items"].as_array().into_iter().flatten().map(item).collect(), v["more"].as_u64().unwrap_or(0) as usize),
                Err(e) => Dir::Bad(e.to_string()),
            });
            app.show_folders();
        });
    }

    fn show_folders(&mut self) {
        if self.page().is_some_and(|p| p.kind == Kind::Folders) {
            self.folders.pushed = true;
            self.load(true)
        }
    }

    /// Składa wiersze z tego, co już wiadomo. Dysku nie dotyka.
    pub fn load_folders(&mut self, keep: bool) {
        let cwd = self.term().map(|t| t.cwd.clone()).unwrap_or_default();
        let Some(query) = self.page().map(|p| p.query.text.clone()) else { return };
        if let Some((dir, _)) = as_path(&query) { self.fetch(&dir) }
        self.folders.redraw = Some(Instant::now());
        let d = self.folders.build(&query, &cwd);
        if let Some(p) = self.page() { p.install(d, keep) }
    }

    /// Licznik przy dysku, który nie odpowiada.
    pub fn tick_folders(&mut self) {
        if self.folders.waiting() && self.folders.redraw.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) { self.show_folders() }
    }

    pub fn fold(&mut self, id: String, path: String) {
        if self.folders.open.remove(&id).is_none() {
            self.fetch(&path);
            self.folders.open.insert(id, path);
        }
        self.load(true);
    }

    pub fn add_folders(&mut self, paths: Vec<String>) {
        let sent = paths.clone();
        self.job(move |e| safely(e, "projects.addMany", json!({ "paths": sent })), move |app, r| match r {
            Ok(v) => {
                let failed: HashSet<String> = v["failed"].as_array().into_iter().flatten().filter_map(|p| p.as_str()).map(key).collect();
                for k in paths.iter().map(|p| key(p)).filter(|k| !failed.contains(k)) {
                    app.folders.listed.insert(k.clone());
                    app.folders.fresh.insert(k);
                }
                match (failed.len(), paths.as_slice()) {
                    (0, [one]) => app.note(format!("Dodano do Projektów: {}", name(one))),
                    (0, all) => app.note(format!("Dodano do Projektów: {}", all.len())),
                    (n, _) => app.error(&anyhow!("Nie udało się dodać: {n}. Katalog zniknął albo nie masz do niego dostępu.")),
                }
                app.changed();
            }
            Err(e) => app.error(&e),
        });
    }

    pub fn unadd_folder(&mut self, path: String) {
        let sent = path.clone();
        self.job(move |e| safely(e, "projects.remove", json!({ "path": sent })), move |app, r| match r {
            Ok(_) => {
                app.folders.listed.remove(&key(&path));
                app.folders.fresh.remove(&key(&path));
                app.note(format!("Cofnięto dodanie: {}", name(&path)));
                app.changed();
            }
            Err(e) => app.error(&e),
        });
    }

    fn changed(&mut self) {
        self.stale();
        self.show_folders();
    }

    pub fn refresh_folders(&mut self, all: bool) {
        self.folders.dirs.clear();
        for path in self.folders.open.values().cloned().collect::<Vec<_>>() { self.fetch(&path) }
        if all {
            self.survey();
            self.job(|e| safely(e, "folders.roots", json!({})), |app, r| if let Ok(v) = r { app.install_roots(&v) });
        }
        self.load(true);
    }
    pub fn toggle_hidden(&mut self) {
        self.folders.hidden ^= true;
        self.refresh_folders(false);
    }

    /// Klawisze drzewa. Zwraca fałsz, gdy klawisz ma działać jak na zwykłej liście.
    pub fn folder_key(&mut self, k: &Key) -> bool {
        self.folders.touched = true;
        let Some(p) = self.page() else { return false };
        let typed = p.query.text.clone();
        let node = p.current().and_then(|r| r.node.clone());
        let id = p.current().map(|r| r.id.clone()).unwrap_or_default();
        let path = as_path(&typed);
        match k.code {
            Code::Char(' ') if typed.is_empty() => if let Some(n) = node.filter(|n| n.fold) { self.fold(id, n.path) },
            Code::Right if path.is_some() => if let Some(n) = node.filter(|n| n.fold && !n.path.is_empty()) { self.dive(&n.path) },
            Code::Left if path.is_some() => {
                // Jeden poziom wyżej, a z korzenia dysku z powrotem do drzewa.
                let (dir, rest) = path.unwrap_or_default();
                let up = if rest.is_empty() { dir.trim_end_matches('\\').rfind('\\').map(|i| dir[..i].to_owned()) } else { Some(dir) };
                match up.filter(|u| !u.trim_matches('\\').is_empty()) { Some(u) => self.dive(&u), None => self.search_folders("") }
            }
            Code::Right => match node {
                Some(n) if n.fold && !n.open => self.fold(id, n.path),
                Some(n) if n.open => p.step_selection(1),
                _ => {}
            },
            Code::Left => match node {
                Some(n) if n.open => self.fold(id, n.path),
                Some(n) => if let Some(i) = n.parent.and_then(|u| p.data.rows.iter().position(|r| r.id == u)) { p.select(i) },
                None => {}
            },
            _ => return false,
        }
        true
    }

    fn dive(&mut self, path: &str) {
        self.search_folders(&format!("{}\\", path.trim_end_matches('\\')));
    }
    fn search_folders(&mut self, q: &str) {
        if let Some(p) = self.page() { p.query.set(q) }
        self.load(false);
    }

    /// Kliknięcie w wiersz rozwija katalog; dodaje przycisk po prawej.
    pub fn folder_click(&mut self, x: i32, y: i32, side: bool) {
        self.folders.touched = true;
        let Some(id) = self.folders.aim(x, y).map(str::to_owned) else { return };
        let Some(p) = self.page() else { return };
        let Some(i) = p.data.rows.iter().position(|r| r.id == id) else { return };
        p.select(i);
        let Some(r) = p.current() else { return };
        if side {
            if let Some(a) = r.side.as_ref().map(|b| b.act.clone()) { self.act(a) }
            return;
        }
        let (id, path) = (r.id.clone(), as_path(&p.query.text).is_some());
        match r.node.clone() {
            Some(n) if n.fold && path => self.dive(&n.path),
            Some(n) if n.fold => self.fold(id, n.path),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn it(path: &str, git: bool) -> Item {
        Item { name: name(path).into(), path: path.into(), git, stack: None }
    }
    fn sample() -> Folders {
        let mut f = Folders { drives: vec![Drive { root: "C:\\".into(), kind: "fixed".into(), space: Some(Ok(("System".into(), 1e11, 5e11))) }, Drive { root: "E:\\".into(), kind: "cd".into(), space: Some(Err("brak nośnika".into())) }], places: vec![("profile".into(), "C:\\Users\\jan".into())], ..Folders::default() };
        f.found = (0..20).map(|n| it(&format!("C:\\kod\\p{n}"), true)).collect();
        f.dirs.insert(key("C:\\"), Dir::Ready(vec![it("C:\\Kod", false), it("C:\\Users", false)], 0));
        f.dirs.insert(key("C:\\Kod"), Dir::Ready(vec![], 0));
        f.dirs.insert(key("C:\\Users"), Dir::Bad("brak dostępu".into()));
        for (id, p) in [("found", ""), ("drive|C:\\", "C:\\"), ("drive|C:\\|kod", "C:\\Kod"), ("drive|C:\\|users", "C:\\Users")] { f.open.insert(id.into(), p.into()); }
        f.listed.insert("c:\\kod\\p3".into());
        f
    }
    fn lines(d: &Data) -> Vec<String> {
        d.rows.iter().map(|r| r.main.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ")).collect()
    }

    #[test]
    fn tree_shows_branches_errors_and_unique_rows() {
        let f = sample();
        let d = f.build("", "C:\\Kod");
        let l = lines(&d);
        for want in ["├─ · Kod", "│  └─ brak podkatalogów, ale sam katalog możesz dodać", "└─ ▼ Users", "   └─ brak dostępu   F5 próbuje ponownie", "└─ pokaż pozostałe: 14", "► E: CD/DVD"] {
            assert!(l.iter().any(|x| x == want), "{want}\n{l:#?}");
        }
        let ids: HashSet<&str> = d.rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids.len(), d.rows.len());
        // „Dodaj wszystkie” pomija to, co już jest na liście, i wymaga potwierdzenia.
        let Some(Act::Sure(a)) = d.rows[0].side.as_ref().map(|b| b.act.clone()) else { panic!() };
        assert!(matches!(*a, Act::Add(v) if v.len() == 19));
    }

    #[test]
    fn late_results_do_not_move_rows_under_the_cursor() {
        let row = |y, id: &str| (Rect { x: 0, y, w: 40, h: 1 }, id.to_owned());
        let mut f = Folders::default();
        f.drawn(vec![row(5, "a"), row(6, "b")]);
        assert_eq!(f.aim(3, 6), Some("b"));
        // Dane z tła podstawiły pod kursor inny katalog: klik przepada, ale tylko przez chwilę.
        f.pushed = true;
        f.drawn(vec![row(5, "a"), row(6, "nowy"), row(7, "b")]);
        assert_eq!((f.aim(3, 5), f.aim(3, 6), f.aim(3, 7)), (Some("a"), None, Some("b")));
        f.prior = f.prior.take().map(|(_, old)| (Instant::now() - REACTION, old));
        assert_eq!(f.aim(3, 6), Some("nowy"));
        // Własne przewinięcie albo rozwinięcie niczego nie blokuje.
        f.drawn(vec![row(6, "b")]);
        assert_eq!(f.aim(3, 6), Some("b"));

        let mut f = Folders::default();
        f.open.insert("found".into(), String::new());
        f.touched = true;
        let before = f.build("", "C:\\Kod").rows.len();
        f.land((0..5).map(|n| it(&format!("C:\\p{n}"), true)).collect(), vec![]);
        assert_eq!(f.build("", "C:\\Kod").rows.len(), before);
    }

    #[test]
    fn typed_paths_and_names() {
        let f = sample();
        assert_eq!(as_path("c:"), Some(("C:\\".into(), String::new())));
        assert_eq!(as_path("\"C:/Kod/ab\""), Some(("C:\\Kod\\".into(), "ab".into())));
        assert_eq!(as_path("\\\\nas"), Some((String::new(), String::new())));
        assert_eq!(as_path("\\\\nas\\dane\\x"), Some(("\\\\nas\\dane\\".into(), "x".into())));
        assert_eq!(as_path("projekt"), None);
        assert_eq!(lines(&f.build("C:\\us", "")), ["▼ Users"].map(|s| s.replace('▼', "►")));
        assert!(lines(&f.build("C:\\Kod\\", ""))[0].contains("(ten katalog)"));
        assert!(lines(&f.build("p1", ""))[0].starts_with("► p1 "));
        // Dziwne zapytania nie mogą wywrócić ekranu.
        for q in ["\\", "\\\\", "\\\\\\\\", ":", "ż:", "C:\\\\\\", "\"", "   ", "\\\\a\\b", "C:ą", "ą\\b", "🎄", "C:\\🎄"] { f.build(q, ""); }
        assert!(f.build("nie ma takiego", "").rows.is_empty());
    }
}
