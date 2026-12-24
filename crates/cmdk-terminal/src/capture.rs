//! Odtwarzanie wpisanego polecenia.
//!
//! Zwykłe pisanie śledzimy znak po znaku, więc wynik jest dokładny niezależnie od tempa.
//! Gdy użytkownik użyje strzałek, Tab lub F7, treść zna już tylko cmd.exe i czytamy ją z ekranu.

#[derive(Default, Debug)]
pub struct Line {
    text: String,
    /// Edycja wykroczyła poza dopisywanie i kasowanie na końcu.
    complex: bool,
}

impl Line {
    pub fn feed(&mut self, data: &str) {
        let mut it = data.chars().peekable();
        while let Some(c) = it.next() {
            match c {
                '\x1b' => match it.peek() {
                    Some('[') => {
                        it.next();
                        let mut body = String::new();
                        for c in it.by_ref() {
                            body.push(c);
                            if ('@'..='~').contains(&c) {
                                break;
                            }
                        }
                        if !is_terminal_reply(&body) {
                            self.complex = true;
                        }
                    }
                    Some(_) => {
                        it.next();
                        self.complex = true;
                    }
                    None => self.reset(), // sam Esc czyści wiersz
                },
                '\x03' => self.reset(),
                '\x08' | '\x7f' => {
                    self.text.pop();
                }
                c if c.is_control() => self.complex = true,
                c => self.text.push(c),
            }
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn mark_complex(&mut self) {
        self.complex = true;
    }

    /// `Some`, gdy znamy treść bez zaglądania na ekran.
    pub fn exact(&self) -> Option<&str> {
        (!self.complex).then_some(self.text.as_str())
    }

    pub fn is_untouched(&self) -> bool {
        !self.complex && self.text.is_empty()
    }
}

/// Automatyczne odpowiedzi xterm.js (tożsamość, pozycja kursora, fokus) to nie klawisze.
fn is_terminal_reply(body: &str) -> bool {
    matches!(body, "I" | "O") || (body.ends_with('c') && body.starts_with(['?', '>'])) || body.ends_with('R') || body == "0n"
}

/// Polecenie z logicznego wiersza ekranu po odcięciu promptu.
pub fn from_screen(line: &str, prompt: Option<&str>, cwd: &str) -> String {
    let fallback = format!("{cwd}>");
    let rest = prompt
        .filter(|p| !p.trim().is_empty())
        .and_then(|p| line.strip_prefix(p.trim_end()))
        .or_else(|| line.strip_prefix(fallback.as_str()))
        .unwrap_or("");
    rest.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(data: &str) -> Line {
        let mut l = Line::default();
        l.feed(data);
        l
    }

    #[test]
    fn plain_typing_is_exact() {
        assert_eq!(line("git statuss\x7f").exact(), Some("git status"));
        assert_eq!(line("echo zażółć").exact(), Some("echo zażółć"));
        assert_eq!(line("abc\x1b").exact(), Some(""));
        assert_eq!(line("abc\x03dir").exact(), Some("dir"));
    }

    #[test]
    fn editing_keys_need_the_screen() {
        assert_eq!(line("\x1b[A").exact(), None);
        assert_eq!(line("cd Pro\t").exact(), None);
        assert_eq!(line("\x1bOA").exact(), None);
    }

    #[test]
    fn terminal_replies_are_ignored() {
        assert_eq!(line("\x1b[?1;2cdir\x1b[I\x1b[12;40R").exact(), Some("dir"));
    }

    #[test]
    fn screen_text() {
        assert_eq!(from_screen(r"C:\a b>npm run dev  ", Some(r"C:\a b>"), r"C:\a b"), "npm run dev");
        assert_eq!(from_screen(r"C:\x>dir", None, r"C:\x"), "dir");
        assert_eq!(from_screen("coś innego", None, r"C:\x"), "");
    }
}
