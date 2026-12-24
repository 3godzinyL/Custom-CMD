//! Rozpoznawanie sekretów wpisanych w wierszu poleceń.
use regex_lite::{Captures, Regex};
use std::sync::OnceLock;

const MASK: &str = "••••••";

/// (wzorzec, numer grupy z sekretem)
const RULES: &[(&str, usize)] = &[
    (r"\b(gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|glpat-[A-Za-z0-9_-]{16,}|npm_[A-Za-z0-9]{30,}|sk-[A-Za-z0-9_-]{16,}|AKIA[0-9A-Z]{16}|xox[abprs]-[A-Za-z0-9-]{10,}|eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]+)", 1),
    (r#"(?i)\s--?(?:password|passwd|pwd|token|secret|api[-_]?key|access[-_]?key|auth[-_]?token)(?:=|\s+)("[^"]*"|[^\s"&|]+)"#, 1),
    (r#"(?i)\b[A-Z0-9_]*(?:PASSWORD|PASSWD|TOKEN|SECRET|API_?KEY)[A-Z0-9_]*\s?=\s?("[^"]*"|[^\s"&|]+)"#, 1),
    (r"://[^/\s:@]+:([^@\s/]+)@", 1),
    (r#"(?i)\bbearer\s+([^\s"']+)"#, 1),
    (r#"(?i)^curl\b.*\s-u\s+"?[^\s:"]+:([^\s"]+)"#, 1),
];

fn rules() -> &'static [(Regex, usize)] {
    static R: OnceLock<Vec<(Regex, usize)>> = OnceLock::new();
    R.get_or_init(|| RULES.iter().map(|(p, g)| (Regex::new(p).expect("stały wzorzec"), *g)).collect())
}

/// Zwraca wersję z zamaskowanymi sekretami albo `None`, gdy niczego nie znaleziono.
pub fn mask(command: &str) -> Option<String> {
    let mut text = command.to_owned();
    let mut found = false;
    for (re, group) in rules() {
        text = re
            .replace_all(&text, |c: &Captures| {
                let all = c.get(0).unwrap();
                match c.get(*group) {
                    // `%ZMIENNA%` to odwołanie, nie sekret; powtórne maskowanie też pomijamy.
                    Some(s) if !s.as_str().starts_with('%') && s.as_str() != MASK => {
                        found = true;
                        let (a, b) = (s.start() - all.start(), s.end() - all.start());
                        format!("{}{MASK}{}", &all.as_str()[..a], &all.as_str()[b..])
                    }
                    _ => all.as_str().to_owned(),
                }
            })
            .into_owned();
    }
    found.then_some(text)
}

#[cfg(test)]
mod tests {
    use super::mask;

    #[test]
    fn masks_secrets() {
        for (cmd, secret) in [
            ("mysql --password=tajne123 -u root", "tajne123"),
            ("set GITHUB_TOKEN=abcdef", "abcdef"),
            (r#"curl -H "Authorization: Bearer abc.def" https://x"#, "abc.def"),
            ("git clone https://jan:haslo@example.com/r.git", "haslo"),
            ("gh auth login --with-token ghp_abcdefghijklmnopqrstuvwxyz", "ghp_abc"),
            ("curl -u jan:haslo https://x", "haslo"),
        ] {
            let m = mask(cmd).unwrap_or_else(|| panic!("nie wykryto: {cmd}"));
            assert!(!m.contains(secret), "{m}");
        }
    }

    #[test]
    fn leaves_ordinary_commands() {
        for cmd in ["npm run dev", "git commit -m \"token parser\"", "cd D:\\tokens", "deploy --token %DEPLOY_TOKEN%", "mkdir -p src"] {
            assert_eq!(mask(cmd), None, "{cmd}");
        }
    }
}
