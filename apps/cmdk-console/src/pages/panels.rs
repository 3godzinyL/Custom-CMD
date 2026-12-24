//! Szybkie akcje i ekrany, do których zagląda się rzadziej.
use super::{time, Data, Kind, Query};
use crate::app::{Act, Ask};
use crate::page::{span, Button, Row, Tone};
use crate::scene::icons;
use anyhow::Result;
use cmdk_core::Engine;
use serde_json::{json, Value};

pub const ACTIONS: [(&str, &str, &str); 11] = [
    ("new-terminal", "Nowy terminal", "Otwiera się w bieżącym katalogu."),
    ("new-powershell", "Nowa sesja PowerShell", "PowerShell 7, a jeśli go nie ma, wersja systemowa."),
    ("open-project", "Otwórz projekt", "Lista ostatnich folderów."),
    ("add-project", "Dodaj katalog", "Drzewo dysków i folderów. Wybrane trafiają do Projektów."),
    ("search-history", "Szukaj w historii", "Wszystkie polecenia z filtrami."),
    ("scan", "Skanuj środowiska", "Ponowne wykrycie narzędzi i agentów w tle."),
    ("aliases", "Aliasy", "Krótkie nazwy dla długich poleceń."),
    ("plugins", "Pluginy", "Dodatkowe polecenia z katalogu pluginów."),
    ("settings", "Ustawienia", "Powłoka, animacje, historia, wykrywanie."),
    ("doctor", "Diagnostyka", "Sprawdza ConPTY, bazę, PATH i uprawnienia."),
    ("system", "Informacje o systemie", "Wersja Windows, procesor, pamięć."),
];

fn b(label: &str, act: Act) -> Button {
    Button { label: label.into(), act }
}
fn i(k: &str, v: impl Into<String>) -> (String, String) {
    (k.into(), v.into())
}
fn t<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

pub fn build(e: &Engine, k: Kind, q: &Query) -> Result<Data> {
    let mut d = match k {
        Kind::Aliases => aliases(e)?,
        Kind::Plugins => plugins(e)?,
        Kind::Doctor => doctor(e)?,
        _ => system(e)?,
    };
    let needle = q.text.to_lowercase();
    if !needle.is_empty() {
        d.rows.retain(|r| r.main.iter().any(|s| s.text.to_lowercase().contains(&needle)));
        d.empty = "Nic nie pasuje.".into();
    }
    Ok(d)
}

pub fn actions(e: &Engine, q: &Query) -> Result<Data> {
    let s = e.call("settings.get", json!({}))?;
    let needle = q.text.to_lowercase();
    let rows = ACTIONS.iter().filter(|a| a.1.to_lowercase().contains(&needle)).map(|(id, name, note)| {
        let key = t(&s["shortcuts"], id);
        let mut buttons = vec![b("Uruchom", Act::Do(id.to_string())), b(if key.is_empty() { "Ustaw skrót" } else { "Zmień skrót" }, Act::Record(id.to_string()))];
        if !key.is_empty() { buttons.push(b("Usuń skrót", Act::Shortcut(id.to_string(), String::new()))) }
        Row {
            id: id.to_string(),
            main: vec![span(*name, Tone::Bright).bold().pad(24), span(*note, Tone::Dim)],
            meta: vec![if key.is_empty() { span("bez skrótu", Tone::Dim) } else { span(key, Tone::Hue) }],
            buttons,
            enter: Some(Act::Do(id.to_string())),
            icon: icons::get(id),
            short: match *id { "new-powershell" => "PowerShell", "search-history" => "Szukaj", "scan" => "Skanuj", "system" => "System", _ => "" },
            tag: (key.into(), None),
            tip: note.to_string(),
            ..Row::default()
        }
    }).collect();
    Ok(Data { rows, summary: "Skróty działają wszędzie, także w CMD. Spacja pozwala je zmienić.".into(), empty: "Nie ma takiej akcji.".into() })
}

pub fn settings(e: &Engine, q: &Query) -> Result<Data> {
    let boot = e.call("app.bootstrap", json!({}))?;
    let s = &boot["settings"];
    let row = |id: &str, group: &str, name: &str, note: &str, value: String, tone, enter| Row {
        id: id.into(),
        group: Some(group.into()),
        main: vec![span(name, Tone::Bright).bold().pad(28), span(note, Tone::Dim)],
        tag: (value.clone(), Some(tone)),
        tip: format!("{name}. {note}"),
        short: match id {
            "reduceMotion" => "Mniej animacji",
            "festive" => "Święta",
            "defaultShell" => "Powłoka",
            "utf8" => "UTF-8",
            "memoryLimitMb" => "Limit pamięci",
            "recordHistory" => "Historia",
            "historyLimit" => "Ile wpisów",
            "clear" => "Wyczyść",
            "scanOnStart" => "Skan na start",
            _ => "",
        },
        icon: icons::get(match (id, &enter) {
            ("festive", _) => "tree",
            (_, Act::Set(_, Value::Bool(next))) => if *next { "off" } else { "on" },
            ("defaultShell", _) => if value == "CMD" { "new-terminal" } else { "powershell" },
            ("clear", _) => "trash",
            _ => "slider",
        }),
        meta: vec![span(value, tone)],
        enter: Some(enter),
        ..Row::default()
    };
    let switch = |id: &'static str, group, name, note| {
        let on = s[id] == true;
        row(id, group, name, note, if on { "włączone" } else { "wyłączone" }.into(), if on { Tone::Good } else { Tone::Dim }, Act::Set(id.into(), json!(!on)))
    };
    let number = |id: &'static str, group, name: &'static str, note, zero: &str| {
        let n = s[id].as_i64().unwrap_or(0);
        row(id, group, name, note, if n == 0 && !zero.is_empty() { zero.into() } else { n.to_string() }, Tone::Hue, Act::Ask(Ask::Number(id, name), n.to_string()))
    };
    let ps = s["defaultShell"] == "powershell";
    let shell = if !ps && boot["hasPowershell"] != true { Act::Note("Nie znaleziono PowerShella.".into()) } else { Act::Set("defaultShell".into(), json!(if ps { "cmd" } else { "powershell" })) };
    let clear = Act::Sure(Box::new(Act::Call("history.clear", json!({}), "Wyczyszczono historię. Ulubione zostały.".into())));
    let mut wipe = row("clear", "Historia", "Wyczyść historię", "Ulubione zostaną.", String::new(), Tone::Dim, Act::None);
    wipe.enter = Some(Act::Expand);
    wipe.buttons = vec![b("Wyczyść", clear)];
    wipe.peek = true;
    let mut d = Data {
        rows: vec![
            switch("festive", "Wygląd", "Tryb świąteczny", "Śnieg, choinki, lampki i czapki w całej konsoli."),
            switch("reduceMotion", "Wygląd", "Ogranicz animacje", "Karuzela stoi, a ekrany zmieniają się od razu."),
            row("defaultShell", "Terminal", "Domyślna powłoka", "Dla nowych sesji.", if ps { "PowerShell" } else { "CMD" }.into(), Tone::Hue, shell),
            switch("utf8", "Terminal", "Strona kodowa UTF-8", "chcp 65001 w nowych sesjach. Może zmienić stare skrypty .bat."),
            number("memoryLimitMb", "Terminal", "Limit pamięci sesji (MB)", "Powłoka razem z jej procesami.", "bez limitu"),
            switch("recordHistory", "Historia", "Zapisuj polecenia", ""),
            number("historyLimit", "Historia", "Ile wpisów trzymać", "", ""),
            wipe,
            switch("scanOnStart", "Wykrywanie", "Skanuj przy starcie", "W tle, niczego nie blokuje."),
            switch("monitor", "Wykrywanie", "Śledź zmiany", "Co 20 s sprawdza PATH i nowe instalacje."),
        ],
        summary: format!("CMDK {}. Dane: {}", t(&boot, "version"), t(&boot, "dataDir")),
        empty: "Nic nie pasuje.".into(),
    };
    let needle = q.text.to_lowercase();
    d.rows.retain(|r| r.main.iter().any(|s| s.text.to_lowercase().contains(&needle)));
    Ok(d)
}

fn aliases(e: &Engine) -> Result<Data> {
    let list = e.call("aliases.list", json!({}))?;
    let mut rows = vec![Row {
        id: "+".into(),
        main: vec![span("+ Dodaj alias", Tone::Hue).bold()],
        enter: Some(Act::Ask(Ask::Alias, String::new())),
        ..Row::default()
    }];
    rows.extend(list.as_array().into_iter().flatten().map(|a| {
        let (name, command) = (t(a, "name"), t(a, "command"));
        Row {
            id: name.into(),
            main: vec![span(name, Tone::Bright).bold().pad(16), span(command, Tone::Text)],
            buttons: vec![
                b("Uruchom", Act::Open("session.run", json!({ "command": command }))),
                b("Zmień", Act::Ask(Ask::Alias, format!("{name} = {command}"))),
                b("Usuń", Act::Call("aliases.delete", json!({ "name": name }), format!("Usunięto alias {name}"))),
            ],
            enter: Some(Act::Expand),
            ..Row::default()
        }
    }));
    Ok(Data { rows, summary: "W palecie jako /nazwa, a w nowych sesjach CMD także bez ukośnika.".into(), ..Data::default() })
}

fn plugins(e: &Engine) -> Result<Data> {
    let r = e.call("plugins.list", json!({}))?;
    let root = t(&r, "root");
    let mut rows: Vec<Row> = r["items"].as_array().into_iter().flatten().map(|x| {
        let m = &x["manifest"];
        let (state, tone) = match t(x, "state") {
            "ENABLED" => ("włączony", Tone::Good),
            "MODIFIED" => ("zmieniony od włączenia", Tone::Warn),
            "INVALID" => ("nieprawidłowy", Tone::Bad),
            _ => ("wyłączony", Tone::Dim),
        };
        let mut info = vec![];
        if let Some(e) = x["error"].as_str() { info.push(i("Błąd", e)) }
        for (n, c) in m["commands"].as_array().into_iter().flatten().enumerate() {
            info.push(i(if n == 0 { "Uruchamia" } else { "" }, format!("/{:<10} {}", t(c, "name"), t(c, "run"))));
        }
        let p = json!({ "id": m["id"], "digest": x["digest"] });
        let buttons = match t(x, "state") {
            _ if m.is_null() => vec![],
            "ENABLED" => vec![b("Wyłącz", Act::Call("plugins.disable", p, "Wyłączono plugin".into()))],
            "MODIFIED" => vec![b("Zatwierdź zmiany", Act::Call("plugins.enable", p, "Zatwierdzono plugin".into()))],
            _ => vec![b("Włącz", Act::Call("plugins.enable", p, "Włączono plugin".into()))],
        };
        Row {
            id: t(x, "dir").into(),
            main: vec![span(m["name"].as_str().unwrap_or(t(x, "dir").rsplit('\\').next().unwrap_or("")), Tone::Bright).bold().pad(20), span(t(m, "description"), Tone::Dim)],
            meta: vec![span(t(m, "version"), Tone::Text), span(state, tone)],
            info,
            buttons,
            enter: Some(Act::Expand),
            ..Row::default()
        }
    }).collect();
    rows.push(Row {
        id: "+".into(),
        main: vec![span("Otwórz katalog pluginów", Tone::Hue), span(root, Tone::Dim).tail()],
        enter: Some(Act::Call("shell.reveal", json!({ "path": root }), String::new())),
        ..Row::default()
    });
    Ok(Data { rows, summary: "Zanim włączysz plugin, zobacz, co uruchamia. Po zmianie plików CMDK zapyta ponownie.".into(), ..Data::default() })
}

fn doctor(e: &Engine) -> Result<Data> {
    let list = e.call("doctor.run", json!({}))?;
    let list = list.as_array().cloned().unwrap_or_default();
    let report = list.iter().map(|c| format!("[{}] {}: {}", t(c, "level"), t(c, "name"), t(c, "detail"))).collect::<Vec<_>>().join("\r\n");
    let bad = list.iter().filter(|c| c["level"] != "ok").count();
    let rows = list.iter().map(|c| {
        let (mark, tone) = match t(c, "level") { "ok" => ("√", Tone::Good), "warn" => ("▲", Tone::Warn), _ => ("×", Tone::Bad) };
        Row {
            id: t(c, "name").into(),
            main: vec![span(mark, tone), span(t(c, "name"), Tone::Bright).bold().pad(20), span(t(c, "detail"), Tone::Text)],
            info: vec![i("Wynik", t(c, "detail"))],
            enter: Some(Act::Copy(report.clone(), "Skopiowano cały raport".into())),
            ..Row::default()
        }
    }).collect();
    Ok(Data { rows, summary: if bad == 0 { "Wszystko w porządku.".into() } else { format!("Do sprawdzenia: {bad}") }, ..Data::default() })
}

fn system(e: &Engine) -> Result<Data> {
    let s = e.call("system.info", json!({}))?;
    let text = |k: &str| match &s[k] { Value::String(x) => x.clone(), Value::Null => String::new(), v => v.to_string() };
    let mem = |k: &str| time::bytes(s[k].as_f64().unwrap_or(0.0));
    let list = [
        ("System", format!("{} {}", text("product"), text("release")).trim().to_owned()), ("Wersja", text("version")), ("Architektura", text("arch")), ("Procesor", text("cpu")),
        ("Wątki", text("threads")), ("Pamięć", format!("{}, wolne {}", mem("memoryTotal"), mem("memoryFree"))), ("Komputer", text("computer")), ("Użytkownik", text("user")),
    ];
    let rows = list.into_iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| Row {
        id: k.into(),
        main: vec![span(k, Tone::Dim).pad(16), span(v.clone(), Tone::Bright)],
        enter: Some(Act::Copy(v, format!("Skopiowano: {k}"))),
        ..Row::default()
    }).collect();
    Ok(Data { rows, summary: "Dane zostają na tym komputerze.".into(), ..Data::default() })
}
