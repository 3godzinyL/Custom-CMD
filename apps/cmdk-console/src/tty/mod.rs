//! Wejście i wyjście konsoli. `console` to właściwa droga (API konsoli Windows),
//! `vt` czyta i pisze sekwencje przez potoki; używają jej testy i podgląd w przeglądarce.
pub mod clipboard;
pub mod console;
pub mod vt;

use std::sync::mpsc::Sender;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Code { Char(char), Enter, Esc, Tab, Back, Up, Down, Left, Right, Home, End, PgUp, PgDn, Ins, Del, F(u8) }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Key { pub code: Code, pub ctrl: bool, pub alt: bool, pub shift: bool }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act { Down, Up, Move, Drag, Wheel(i32) }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button { None, Left, Right, Middle }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Mouse { pub x: i32, pub y: i32, pub act: Act, pub button: Button, pub shift: bool }

#[derive(Clone, PartialEq, Debug)]
pub enum Input { Key(Key), Mouse(Mouse), Paste(String), Resize(i32, i32), Focus(bool), Closed }

pub enum Tty { Console(console::Console), Vt(vt::Vt) }

impl Tty {
    pub fn size(&self) -> (i32, i32) {
        match self { Tty::Console(c) => c.size(), Tty::Vt(v) => v.size }
    }
    /// Zdarzenie zmiany rozmiaru bywa pomijane przez starszą konsolę, więc pętla główna pyta o rozmiar przed klatką.
    pub fn resized(&self, from: (i32, i32)) -> Option<(i32, i32)> {
        match self { Tty::Console(c) => Some(c.size()).filter(|s| *s != from), Tty::Vt(_) => None }
    }
    pub fn write(&self, s: &str) {
        match self { Tty::Console(c) => c.write(s), Tty::Vt(v) => v.write(s) }
    }
    pub fn listen(&self, tx: Sender<crate::app::Msg>) {
        match self { Tty::Console(c) => c.listen(tx), Tty::Vt(v) => v.listen(tx) }
    }
    pub fn copy(&self, s: &str) -> bool {
        match self { Tty::Console(_) => clipboard::set(s), Tty::Vt(v) => { v.copy(s); true } }
    }
    pub fn paste(&self) -> Option<String> {
        match self { Tty::Console(_) => clipboard::get(), Tty::Vt(_) => None }
    }
    /// Ćwiartki bloków są w Cascadia (Windows Terminal), ale nie w Consolas, domyślnej w starszej konsoli.
    pub fn quadrants(&self) -> bool {
        matches!(self, Tty::Vt(_)) || std::env::var_os("WT_SESSION").is_some() || console::in_windows_terminal()
    }
}

impl Key {
    pub fn plain(code: Code) -> Self {
        Self { code, ctrl: false, alt: false, shift: false }
    }
    pub fn is(&self, code: Code) -> bool {
        self.code == code && !self.ctrl && !self.alt
    }
    /// Znak do wpisania, o ile to nie skrót.
    pub fn typed(&self) -> Option<char> {
        match self.code { Code::Char(c) if !self.ctrl && !self.alt => Some(c), _ => None }
    }

    /// Zapis taki jak w ustawieniach: `Alt+T`, `Ctrl+Shift+F5`.
    pub fn chord(&self) -> String {
        let name = match self.code {
            Code::Char(' ') => "Space".into(),
            Code::Char(c) => c.to_uppercase().to_string(),
            Code::F(n) => format!("F{n}"),
            c => format!("{c:?}"),
        };
        let shown_shift = self.shift && !matches!(self.code, Code::Char(c) if !c.is_alphabetic());
        format!("{}{}{}{name}", if self.ctrl { "Ctrl+" } else { "" }, if self.alt { "Alt+" } else { "" }, if shown_shift { "Shift+" } else { "" })
    }

    /// Ciąg, którego oczekuje program działający w sesji.
    pub fn encode(&self, app_cursor: bool) -> String {
        let m = 1 + self.shift as u8 + 2 * self.alt as u8 + 4 * self.ctrl as u8;
        let csi = |c: char| match m {
            1 if app_cursor && c.is_ascii_uppercase() => format!("\x1bO{c}"),
            1 => format!("\x1b[{c}"),
            _ => format!("\x1b[1;{m}{c}"),
        };
        let tilde = |n: u8| if m == 1 { format!("\x1b[{n}~") } else { format!("\x1b[{n};{m}~") };
        let esc = |s: &str| if self.alt { format!("\x1b{s}") } else { s.to_owned() };
        match self.code {
            Code::Char(c) if self.ctrl => match c.to_ascii_lowercase() {
                l @ 'a'..='z' => esc(&char::from(l as u8 & 0x1f).to_string()),
                ' ' | '@' | '2' => esc("\0"),
                '[' => esc("\x1b"),
                '\\' => esc("\x1c"),
                ']' => esc("\x1d"),
                '^' | '6' => esc("\x1e"),
                '_' | '-' => esc("\x1f"),
                _ => esc(&c.to_string()),
            },
            Code::Char(c) => esc(&c.to_string()),
            Code::Enter => esc("\r"),
            Code::Esc => "\x1b".into(),
            Code::Tab if self.shift => "\x1b[Z".into(),
            Code::Tab => "\t".into(),
            Code::Back if self.ctrl => "\x08".into(),
            Code::Back => esc("\x7f"),
            Code::Up => csi('A'),
            Code::Down => csi('B'),
            Code::Right => csi('C'),
            Code::Left => csi('D'),
            Code::Home => csi('H'),
            Code::End => csi('F'),
            Code::Ins => tilde(2),
            Code::Del => tilde(3),
            Code::PgUp => tilde(5),
            Code::PgDn => tilde(6),
            Code::F(n @ 1..=4) => {
                let c = b"PQRS"[n as usize - 1] as char;
                if m == 1 { format!("\x1bO{c}") } else { format!("\x1b[1;{m}{c}") }
            }
            Code::F(n) => tilde([15, 17, 18, 19, 20, 21, 23, 24][(n as usize - 5).min(7)]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_reach_programs_in_standard_form() {
        let k = |code, ctrl, alt, shift| Key { code, ctrl, alt, shift }.encode(false);
        assert_eq!(k(Code::Char('c'), true, false, false), "\x03");
        assert_eq!(k(Code::Up, false, false, false), "\x1b[A");
        assert_eq!(k(Code::Left, true, false, false), "\x1b[1;5D");
        assert_eq!(k(Code::F(7), false, false, false), "\x1b[18~");
        assert_eq!(k(Code::Char('ż'), false, false, false), "ż");
        assert_eq!(Key::plain(Code::Up).encode(true), "\x1bOA");
    }

    #[test]
    fn chords_are_readable() {
        assert_eq!(Key { code: Code::Char('t'), ctrl: false, alt: true, shift: false }.chord(), "Alt+T");
        assert_eq!(Key { code: Code::F(5), ctrl: true, alt: false, shift: true }.chord(), "Ctrl+Shift+F5");
    }
}
