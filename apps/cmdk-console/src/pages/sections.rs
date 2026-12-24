//! Listy z karuzeli.
use super::{time, Data, Query};
use crate::app::Act;
use crate::page::{span, Button, Row, Tone};
use crate::scene::icons;
use crate::theme::Section;
use anyhow::Result;
use cmdk_core::Engine;
use serde_json::{json, Value};

fn b(label: impl Into<String>, act: Act) -> Button {
    Button { label: label.into(), act }
}
fn i(k: &str, v: impl Into<String>) -> (String, String) {
    (k.into(), v.into())
}
fn t<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn call(m: &'static str, p: Value, note: &str) -> Act {
    Act::Call(m, p, note.into())
}
fn base(path: &str) -> &str {
    path.trim_end_matches('\\').rsplit('\\').next().unwrap_or(path)
}

pub fn build(e: &Engine, s: Section, q: &Query) -> Result<Data> {
    match s {
        Section::Terminal => terminal(e, q),
        Section::Commands => commands(e, q),
        Section::Projects => projects(e, q),
        Section::Agents => agents(e, q),
        Section::Tools => tools(e, q),
        Section::Actions => super::panels::actions(e, q),
        Section::Settings => super::panels::settings(e, q),
    }
}

fn terminal(e: &Engine, q: &Query) -> Result<Data> {
    let boot = e.call("app.bootstrap", json!({}))?;
    let mut rows = vec![];
    if let Some(saved) = boot["recovery"].as_array().filter(|r| !r.is_empty()) {
        let mut info: Vec<_> = saved.iter().map(|s| i("Sesja", format!("{}{}", t(s, "cwd"), s["running"].as_str().map_or(String::new(), |r| format!("   działało: {r}"))))).collect();
        info.push(i("Uwaga", "Wrócą katalogi i powłoki. Przerwane polecenia nie uruchomią się same."));
        rows.push(Row {
            id: "recovery".into(),
            main: vec![span(format!("Przywróć sesje sprzed awarii ({})", saved.len()), Tone::Warn).bold()],
            info,
            buttons: vec![b("Przywróć", Act::Do("restore".into())), b("Odrzuć", call("recovery.dismiss", json!({}), "Odrzucono"))],
            enter: Some(Act::Do("restore".into())),
            ..Row::default()
        });
    }
    for (n, s) in boot["sessions"].as_array().into_iter().flatten().enumerate() {
        let id = t(s, "id").to_owned();
        let running = s["running"].as_str();
        let mut info = vec![];
        let mut buttons = vec![b("Przejdź", Act::Session(id.clone()))];
        for p in e.call("session.processes", json!({ "id": id })).ok().iter().flat_map(|v| v.as_array().into_iter().flatten()) {
            info.push(i(if info.is_empty() { "Procesy" } else { "" }, format!("{:<7} {}", p["pid"], t(p, "name"))));
            if p["isShell"] != true {
                buttons.push(b(format!("Zakończ {} ({})", t(p, "name"), p["pid"]), call("session.kill", json!({ "id": id, "pid": p["pid"] }), "Zakończono proces")));
            }
        }
        buttons.push(b("Zamknij sesję", if running.is_some() { Act::Sure(Box::new(Act::Close(id.clone()))) } else { Act::Close(id.clone()) }));
        rows.push(Row {
            id: id.clone(),
            group: Some("Otwarte sesje".into()),
            main: vec![span(format!("{}", n + 1), Tone::Dim), span(base(t(s, "cwd")), Tone::Bright).bold().pad(20), span(t(s, "cwd"), Tone::Dim).tail()],
            meta: vec![running.map_or(span("czeka na polecenie", Tone::Dim), |r| span(format!("działa: {}", crate::screen::fit(r, 30, false)), Tone::Warn)), span(if s["shell"] == "powershell" { "PowerShell" } else { "CMD" }, Tone::Text).pad(10)],
            info,
            buttons,
            enter: Some(Act::Session(id)),
            ..Row::default()
        });
    }
    let new = |id: &str, name: &str, note: &str| Row {
        id: id.into(),
        group: Some("Nowa sesja".into()),
        main: vec![span(name, Tone::Bright).bold().pad(20), span(note, Tone::Dim)],
        enter: Some(Act::Do(id.into())),
        ..Row::default()
    };
    rows.push(new("new-terminal", "CMD", "cmd.exe w bieżącym katalogu"));
    if boot["hasPowershell"] == true {
        rows.push(new("new-powershell", "PowerShell", "w bieżącym katalogu"));
    }
    let needle = q.text.to_lowercase();
    rows.retain(|r| needle.is_empty() || r.main.iter().any(|s| s.text.to_lowercase().contains(&needle)));
    Ok(Data { rows, summary: "Prawdziwy cmd.exe. Każda sesja ma własny katalog i procesy.".into(), empty: "Żadna sesja nie pasuje.".into() })
}

fn commands(e: &Engine, q: &Query) -> Result<Data> {
    let since = match q.flags[2] { 1 => Some(time::midnight()), 2 => Some(time::now() - 7 * 86_400_000), _ => None };
    let filtered = !q.text.is_empty() || q.flags[2..].iter().any(|f| *f != 0);
    let list = e.call("history.query", json!({
        "text": q.text, "since": since, "cwd": if q.flags[3] != 0 { q.cwd.clone() } else { None }, "favorites": q.flags[4] != 0, "failed": q.flags[5] != 0,
    }))?;
    let list = list.as_array().cloned().unwrap_or_default();
    let rows = list.iter().enumerate().map(|(n, h)| {
        let (id, cmd, cwd) = (&h["id"], t(h, "command"), t(h, "cwd"));
        let (ms, code, fav) = (h["durationMs"].as_i64(), h["exitCode"].as_i64(), h["favorite"] == true);
        let at = h["startedAt"].as_i64().unwrap_or(0);
        let run = Act::Open("history.run", json!({ "row": id, "here": true }));
        let mut main = vec![];
        if fav { main.push(span("♥", Tone::Hue)) }
        if h["sensitive"] == true { main.push(span("[sekret]", Tone::Dim)) }
        main.push(span(cmd, Tone::Bright).bold());
        let failed = code.is_some_and(|c| c != 0);
        let mut meta = vec![];
        if failed { meta.push(span(format!("kod {}", code.unwrap()), Tone::Bad)) }
        if let Some(ms) = ms { meta.push(span(time::duration(ms), Tone::Dim)) }
        meta.push(span(time::ago(at), Tone::Dim).pad(14));
        let mut info = vec![
            i("Katalog", cwd),
            i("Czas", ms.map_or("trwa lub przerwane".into(), time::duration)),
            i("Kod wyjścia", code.map_or("brak danych (zwykle polecenie wbudowane)".into(), |c| c.to_string())),
            i("Uruchomiono", format!("{}{}", time::date(at), match h["runs"].as_i64() { Some(r) if r > 1 => format!(", łącznie {r}×"), _ => String::new() })),
        ];
        if h["sensitive"] == true {
            info.push(i("Ochrona", "Zawiera sekret. Pełna treść jest zaszyfrowana kluczem Twojego konta Windows."));
        }
        Row {
            id: format!("{cmd}{}", if h["sensitive"] == true { id.to_string() } else { String::new() }),
            main,
            meta,
            sub: (n == 0 && !filtered).then(|| format!("ostatnie polecenie, w {cwd}")),
            info,
            buttons: vec![
                b("Wykonaj", run.clone()),
                b("Wykonaj w tamtym katalogu", Act::Open("history.run", json!({ "row": id, "here": false }))),
                b(if fav { "Usuń z ulubionych" } else { "Dodaj do ulubionych" }, call("history.favorite", json!({ "row": id, "on": !fav }), "")),
                b("Kopiuj", Act::Reveal(id.as_i64().unwrap_or(0))),
                b("Usuń", call("history.delete", json!({ "row": id }), "Usunięto wpis")),
            ],
            enter: Some(run),
            tip: format!("Enter wykonuje, kliknięcie pokazuje szczegóły.   w {cwd}"),
            peek: true,
            ..Row::default()
        }
    }).collect();
    Ok(Data {
        rows,
        summary: "Enter uruchamia polecenie w bieżącej sesji.".into(),
        empty: if filtered { "Żadne polecenie nie pasuje do filtrów." } else { "Historia jest pusta. Naciśnij Esc i wpisz pierwsze polecenie." }.into(),
    })
}

fn projects(e: &Engine, q: &Query) -> Result<Data> {
    let list = e.call("projects.list", json!({ "query": q.text }))?;
    let list = list.as_array().cloned().unwrap_or_default();
    let rows = list.iter().map(|p| {
        let (path, exists, pinned) = (t(p, "path"), p["exists"] == true, p["pinned"] == true);
        let open = if exists { Act::Open("session.create", json!({ "cwd": path })) } else { Act::Note(format!("Katalog nie istnieje: {path}")) };
        let mut kind = vec![if p["isGit"] == true { "repozytorium Git" } else { "folder" }.to_owned()];
        kind.extend(p["stack"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_owned)));
        let mut meta = vec![];
        if let Some(s) = p["stack"].as_array().and_then(|s| s.first()).and_then(|s| s.as_str()) { meta.push(span(s, Tone::Text)) }
        if let Some(br) = p["branch"].as_str() { meta.push(span(format!("({br})"), Tone::Hue).pad(10)) }
        meta.push(span(if exists { time::ago(p["lastOpened"].as_i64().unwrap_or(0)) } else { "brak na dysku".into() }, Tone::Dim).pad(14));
        // Ikona mówi, w czym jest projekt; bez rozpoznanego języka: repozytorium albo zwykły folder.
        let art = p["stack"].as_array().into_iter().flatten().filter_map(|s| icons::get(&s.as_str()?.to_lowercase())).next();
        let icon = art.or_else(|| icons::get(if p["isGit"] == true { "repo" } else { "folder" }));
        let tag = match p["branch"].as_str() { _ if !exists => ("brak na dysku".into(), Some(Tone::Bad)), Some(b) => (b.to_owned(), None), None => (time::ago(p["lastOpened"].as_i64().unwrap_or(0)), Some(Tone::Dim)) };
        Row {
            icon,
            tag,
            tip: format!("Otwórz w nowej karcie: {path}"),
            id: path.into(),
            group: Some(if pinned { "Przypięte" } else { "Ostatnie" }.into()),
            main: vec![span(t(p, "name"), Tone::Bright).bold().pad(24), span(path, Tone::Dim).tail()],
            meta,
            dim: !exists,
            info: vec![i("Rodzaj", kind.join(", ")), i("Ostatnio w", t(p, "lastDir")), i("Wejścia", p["visits"].to_string())],
            buttons: vec![
                b("Otwórz w nowej sesji", open.clone()),
                b("Przejdź w bieżącej", Act::Open("session.cd", json!({ "path": path }))),
                b(if pinned { "Odepnij" } else { "Przypnij" }, call("projects.pin", json!({ "path": path, "on": !pinned }), "")),
                b("Kopiuj ścieżkę", Act::Copy(path.into(), "Skopiowano ścieżkę".into())),
                b("Eksplorator", call("shell.reveal", json!({ "path": path }), "")),
                b("Usuń z listy", call("projects.remove", json!({ "path": path }), "Usunięto z listy. Folder na dysku został.")),
            ],
            enter: Some(open),
            ..Row::default()
        }
    }).collect();
    Ok(Data {
        rows,
        summary: "Lista zapełnia się sama, gdy wchodzisz do katalogów. F2 dodaje katalog z dysku.".into(),
        empty: if q.text.is_empty() { "Jeszcze pusto. F2 otwiera drzewo dysków. Możesz też wejść w CMD do katalogu projektu, a pojawi się tutaj." } else { "Nie ma takiego folderu na liście." }.into(),
    })
}

fn agents(e: &Engine, q: &Query) -> Result<Data> {
    let list = e.call("agents.list", json!({}))?;
    let mut list = list.as_array().cloned().unwrap_or_default();
    let has = |a: &Value| a["kind"] == "CLOUD" || !a["report"]["executable"].is_null();
    list.sort_by_key(|a| !has(a));
    let needle = q.text.to_lowercase();
    let rows = list.iter().filter(|a| t(a, "name").to_lowercase().contains(&needle)).map(|a| {
        let (id, name, ready, cloud) = (t(a, "id"), t(a, "name"), has(a), a["kind"] == "CLOUD");
        let r = &a["report"];
        let hint = t(a, "installHint");
        let copy = Act::Copy(hint.into(), "Skopiowano polecenie instalacji".into());
        let start = if cloud { Act::Open("agents.launch", json!({ "id": id })) } else if ready { Act::Palette(format!("/{id} ")) } else { copy.clone() };
        let info = if cloud {
            vec![i("Działanie", "Pracuje na serwerze dostawcy, na repozytorium podłączonym na jego stronie. Lokalnego folderu nie da się tam przekazać.")]
        } else if ready {
            let mut v = vec![i("Plik", t(r, "executable")), i("PATH", if r["inPath"] == true { "dostępny" } else { "poza PATH, uruchamiany pełną ścieżką" })];
            if let Some(n) = r["note"].as_str() { v.push(i("Uwaga", n)) }
            v
        } else {
            vec![i("Instalacja", hint)]
        };
        let mut buttons = vec![b(if cloud { "Otwórz w przeglądarce" } else if ready { "Wybierz projekt" } else { "Kopiuj polecenie instalacji" }, start.clone())];
        if ready && !cloud {
            if let Some(cwd) = &q.cwd {
                buttons.push(b(format!("Uruchom w {}", base(cwd)), Act::Open("agents.launch", json!({ "id": id, "path": cwd }))));
            }
        }
        let mut meta = vec![];
        if ready && !cloud {
            if let Some(v) = r["version"].as_str() { meta.push(span(v, Tone::Text)) }
            meta.push(status(t(r, "status")));
        }
        let version = r["version"].as_str().map(str::to_owned);
        Row {
            icon: icons::get(id),
            tag: if cloud { ("w chmurze".into(), Some(Tone::Dim)) } else if ready { (version.unwrap_or("gotowy".into()), Some(Tone::Good)) } else { ("brak".into(), Some(Tone::Dim)) },
            tip: if cloud { "Otwórz w przeglądarce".into() } else if ready { format!("{name}: wybierz projekt i uruchom") } else { format!("Nie znaleziono. Skopiuj polecenie instalacji: {hint}") },
            id: id.into(),
            group: Some(if ready { "Gotowe do uruchomienia" } else { "Nie znaleziono w systemie" }.into()),
            main: vec![span(name, Tone::Bright).bold().pad(20), span(match t(a, "kind") { "CLI" => "w terminalu", "APP" => "aplikacja", _ => "chmura" }, Tone::Dim)],
            meta,
            dim: !ready,
            info,
            buttons,
            enter: Some(start),
            ..Row::default()
        }
    }).collect();
    Ok(Data { rows, summary: "Wybierz agenta, potem projekt. Uruchomi się od razu we właściwym katalogu.".into(), empty: "Nie ma takiego agenta.".into() })
}

/// Status ma też własny znak, więc nie zależy od rozróżniania kolorów.
fn status(s: &str) -> crate::page::Span {
    let (mark, tone) = match s {
        "VERIFIED" => ("√", Tone::Good),
        "FOUND" => ("○", Tone::Text),
        "OUTDATED" => ("▲", Tone::Warn),
        "BROKEN" => ("×", Tone::Bad),
        "CONFLICT" => ("≠", Tone::Warn),
        _ => ("–", Tone::Dim),
    };
    span(format!("{mark} {}", s.replace('_', " ")), tone).pad(15)
}

fn tools(e: &Engine, q: &Query) -> Result<Data> {
    let all = e.call("tools.list", json!({}))?;
    let all = all.as_array().cloned().unwrap_or_default();
    let off = |r: &Value| r["status"] == "NOT_AVAILABLE";
    let issue = |r: &Value| matches!(t(r, "status"), "CONFLICT" | "BROKEN" | "OUTDATED");
    let (found, issues) = (all.iter().filter(|r| !off(r)).count(), all.iter().filter(|r| issue(r)).count());
    let needle = q.text.to_lowercase();
    let rows = all.iter()
        .filter(|r| if needle.is_empty() { !off(r) || q.flags[2] != 0 } else { format!("{} {}", t(r, "name"), t(r, "category")).to_lowercase().contains(&needle) })
        .filter(|r| q.flags[3] == 0 || issue(r))
        .map(|r| {
            let (exe, launch, hint) = (t(r, "executable"), t(r, "launch"), t(r, "installHint"));
            let copy_hint = Act::Copy(hint.into(), "Skopiowano polecenie instalacji".into());
            let command = if r["inPath"] == true { launch.to_owned() } else { format!("\"{exe}\" {}", launch.split_once(' ').map_or("", |x| x.1)).trim().to_owned() };
            let start = match (off(r), hint.is_empty()) {
                (true, true) => Act::Note(format!("{} nie jest zainstalowane.", t(r, "name"))),
                (true, false) => copy_hint.clone(),
                _ => Act::Open("session.run", json!({ "command": command })),
            };
            let (mut info, mut buttons) = (vec![], vec![]);
            if off(r) {
                info.push(i("Instalacja", if hint.is_empty() { "brak podpowiedzi dla tego narzędzia" } else { hint }));
                if !hint.is_empty() { buttons.push(b("Kopiuj polecenie instalacji", copy_hint)) }
            } else {
                info.push(i("Plik", exe));
                info.push(i("PATH", if r["inPath"] == true { "dostępne" } else { "poza PATH: zadziała tylko z pełną ścieżką" }));
                if let Some(n) = r["note"].as_str() { info.push(i("Uwaga", n)) }
                let installs = r["installs"].as_array().cloned().unwrap_or_default();
                if installs.len() > 1 {
                    for (n, x) in installs.iter().enumerate() {
                        let source = match t(x, "source") { "PATH" => "PATH", "REGISTRY" => "rejestr", _ => "typowa lokalizacja" };
                        info.push(i(if n == 0 { "Instalacje" } else { "" }, format!("{}  {}  ({source}){}", x["version"].as_str().unwrap_or("?"), t(x, "path"), x["problem"].as_str().map_or(String::new(), |p| format!(" {p}")))));
                    }
                }
                buttons.extend([b(format!("Uruchom: {launch}"), start.clone()), b("Sprawdź plik", Act::Inspect(exe.into())), b("Kopiuj ścieżkę", Act::Copy(exe.into(), "Skopiowano ścieżkę".into()))]);
            }
            let (state, version) = (t(r, "status"), r["version"].as_str().unwrap_or(""));
            Row {
                icon: icons::get(t(r, "id")),
                tag: match state {
                    "BROKEN" => ("nie działa".into(), Some(Tone::Bad)),
                    "CONFLICT" => (format!("≠ {version}"), Some(Tone::Warn)),
                    "OUTDATED" => (format!("▲ {version}"), Some(Tone::Warn)),
                    _ => (version.into(), Some(Tone::Good)),
                },
                tip: format!("{}{}", exe, r["note"].as_str().map_or(String::new(), |n| format!("   {n}"))),
                peek: true,
                id: t(r, "id").into(),
                group: Some(t(r, "category").into()),
                main: vec![span(t(r, "name"), Tone::Bright).bold().pad(20), span(r["version"].as_str().unwrap_or(""), Tone::Text)],
                meta: vec![status(t(r, "status"))],
                dim: off(r),
                info,
                buttons,
                enter: Some(start),
                ..Row::default()
            }
        }).collect();
    Ok(Data {
        rows,
        summary: if all.is_empty() { "Trwa pierwsze wykrywanie…".into() } else { format!("Znaleziono {found} z {}{}", all.len(), if issues > 0 { format!(", do sprawdzenia: {issues}") } else { String::new() }) },
        empty: if all.is_empty() { "Pierwsze wykrywanie trwa kilka sekund. Wyniki pojawią się tutaj." } else { "Nic nie pasuje." }.into(),
    })
}
