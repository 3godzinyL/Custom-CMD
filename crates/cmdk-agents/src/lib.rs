//! Agenci AI: narzędzia terminalowe, aplikacje i usługi chmurowe.
#![cfg(windows)]
use cmdk_discovery::{scan, Probe::*, Report, Spec};
use serde::Serialize;

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "UPPERCASE")]
pub enum Kind {
    /// Działa w terminalu, w katalogu projektu.
    Cli,
    /// Okno, któremu przekazujemy ścieżkę projektu.
    App,
    /// Działa na serwerze dostawcy. Lokalnego folderu nie da się mu przekazać.
    Cloud,
}

pub struct Agent {
    pub kind: Kind,
    pub spec: Spec,
    pub url: Option<&'static str>,
}

const V: &[&str] = &["--version"];
const fn cli(spec: Spec) -> Agent {
    Agent { kind: Kind::Cli, spec, url: None }
}
const fn app(spec: Spec) -> Agent {
    Agent { kind: Kind::App, spec, url: None }
}

pub const AGENTS: &[Agent] = &[
    cli(Spec::new("codex", "Codex CLI", "AI", &["codex"], Run(V)).hint("npm i -g @openai/codex")),
    cli(Spec::new("claude", "Claude Code", "AI", &["claude"], Run(V))
        .known(&[r"%USERPROFILE%\.local\bin\claude.exe"]).hint("npm i -g @anthropic-ai/claude-code")),
    cli(Spec::new("gemini", "Gemini CLI", "AI", &["gemini"], Run(V)).hint("npm i -g @google/gemini-cli")),
    cli(Spec::new("agy", "Antigravity CLI", "AI", &["agy"], Run(V))
        .known(&[r"%LOCALAPPDATA%\agy\bin\agy.exe"]).hint("antigravity.google/download")),
    cli(Spec::new("opencode", "OpenCode", "AI", &["opencode"], Run(V)).hint("npm i -g opencode-ai")),
    cli(Spec::new("aider", "Aider", "AI", &["aider"], Run(V))
        .known(&[r"%USERPROFILE%\.local\bin\aider.exe"]).hint("uv tool install aider-chat")),
    app(Spec::new("cursor", "Cursor", "AI", &["Cursor"], FileInfo)
        .known(&[r"%LOCALAPPDATA%\Programs\cursor\Cursor.exe", r"%ProgramFiles%\cursor\Cursor.exe"])
        .uninstall("Cursor").hint("winget install Anysphere.Cursor")),
    app(Spec::new("antigravity", "Antigravity IDE", "AI", &["Antigravity IDE"], FileInfo)
        .known(&[
            r"%LOCALAPPDATA%\Programs\Antigravity IDE\Antigravity IDE.exe",
            r"%LOCALAPPDATA%\Programs\Antigravity\Antigravity.exe",
            r"%ProgramFiles%\Google\Antigravity\Antigravity*.exe",
        ])
        .hint("antigravity.google/download")),
    app(Spec::new("vscode", "VS Code", "AI", &["Code"], FileInfo)
        .known(&[r"%LOCALAPPDATA%\Programs\Microsoft VS Code\Code.exe", r"%ProgramFiles%\Microsoft VS Code\Code.exe"])
        .hint("winget install Microsoft.VisualStudioCode")),
    Agent {
        kind: Kind::Cloud,
        spec: Spec::new("codex-cloud", "Codex Cloud", "AI", &["codex-cloud"], FileInfo),
        url: Some("https://chatgpt.com/codex"),
    },
];

pub fn find(id: &str) -> Option<&'static Agent> {
    AGENTS.iter().find(|a| a.spec.id == id)
}

pub fn scan_installed(on_report: impl Fn(Report) + Sync) {
    let specs: Vec<Spec> = AGENTS.iter().filter(|a| a.kind != Kind::Cloud).map(|a| a.spec).collect();
    scan(&specs, on_report);
}
