//! Metody dostępne dla interfejsu.
use crate::{lock, Engine, Settings};
use anyhow::{bail, Context, Result};
use cmdk_agents::{Kind, AGENTS};
use cmdk_command_palette::{self as palette, Dir, Request, Sources};
use cmdk_database::params;
use cmdk_discovery::{catalog::TOOLS, Status};
use cmdk_projects::browse;
use cmdk_terminal::Shell;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct P {
    id: String,
    session: Option<String>,
    path: Option<String>,
    cwd: Option<String>,
    shell: Option<Shell>,
    cols: u16,
    rows: u16,
    data: String,
    command: String,
    run: Option<String>,
    bytes: usize,
    row: i64,
    on: bool,
    here: bool,
    query: String,
    limit: Option<u32>,
    pid: u32,
    name: String,
    digest: String,
    url: String,
    paths: Vec<PathBuf>,
}

impl P {
    fn size(&self) -> (u16, u16) {
        if self.cols == 0 || self.rows == 0 { (120, 30) } else { (self.cols, self.rows) }
    }
    fn path(&self) -> Result<PathBuf> {
        self.path.as_ref().filter(|p| !p.is_empty()).map(PathBuf::from).context("Brak ścieżki.")
    }
}

impl Engine {
    pub fn call(&self, method: &str, params_json: Value) -> Result<Value> {
        // Filtr historii i ustawienia mają własne typy, reszta metod korzysta ze wspólnego `P`.
        if method == "history.query" {
            return Ok(json!(self.history.query(&serde_json::from_value(params_json)?)?));
        }
        if method == "settings.set" {
            let s = serde_json::from_value::<Settings>(params_json).context("Nieprawidłowe ustawienia")?.normalized();
            self.db.set("settings", &s)?;
            *lock(&self.settings) = s.clone();
            return Ok(json!(s));
        }
        let p: P = if params_json.is_null() { P::default() } else { serde_json::from_value(params_json)? };
        let ok = || Ok(Value::Null);
        match method {
            "app.bootstrap" => Ok(json!({
                "version": env!("CARGO_PKG_VERSION"),
                "dataDir": self.data_dir,
                "settings": *lock(&self.settings),
                "sessions": self.session_list(),
                "recovery": *lock(&self.recovery),
                "scanning": self.scanning.load(std::sync::atomic::Ordering::Relaxed),
                "windowsBuild": cmdk_diagnostics::windows_version().2,
                "hasPowershell": Shell::PowerShell.executable().is_some(),
            })),

            // Sesje
            "session.create" => {
                let cwd = p.cwd.as_ref().map(PathBuf::from);
                Ok(json!(self.open_session(p.shell, cwd.as_deref(), p.size(), p.run.clone())?))
            }
            "session.list" => Ok(json!(self.session_list())),
            "session.write" => self.session(&p.id)?.write(&p.data).and_then(|_| ok()),
            "session.ack" => {
                self.session(&p.id)?.ack(p.bytes);
                ok()
            }
            "session.resize" => {
                self.session(&p.id)?.resize(p.cols, p.rows);
                ok()
            }
            "session.snapshot" => {
                let (seq, data) = self.session(&p.id)?.snapshot();
                Ok(json!({ "seq": seq, "data": data }))
            }
            "session.close" => self.close_session(&p.id).and_then(|_| ok()),
            "session.cd" => {
                let dir = self.normalize(&p.path()?, p.session.as_deref());
                if !dir.is_dir() {
                    bail!("Katalog nie istnieje: {}", dir.display());
                }
                let current = p.session.as_deref().and_then(|id| self.session(id).ok());
                match current.filter(|s| s.is_ready()) {
                    Some(s) => {
                        s.run(&s.shell.cd_command(&dir)?)?;
                        Ok(json!({ "id": s.id, "opened": false }))
                    }
                    None => {
                        let i = self.open_session(None, Some(&dir), p.size(), None)?;
                        Ok(json!({ "id": i.id, "opened": true }))
                    }
                }
            }
            "session.run" => self.run_in(p.session.as_deref(), &p.command.replace("$*", ""), p.size()),
            "session.processes" => Ok(json!(self.session(&p.id)?.processes())),
            "session.kill" => self.session(&p.id)?.kill_process(p.pid).and_then(|_| ok()),

            // Historia
            "history.run" => {
                let (command, cwd) = self.history.reveal(p.row)?;
                if p.here {
                    return self.run_in(p.session.as_deref(), &command, p.size());
                }
                let i = self.open_session(None, Some(Path::new(&cwd)), p.size(), Some(command))?;
                Ok(json!({ "id": i.id, "opened": true }))
            }
            "history.reveal" => Ok(json!(self.history.reveal(p.row)?.0)),
            "history.favorite" => self.history.favorite(p.row, p.on).and_then(|_| ok()),
            "history.delete" => self.history.delete(p.row).and_then(|_| ok()),
            "history.clear" => Ok(json!(self.history.clear()?)),

            // Projekty
            "projects.list" => Ok(json!(self.projects.list(&p.query, p.limit.unwrap_or(100))?)),
            "projects.add" => self.projects.add(&self.normalize(&p.path()?, p.session.as_deref())).and_then(|_| ok()),
            "projects.paths" => Ok(json!(self.projects.paths()?)),
            "projects.addMany" => {
                let (added, failed) = self.projects.add_many(&p.paths);
                Ok(json!({ "added": added, "failed": failed }))
            }
            // Przeglądanie dysków
            "folders.roots" => Ok(json!({ "drives": browse::drives(), "places": browse::places() })),
            "folders.space" => Ok(json!(browse::space(&p.path()?)?)),
            "folders.list" => Ok(json!(browse::children(&p.path()?, p.on)?)),
            "folders.survey" => Ok(json!(browse::survey(std::time::Duration::from_secs(5)))),
            "projects.pin" => self.projects.pin(&p.path()?.to_string_lossy(), p.on).and_then(|_| ok()),
            "projects.remove" => self.projects.remove(&p.path()?.to_string_lossy()).and_then(|_| ok()),

            // Narzędzia i agenci
            "tools.list" => {
                let cache = lock(&self.tools);
                Ok(json!(TOOLS.iter().filter_map(|t| cache.get(t.id)).collect::<Vec<_>>()))
            }
            "tools.scan" => Ok(json!(self.scan())),
            "tools.inspect" => {
                let path = p.path()?;
                let known = lock(&self.tools).values().any(|r| r.installs.iter().any(|i| i.path == path));
                if !known {
                    bail!("Tego pliku nie ma wśród wykrytych narzędzi.");
                }
                Ok(json!(cmdk_security::verify::inspect(&path)?))
            }
            "agents.list" => {
                let cache = lock(&self.tools);
                let list = AGENTS.iter().map(|a| {
                    json!({
                        "id": a.spec.id, "name": a.spec.name, "kind": a.kind, "url": a.url,
                        "installHint": a.spec.install_hint, "report": cache.get(a.spec.id),
                    })
                });
                Ok(json!(list.collect::<Vec<_>>()))
            }
            "agents.launch" => self.launch_agent(&p),

            // Paleta
            "palette.query" => self.palette(&p),

            // Aliasy
            "aliases.list" => {
                Ok(json!(self.aliases()?.into_iter().map(|(name, command)| json!({ "name": name, "command": command })).collect::<Vec<_>>()))
            }
            "aliases.set" => {
                let (name, command) = (p.name.trim(), p.command.trim());
                if !cmdk_plugin_api::valid_name(name) {
                    bail!("Nazwa aliasu może zawierać litery bez polskich znaków, cyfry, „-” i „_” (do 32 znaków).");
                }
                if command.is_empty() || command.contains(['\r', '\n']) {
                    bail!("Podaj polecenie w jednym wierszu.");
                }
                self.db.with(|c| c.execute("INSERT OR REPLACE INTO aliases(name,command) VALUES(?1,?2)", params![name, command]))?;
                self.write_doskey().and_then(|_| ok())
            }
            "aliases.delete" => {
                self.db.with(|c| c.execute("DELETE FROM aliases WHERE name=?1", [&p.name]))?;
                self.write_doskey().and_then(|_| ok())
            }

            // Pluginy
            "plugins.list" => Ok(json!({ "root": self.plugins.root(), "items": self.plugins.list() })),
            "plugins.enable" => self.plugins.enable(&p.id, &p.digest).and_then(|_| ok()),
            "plugins.disable" => self.plugins.disable(&p.id).and_then(|_| ok()),

            // Odtwarzanie po awarii
            "recovery.restore" => {
                let saved = std::mem::take(&mut *lock(&self.recovery));
                let mut out = vec![];
                for s in saved {
                    let dir = PathBuf::from(&s.cwd);
                    let dir = dir.is_dir().then_some(dir);
                    out.push(self.open_session(Some(s.shell), dir.as_deref(), p.size(), None)?);
                }
                Ok(json!(out))
            }
            "recovery.dismiss" => {
                lock(&self.recovery).clear();
                ok()
            }

            // System
            "settings.get" => Ok(json!(*lock(&self.settings))),
            "doctor.run" => Ok(json!(cmdk_diagnostics::doctor(
                &self.log,
                &self.data_dir,
                self.db.integrity(),
                Shell::Cmd.executable()
            ))),
            "system.info" => Ok(cmdk_diagnostics::system_info()),
            "shell.reveal" => cmdk_launcher::reveal(&p.path()?).and_then(|_| ok()),
            "shell.openUrl" => cmdk_launcher::open_url(&p.url).and_then(|_| ok()),
            _ => bail!("Nieznana metoda: {method}"),
        }
    }

    fn session_list(&self) -> Vec<cmdk_terminal::SessionInfo> {
        lock(&self.sessions).iter().map(|s| s.info()).collect()
    }

    /// Ścieżka względna liczy się od katalogu sesji; `/` zamieniamy na `\`.
    fn normalize(&self, path: &Path, session: Option<&str>) -> PathBuf {
        let text = path.to_string_lossy().replace('/', "\\");
        let base = session.and_then(|id| self.session(id).ok()).map(|s| s.cwd()).unwrap_or_default();
        let mut out = PathBuf::new();
        for c in base.join(text.trim()).components() {
            match c {
                std::path::Component::ParentDir => {
                    out.pop();
                }
                std::path::Component::CurDir => {}
                c => out.push(c),
            }
        }
        out
    }

    fn launch_agent(&self, p: &P) -> Result<Value> {
        let agent = cmdk_agents::find(&p.id).context("Nieznany agent.")?;
        if let Some(url) = agent.url {
            cmdk_launcher::open_url(url)?;
            return Ok(json!({ "external": true }));
        }
        let report = lock(&self.tools).get(agent.spec.id).cloned();
        let exe = match report {
            Some(r) if r.status == Status::Broken => {
                bail!("{} jest zainstalowany, ale nie działa. {}", agent.spec.name, r.note.unwrap_or_default())
            }
            Some(r) => r.executable.map(|e| (e, r.in_path)),
            None => None,
        };
        let (exe, in_path) =
            exe.with_context(|| format!("Nie znaleziono: {}. Instalacja: {}", agent.spec.name, agent.spec.install_hint))?;
        let dir = self.normalize(&p.path()?, p.session.as_deref());
        if !dir.is_dir() {
            bail!("Katalog nie istnieje: {}", dir.display());
        }
        self.projects.visit(&dir)?;
        if agent.kind == Kind::App {
            cmdk_launcher::open_app(&exe, Some(&dir))?;
            return Ok(json!({ "external": true }));
        }
        let command = if in_path { agent.spec.launch.to_owned() } else { format!("\"{}\"", exe.display()) };
        let info = self.open_session(Some(Shell::Cmd), Some(&dir), p.size(), Some(command))?;
        Ok(json!({ "id": info.id, "opened": true }))
    }

    fn palette(&self, p: &P) -> Result<Value> {
        let cache = lock(&self.tools).clone();
        let installed = |id: &str| cache.get(id).is_some_and(|r| !matches!(r.status, Status::NotAvailable | Status::Broken));
        let sources = Sources {
            agents: AGENTS
                .iter()
                .filter(|a| a.kind != Kind::Cloud)
                .map(|a| (a.spec.id.to_owned(), a.spec.name.to_owned(), installed(a.spec.id)))
                .collect(),
            aliases: self.aliases()?,
            plugins: self.plugins.commands().into_iter().map(|c| (c.name, c.description, c.run)).collect(),
        };
        let result = match palette::parse(&p.query, &sources) {
            Request::Commands(q) => palette::commands(q, &sources),
            Request::Directory { agent, query } => {
                let name = agent.and_then(|id| sources.agents.iter().find(|a| a.0 == id)).map(|a| (a.0.as_str(), a.1.as_str()));
                let cwd = self.normalize(Path::new("."), p.session.as_deref());
                let recent = self
                    .projects
                    .list(query, 12)?
                    .into_iter()
                    .filter(|x| x.exists)
                    .map(|x| {
                        let mut hint = x.stack.join(", ");
                        if let Some(b) = x.branch {
                            hint = if hint.is_empty() { b } else { format!("{hint} · {b}") };
                        }
                        Dir { path: x.path, hint }
                    })
                    .collect();
                palette::directories(name, query, recent, self.subdirs(query, p.session.as_deref()), &cwd.to_string_lossy())
            }
        };
        Ok(json!(result))
    }

    /// Podkatalogi pasujące do wpisywanej ścieżki, z samym katalogiem na początku.
    fn subdirs(&self, query: &str, session: Option<&str>) -> Vec<Dir> {
        let q = query.replace('/', "\\");
        if !q.contains(['\\', ':', '.']) {
            return vec![];
        }
        let (parent, prefix) = q.rsplit_once('\\').map(|(a, b)| (format!("{a}\\"), b.to_lowercase())).unwrap_or((q.clone(), String::new()));
        let dir = self.normalize(Path::new(&parent), session);
        let Ok(rd) = std::fs::read_dir(&dir) else { return vec![] };
        let mut names: Vec<String> = rd
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() || t.is_symlink()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.to_lowercase().starts_with(&prefix) && (!n.starts_with(['.', '$']) || prefix.starts_with(['.', '$'])))
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        let mut out = vec![];
        if prefix.is_empty() {
            out.push(Dir { path: dir.to_string_lossy().into_owned(), hint: "ten katalog".into() });
        }
        out.extend(names.into_iter().take(60).map(|n| Dir { path: dir.join(n).to_string_lossy().into_owned(), hint: String::new() }));
        out
    }
}
