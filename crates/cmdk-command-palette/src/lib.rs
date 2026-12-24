//! Slash Engine: podpowiedzi dla wpisu zaczynającego się od `/`.
//! Czysta logika bez dostępu do systemu. Dane (projekty, aliasy, agenci) podaje silnik.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub label: String,
    pub detail: String,
    /// Sekcja interfejsu; decyduje o kolorze znacznika.
    pub section: &'static str,
    /// Co wpisać po naciśnięciu Tab.
    pub complete: String,
    pub action: Value,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Palette {
    pub title: String,
    pub items: Vec<Item>,
    pub empty: String,
}

/// (nazwa, opis, sekcja, akcja)
const BUILTIN: &[(&str, &str, &str, &str)] = &[
    ("cd", "Zmień katalog", "projects", "arg"),
    ("clear", "Wyczyść terminal", "actions", "clear"),
    ("add", "Dodaj katalog do Projektów: drzewo dysków", "projects", "add-project"),
    ("recent", "Ostatnie projekty", "projects", "card:projects"),
    ("history", "Szukaj w historii poleceń", "commands", "search-history"),
    ("agents", "Agenci AI: lista i uruchamianie", "agents", "card:agents"),
    ("tools", "Środowiska: zainstalowane narzędzia", "tools", "card:tools"),
    ("scan", "Odśwież wykrywanie", "tools", "scan"),
    ("alias", "Zarządzaj aliasami", "actions", "panel:aliases"),
    ("sessions", "Aktywne sesje i procesy", "actions", "panel:sessions"),
    ("new", "Nowy terminal w bieżącym katalogu", "actions", "new"),
    ("powershell", "Nowa sesja PowerShell", "actions", "new-powershell"),
    ("explorer", "Otwórz katalog w Eksploratorze", "projects", "reveal-cwd"),
    ("plugins", "Pluginy", "actions", "panel:plugins"),
    ("doctor", "Diagnostyka CMDK", "actions", "panel:doctor"),
    ("system", "Informacje o systemie", "actions", "panel:system"),
    ("settings", "Ustawienia", "settings", "panel:settings"),
    ("swieta", "Tryb świąteczny: włącz albo wyłącz", "settings", "festive"),
    ("commands", "Polecenia: cała historia", "commands", "card:commands"),
    ("config", "Konfiguracja", "settings", "panel:settings"),
    ("exit", "Zamknij CMDK", "actions", "quit"),
    ("copy", "Kopiuj bieżący katalog", "projects", "copy-cwd"),
    ("karuzela", "Wróć do karuzeli", "terminal", "home"),
    ("paleta", "Pokaż wszystkie polecenia palety", "terminal", "fill:/"),
];

#[derive(Deserialize, Clone, Debug)]
pub struct Dir {
    pub path: String,
    pub hint: String,
}

#[derive(Default)]
pub struct Sources {
    /// (id, nazwa, zainstalowany)
    pub agents: Vec<(String, String, bool)>,
    /// (nazwa, polecenie)
    pub aliases: Vec<(String, String)>,
    /// (nazwa, opis, polecenie)
    pub plugins: Vec<(String, String, String)>,
}

pub enum Request<'a> {
    Commands(&'a str),
    /// Wybór katalogu dla `/cd` (agent = None) albo dla agenta.
    Directory { agent: Option<&'a str>, query: &'a str },
}

/// `/cod` → lista poleceń, `/cd pri` → wybór katalogu.
pub fn parse<'a>(input: &'a str, sources: &Sources) -> Request<'a> {
    let body = input.strip_prefix('/').unwrap_or(input);
    if let Some((name, query)) = body.split_once(' ') {
        if name == "cd" {
            return Request::Directory { agent: None, query: query.trim_start() };
        }
        if sources.agents.iter().any(|(id, _, _)| id == name) {
            return Request::Directory { agent: Some(name), query: query.trim_start() };
        }
    }
    Request::Commands(body)
}

/// Najpierw dopasowania od początku nazwy, potem dopasowania w opisie (od dwóch znaków).
pub fn commands(query: &str, src: &Sources) -> Palette {
    let q = query.trim().to_lowercase();
    let mut all: Vec<Item> = BUILTIN
        .iter()
        .map(|&(name, detail, section, action)| Item {
            label: format!("/{name}"),
            detail: detail.into(),
            section,
            complete: format!("/{name}{}", if action == "arg" { " " } else { "" }),
            action: match action.split_once(':') {
                _ if action == "arg" => json!({ "type": "fill", "text": format!("/{name} ") }),
                Some(("fill", text)) => json!({ "type": "fill", "text": text }),
                Some((kind, value)) => json!({ "type": kind, "value": value }),
                None => json!({ "type": action }),
            },
        })
        .collect();
    // Agenci zaraz po /clear: kolejność jak w specyfikacji palety.
    let agents = src.agents.iter().map(|(id, name, ok)| Item {
        label: format!("/{id}"),
        detail: if *ok { format!("Uruchom {name}") } else { format!("{name}: nie znaleziono w systemie") },
        section: "agents",
        complete: format!("/{id} "),
        action: json!({ "type": "fill", "text": format!("/{id} ") }),
    });
    all.splice(2..2, agents);
    all.extend(src.aliases.iter().map(|(n, c)| Item {
        label: format!("/{n}"),
        detail: format!("Alias: {c}"),
        section: "commands",
        complete: format!("/{n}"),
        action: json!({ "type": "run", "command": c }),
    }));
    all.extend(src.plugins.iter().map(|(n, d, c)| Item {
        label: format!("/{n}"),
        detail: format!("{d} (plugin)"),
        section: "commands",
        complete: format!("/{n}"),
        action: json!({ "type": "run", "command": c }),
    }));

    // Brakujący agenci są na końcu, żeby nie wypychali działających poleceń.
    let missing = |i: &Item| src.agents.iter().any(|(id, _, ok)| !ok && i.label[1..] == *id);
    all.sort_by_key(missing);

    let by_name = |i: &Item| i.label[1..].to_lowercase().starts_with(&q);
    let mut items: Vec<Item> = all.iter().filter(|i| by_name(i)).cloned().collect();
    if items.is_empty() && q.chars().count() >= 2 {
        items = all.into_iter().filter(|i| i.label[1..].contains(&q) || i.detail.to_lowercase().contains(&q)).collect();
    }
    Palette { title: "Paleta poleceń".into(), empty: format!("Nie ma polecenia „/{q}”."), items }
}

/// `recent` – znane katalogi, `children` – podkatalogi pasujące do wpisywanej ścieżki,
/// `browse_from` – katalog, od którego zaczyna się przeglądanie dysku.
pub fn directories(agent: Option<(&str, &str)>, query: &str, recent: Vec<Dir>, children: Vec<Dir>, browse_from: &str) -> Palette {
    let (prefix, title) = match agent {
        Some((id, name)) => (format!("/{id} "), format!("{name}: wybierz projekt")),
        None => ("/cd ".to_owned(), "Zmień katalog".to_owned()),
    };
    let act = |path: &str| match agent {
        Some((id, _)) => json!({ "type": "agent", "id": id, "path": path }),
        None => json!({ "type": "cd", "path": path }),
    };
    let item = |d: Dir, section| Item {
        complete: format!("{prefix}{}\\", d.path.trim_end_matches('\\')),
        action: act(&d.path),
        label: d.path,
        detail: d.hint,
        section,
    };
    let mut items: Vec<Item> = children.into_iter().map(|d| item(d, "tools")).collect();
    for d in recent {
        if !items.iter().any(|i| i.label.eq_ignore_ascii_case(&d.path)) {
            items.push(item(d, "projects"));
        }
    }
    if query.is_empty() {
        let start = format!("{prefix}{}\\", browse_from.trim_end_matches('\\'));
        items.push(Item {
            label: "Przeglądaj foldery…".into(),
            detail: format!("Zacznij od {browse_from}"),
            section: "actions",
            complete: start.clone(),
            action: json!({ "type": "fill", "text": start }),
        });
    }
    Palette { title, items, empty: "Brak pasującego katalogu. Wpisz pełną ścieżkę, np. D:\\Projects.".into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src() -> Sources {
        Sources {
            agents: vec![("codex".into(), "Codex CLI".into(), true), ("claude".into(), "Claude Code".into(), true)],
            aliases: vec![("gs".into(), "git status".into())],
            plugins: vec![],
        }
    }
    fn labels(q: &str) -> Vec<String> {
        commands(q, &src()).items.into_iter().map(|i| i.label).collect()
    }

    #[test]
    fn spec_examples() {
        assert_eq!(labels("c"), ["/cd", "/clear", "/codex", "/claude", "/commands", "/config", "/copy"]);
        assert_eq!(labels("co"), ["/codex", "/commands", "/config", "/copy"]);
        assert_eq!(labels("gs"), ["/gs"]);
        assert!(labels("").len() > 15);
    }

    #[test]
    fn falls_back_to_description() {
        assert_eq!(labels("diagnost"), ["/doctor"]);
        assert_eq!(labels("środowiska"), ["/tools"]);
        assert_eq!(labels("paleta"), ["/paleta"]);
        assert!(labels("xyz").is_empty());
    }

    #[test]
    fn arguments() {
        assert!(matches!(parse("/cd pri", &src()), Request::Directory { agent: None, query: "pri" }));
        assert!(matches!(parse("/codex ", &src()), Request::Directory { agent: Some("codex"), query: "" }));
        assert!(matches!(parse("/co", &src()), Request::Commands("co")));
        let p = directories(None, "", vec![Dir { path: r"D:\Projects\Privoty".into(), hint: String::new() }], vec![], r"C:\x");
        assert_eq!(p.items[0].action["path"], r"D:\Projects\Privoty");
        assert_eq!(p.items.last().unwrap().label, "Przeglądaj foldery…");
    }
}
