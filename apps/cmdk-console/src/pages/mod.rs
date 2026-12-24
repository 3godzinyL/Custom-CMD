//! Treść list. Każda funkcja pobiera dane z silnika i zamienia je na wiersze; działa w wątku roboczym.
mod panels;
mod sections;
pub mod time;

use crate::app::Act;
use crate::page::Row;
use crate::scene::icons;
use crate::theme::Section;
use anyhow::Result;
use cmdk_core::Engine;
use serde_json::{json, Value};

pub use panels::ACTIONS;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Section(Section), Folders, Aliases, Plugins, Doctor, System }

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Kind::Section(s) => s.name(),
            Kind::Folders => "Dodaj katalog",
            Kind::Aliases => "Aliasy",
            Kind::Plugins => "Pluginy",
            Kind::Doctor => "Diagnostyka",
            Kind::System => "System",
        }
    }
    pub fn section(self) -> Section {
        match self { Kind::Section(s) => s, Kind::Folders => Section::Projects, _ => Section::Actions }
    }
    pub fn panel(name: &str) -> Kind {
        match name {
            "settings" => Kind::Section(Section::Settings),
            "aliases" => Kind::Aliases,
            "plugins" => Kind::Plugins,
            "doctor" => Kind::Doctor,
            "system" => Kind::System,
            _ => Kind::Section(Section::Terminal),
        }
    }
    /// Co się dzieje po Enterze, do paska podpowiedzi.
    pub fn enter(self) -> &'static str {
        match self {
            Kind::Section(Section::Commands) => "wykonaj",
            Kind::Section(Section::Projects) => "otwórz",
            Kind::Section(Section::Agents) => "wybierz projekt",
            Kind::Section(Section::Tools) | Kind::Section(Section::Actions) => "uruchom",
            Kind::Section(Section::Terminal) => "przejdź",
            Kind::Section(Section::Settings) => "zmień",
            Kind::Folders => "dodaj",
            Kind::Doctor | Kind::System => "kopiuj",
            Kind::Aliases | Kind::Plugins => "wybierz",
        }
    }
}

#[derive(Default)]
pub struct Data { pub rows: Vec<Row>, pub summary: String, pub empty: String }

pub struct Query { pub text: String, pub flags: [u8; 6], pub cwd: Option<String> }

/// Filtr sterowany klawiszem Fn: (numer klawisza, napis, czy włączony).
pub fn chips(k: Kind, flags: &[u8; 6]) -> Vec<(u8, &'static str, bool)> {
    let on = |i: usize| flags[i] != 0;
    match k {
        Kind::Section(Section::Commands) => vec![
            (2, ["Cała historia", "Dziś", "7 dni"][flags[2] as usize % 3], on(2)),
            (3, "Ten katalog", on(3)),
            (4, "Ulubione", on(4)),
            (5, "Z błędem", on(5)),
        ],
        Kind::Section(Section::Projects) => vec![(2, "Dodaj katalog", true)],
        Kind::Folders => vec![(2, "Ukryte", false), (5, "Odśwież", false)],
        Kind::Section(Section::Tools) => vec![(2, "Także niezainstalowane", on(2)), (3, "Do sprawdzenia", on(3)), (5, "Skanuj", false)],
        _ => vec![],
    }
}

pub fn build(e: &Engine, k: Kind, q: &Query) -> Result<Data> {
    match k {
        Kind::Section(s) => sections::build(e, s, q),
        _ => panels::build(e, k, q),
    }
}

/// Zawartość sekcji pokazywana na karuzeli bez otwierania listy.
#[derive(Default)]
pub struct Shelf { pub caption: String, pub rows: Vec<Row>, pub empty: String }

pub fn shelves(e: &Engine) -> Result<Vec<Shelf>> {
    let captions = captions(e)?;
    Section::ALL.into_iter().zip(captions).map(|(s, caption)| {
        // Terminal pokazuje żywą sesję zamiast listy.
        if s == Section::Terminal { return Ok(Shelf { caption, ..Shelf::default() }) }
        let d = sections::build(e, s, &Query { text: String::new(), flags: [0; 6], cwd: None })?;
        let mut rows = d.rows;
        rows.truncate(40);
        if s == Section::Projects {
            rows.insert(0, Row {
                id: "add".into(), icon: icons::get("add-project"), enter: Some(Act::Do("add-project".into())), short: "Dodaj katalog",
                tag: ("z dysku".into(), None), tip: "Dyski, foldery profilu i projekty znalezione na komputerze. Wybierz i dodaj.".into(), ..Row::default()
            });
        }
        Ok(Shelf { caption, rows, empty: d.empty })
    }).collect()
}

fn captions(e: &Engine) -> Result<[String; Section::COUNT]> {
    let list = |m: &str, p: Value| -> Result<Vec<Value>> { Ok(e.call(m, p)?.as_array().cloned().unwrap_or_default()) };
    let names = |v: &[Value], key: &str, n: usize| v.iter().take(n).filter_map(|x| x[key].as_str()).collect::<Vec<_>>().join(", ");
    let sessions = list("session.list", json!({}))?;
    let saved = e.call("app.bootstrap", json!({}))?["recovery"].as_array().map_or(0, Vec::len);
    let busy = sessions.iter().filter(|s| s["state"] == "running").count();
    let last = list("history.query", json!({ "limit": 1 }))?;
    let projects = list("projects.list", json!({ "limit": 1 }))?;
    let agents: Vec<Value> = list("agents.list", json!({}))?.into_iter().filter(|a| !a["report"]["executable"].is_null()).collect();
    let tools = list("tools.list", json!({}))?;
    let found = tools.iter().filter(|t| t["status"] != "NOT_AVAILABLE").count();
    let issues = tools.iter().filter(|t| matches!(t["status"].as_str(), Some("CONFLICT" | "BROKEN" | "OUTDATED"))).count();
    Ok([
        match (saved, busy) {
            (n, _) if n > 0 => format!("CMDK nie zamknął się poprawnie. Sesje do przywrócenia: {n}"),
            (_, 0) => format!("Otwarte sesje: {}. Naciśnij Tab albo po prostu pisz.", sessions.len()),
            (_, n) => format!("Otwarte sesje: {}, zajęte: {n}", sessions.len()),
        },
        last.first().map_or("Historia czeka na pierwsze polecenie.".into(), |h| format!("Ostatnie: {}", time::ago(h["startedAt"].as_i64().unwrap_or(0)))),
        if projects.is_empty() { "Dodaj pierwszy katalog albo po prostu wejdź do niego w CMD.".into() } else { "Ostatnio używane. Wybierz, a otworzy się w nowej karcie.".into() },
        if agents.is_empty() { "Codex, Claude Code, Gemini i inni. Żadnego jeszcze nie wykryto.".into() } else { format!("Gotowe: {}", names(&agents, "name", 4)) },
        match (tools.is_empty(), issues) {
            (true, _) => "Trwa pierwsze wykrywanie narzędzi…".into(),
            (_, 0) => format!("Wykryte narzędzia: {found}"),
            _ => format!("Wykryte narzędzia: {found}, do sprawdzenia: {issues}"),
        },
        "Nowe karty, skanowanie, aliasy, pluginy i diagnostyka".into(),
        "Wybierz, aby przełączyć. Zapisuje się od razu.".into(),
    ])
}
