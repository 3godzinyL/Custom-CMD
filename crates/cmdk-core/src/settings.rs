use cmdk_terminal::Shell;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub default_shell: Shell,
    /// `chcp 65001` na starcie sesji cmd. Domyślnie wyłączone, bo zmienia zachowanie starych skryptów .bat.
    pub utf8: bool,
    pub record_history: bool,
    pub history_limit: u32,
    pub scan_on_start: bool,
    pub monitor: bool,
    /// Limit pamięci procesów jednej sesji w MB; 0 = bez limitu.
    pub memory_limit_mb: u32,
    pub reduce_motion: bool,
    /// Świąteczny wygląd całej konsoli.
    pub festive: bool,
    /// Identyfikator akcji → skrót, np. `new-terminal` → `Ctrl+Shift+T`.
    pub shortcuts: BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        // Lewy Alt, bo Ctrl+Shift+litera i Ctrl+przecinek zabiera dla siebie Windows Terminal.
        let shortcuts = [
            ("new-terminal", "Alt+T"),
            ("new-powershell", "Alt+P"),
            ("open-project", "Alt+O"),
            ("add-project", "Alt+N"),
            ("search-history", "Ctrl+R"),
            ("scan", "Alt+S"),
            ("aliases", "Alt+A"),
            ("plugins", ""),
            ("settings", "Alt+U"),
            ("doctor", "Alt+D"),
            ("system", ""),
        ];
        Self {
            default_shell: Shell::Cmd,
            utf8: false,
            record_history: true,
            history_limit: 20_000,
            scan_on_start: true,
            monitor: true,
            memory_limit_mb: 0,
            reduce_motion: false,
            festive: false,
            shortcuts: shortcuts.map(|(a, b)| (a.to_owned(), b.to_owned())).into(),
        }
    }
}

impl Settings {
    /// Wartości z interfejsu i z bazy przechodzą przez te same granice.
    pub fn normalized(mut self) -> Self {
        self.history_limit = self.history_limit.clamp(100, 500_000);
        if self.memory_limit_mb != 0 {
            self.memory_limit_mb = self.memory_limit_mb.clamp(256, 1 << 20);
        }
        for (k, v) in Settings::default_shortcuts() {
            // Skróty z wersji okienkowej nie dotarłyby do programu konsolowego.
            self.shortcuts.retain(|i, old| *i != k || !(old.starts_with("Ctrl+Shift+") || old == "Ctrl+,"));
            self.shortcuts.entry(k).or_insert(v);
        }
        self
    }

    fn default_shortcuts() -> BTreeMap<String, String> {
        Settings::default().shortcuts
    }
}
