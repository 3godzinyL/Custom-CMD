//! Uruchamianie powłok i integracja z ich promptem.
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Shell {
    #[default]
    Cmd,
    PowerShell,
}

/// Prompt emituje niewidoczne znaczniki: koniec polecenia (133;D), katalog (9;9)
/// i początek wprowadzania (133;B). Te same, których używa Windows Terminal.
const CMD_PRE: &str = r"$E]133;D$E\$E]9;9;$P$E\";
const CMD_POST: &str = r"$E]133;B$E\";

/// Bez cudzysłowów podwójnych, bo całość trafia do argumentu `-Command "…"`.
/// PowerShell zna treść polecenia i kod wyjścia, więc podaje je wprost (OSC 7770).
const PS_INIT: &str = concat!(
    "$global:__cmdkLast=0;$global:__cmdkPrompt=$function:prompt;",
    "function global:prompt{",
    "$ok=$?;$lec=$global:LASTEXITCODE;$e=[char]27;$h=Get-History -Count 1;$o='';",
    "if($h -and $h.Id -ne $global:__cmdkLast){$global:__cmdkLast=$h.Id;",
    "$c=if($ok){0}elseif($lec){$lec}else{1};",
    "$b=[Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($h.CommandLine));",
    "$o+=$e+']7770;'+$c+';'+$b+$e+'\\'};",
    "$o+=$e+']133;D'+$e+'\\';",
    "if($PWD.Provider.Name -eq 'FileSystem'){$o+=$e+']9;9;'+$PWD.ProviderPath+$e+'\\'};",
    "$p=& $global:__cmdkPrompt;$global:LASTEXITCODE=$lec;",
    "$o+($p -join '')+$e+']133;B'+$e+'\\'}"
);

pub struct Launch {
    pub cmdline: String,
    pub env: Vec<(String, OsString)>,
}

fn system32() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32")
}

impl Shell {
    pub fn title(self) -> &'static str {
        match self {
            Shell::Cmd => "cmd.exe",
            Shell::PowerShell => "PowerShell",
        }
    }

    pub fn executable(self) -> Option<PathBuf> {
        let candidates = match self {
            // Świadomie nie %ComSpec%: zmienną może podmienić dowolny proces użytkownika.
            Shell::Cmd => vec![system32().join("cmd.exe")],
            Shell::PowerShell => {
                let pf = std::env::var_os("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into());
                vec![
                    Path::new(&pf).join(r"PowerShell\7\pwsh.exe"),
                    system32().join(r"WindowsPowerShell\v1.0\powershell.exe"),
                ]
            }
        };
        candidates.into_iter().find(|p| p.is_file())
    }

    pub fn launch(self, utf8: bool, doskey: Option<&Path>) -> Result<Launch> {
        let exe = self.executable().with_context(|| format!("Nie znaleziono powłoki {}.", self.title()))?;
        let exe = exe.display();
        match self {
            Shell::Cmd => {
                let base = std::env::var("PROMPT").unwrap_or_else(|_| "$P$G".into());
                let mut init = vec![];
                if utf8 {
                    init.push("chcp 65001>nul".to_owned());
                }
                if let Some(f) = doskey.filter(|_| system32().join("doskey.exe").is_file()) {
                    init.push(format!("doskey /macrofile=\"{}\"", f.display()));
                }
                let args = if init.is_empty() { String::new() } else { format!(" /S /K \"{}\"", init.join("&")) };
                // conhost z Wine liczy niewidoczne znaczniki jako kolumny i łamie prompt. Podgląd poza
                // Windows wyłącza je tą zmienną; prompt rozpoznajemy wtedy po kształcie `katalog>`.
                let prompt = match std::env::var_os("CMDK_PLAIN_PROMPT") {
                    Some(_) => base,
                    None => format!("{CMD_PRE}{base}{CMD_POST}"),
                };
                Ok(Launch { cmdline: format!("\"{exe}\"{args}"), env: vec![("PROMPT".into(), prompt.into())] })
            }
            Shell::PowerShell => {
                Ok(Launch { cmdline: format!("\"{exe}\" -NoLogo -NoExit -Command \"{PS_INIT}\""), env: vec![] })
            }
        }
    }

    /// Polecenie zmiany katalogu z poprawnym cytowaniem dla danej powłoki.
    pub fn cd_command(self, dir: &Path) -> Result<String> {
        let d = dir.to_str().context("Ścieżka zawiera nieprawidłowe znaki.")?;
        anyhow::ensure!(!d.contains(['"', '\r', '\n']), "Ścieżka zawiera niedozwolone znaki.");
        Ok(match self {
            Shell::Cmd => {
                // Wewnątrz cudzysłowów cmd nadal rozwija %ZMIENNE% i nie ma na to znaku ucieczki.
                let mut parts = d.split('%').skip(1).step_by(2);
                if d.matches('%').count() >= 2 && parts.any(|v| std::env::var_os(v).is_some()) {
                    anyhow::bail!("cmd.exe rozwinąłby zmienną zapisaną w nazwie katalogu: {d}");
                }
                format!("cd /d \"{d}\"")
            }
            Shell::PowerShell => format!("Set-Location -LiteralPath '{}'", d.replace('\'', "''")),
        })
    }
}
