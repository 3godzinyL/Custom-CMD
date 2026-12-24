//! Sesja prawdziwej powłoki na ekranie: emulacja, przewijanie, zaznaczanie i mysz dla programów.
use crate::screen::{Cell, Frame, Rect, BOLD, ITALIC, UNDERLINE};
use crate::theme::{Rgb, ANSI, ground, TEXT};
use crate::tty::{Act, Button, Code, Key, Mouse};
use std::time::{Duration, Instant};
use vt100::{Color, MouseProtocolEncoding, MouseProtocolMode, Screen};

/// Odpowiedzi na pytania programów o terminal. ConPTY czeka na nie przy starcie sesji.
#[derive(Default)]
struct Replies(Vec<String>);

impl vt100::Callbacks for Replies {
    fn unhandled_csi(&mut self, s: &mut Screen, i1: Option<u8>, _: Option<u8>, params: &[&[u16]], c: char) {
        let first = params.first().and_then(|p| p.first()).copied().unwrap_or(0);
        match (i1, c, first) {
            (None, 'c', 0) => self.0.push("\x1b[?61;6;7;22;23;24;28;32;42c".into()),
            (None, 'n', 5) => self.0.push("\x1b[0n".into()),
            (None, 'n', 6) => {
                let (y, x) = s.cursor_position();
                self.0.push(format!("\x1b[{};{}R", y + 1, x + 1));
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State { Starting, Prompt, Running, Exited }

pub struct Term {
    pub id: String,
    pub shell: String,
    pub cwd: String,
    pub state: State,
    pub born: Instant,
    vt: vt100::Parser<Replies>,
    touched: bool,
    last_key: Instant,
    /// Ile wierszy jest nad widocznym ekranem.
    pub history: usize,
    /// Tekst wpisany od promptu; `None`, gdy wiersz edytowano klawiszami, których skutku nie znamy.
    line: Option<String>,
    /// Zaznaczenie: początek i koniec jako (wiersz, kolumna) widocznego ekranu.
    select: Option<((i32, i32), (i32, i32))>,
}

fn color(c: Color, default: Rgb) -> Rgb {
    match c {
        Color::Default => default,
        Color::Rgb(r, g, b) => Rgb(r, g, b),
        Color::Idx(i @ 0..=15) => ANSI[i as usize],
        Color::Idx(i @ 16..=231) => {
            let i = i - 16;
            let v = |n: u8| if n == 0 { 0 } else { 55 + 40 * n };
            Rgb(v(i / 36), v(i / 6 % 6), v(i % 6))
        }
        Color::Idx(i) => { let v = 8 + 10 * (i - 232); Rgb(v, v, v) }
    }
}

impl Term {
    pub fn new(id: &str, size: (i32, i32)) -> Self {
        let vt = vt100::Parser::new_with_callbacks(size.1.max(4) as u16, size.0.max(20) as u16, 10_000, Replies::default());
        Self { id: id.into(), shell: "cmd".into(), cwd: String::new(), state: State::Starting, born: Instant::now(), vt, touched: false, last_key: Instant::now(), history: 0, line: Some(String::new()), select: None }
    }

    /// Ostatni człon ścieżki: tyle wystarcza na zakładkę.
    pub fn label(&self) -> String {
        let t = self.cwd.trim_end_matches('\\');
        match t.rsplit('\\').next() { Some(n) if !n.is_empty() => n.to_owned(), _ => self.shell.clone() }
    }

    /// Przetwarza wyjście i zwraca odpowiedzi do odesłania programowi.
    pub fn feed(&mut self, data: &str) -> Vec<String> {
        self.vt.process(data.as_bytes());
        let at = self.vt.screen().scrollback();
        if at == 0 {
            self.select = None;
        }
        // Biblioteka przycina położenie do długości historii, więc skok na koniec ją mierzy.
        let s = self.vt.screen_mut();
        s.set_scrollback(usize::MAX);
        self.history = s.scrollback();
        s.set_scrollback(at);
        std::mem::take(&mut self.vt.callbacks_mut().0)
    }

    pub fn set_state(&mut self, s: State, cwd: &str) {
        self.state = s;
        if !cwd.is_empty() {
            self.cwd = cwd.into();
        }
        if s == State::Prompt {
            self.touched = false;
            self.line = Some(String::new());
        }
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        self.vt.screen_mut().set_size(h.clamp(4, 500) as u16, w.clamp(20, 1000) as u16);
        self.select = None;
    }

    pub fn app_cursor(&self) -> bool {
        self.vt.screen().application_cursor()
    }
    pub fn bracketed_paste(&self) -> bool {
        self.vt.screen().bracketed_paste()
    }

    /// Klawisz idzie do powłoki: wracamy na koniec wyjścia.
    pub fn typed(&mut self) {
        self.touched = true;
        self.last_key = Instant::now();
        self.select = None;
        self.vt.screen_mut().set_scrollback(0);
    }

    /// Śledzi wpisywany wiersz bez czekania na echo powłoki.
    pub fn track(&mut self, k: &Key) {
        self.line = match (self.line.take(), k.code, k.typed()) {
            (Some(mut l), _, Some(c)) => { l.push(c); Some(l) }
            (Some(mut l), Code::Back, _) if !k.ctrl && !k.alt => { l.pop(); Some(l) }
            (_, Code::Esc | Code::Enter, _) => Some(String::new()),
            _ => None,
        };
    }
    pub fn line_lost(&mut self) {
        self.line = None;
    }
    /// Wpisany wiersz, jeśli powłoka czeka na polecenie.
    pub fn line(&self) -> Option<&str> {
        self.line.as_deref().filter(|_| self.state == State::Prompt)
    }

    /// Ukośnik i Esc mają specjalne znaczenie tylko w pustym wierszu; w środku polecenia to zwykłe klawisze.
    pub fn at_empty_prompt(&self) -> bool {
        if self.state != State::Prompt || self.vt.screen().scrollback() > 0 {
            return false;
        }
        if !self.touched {
            return true;
        }
        if self.last_key.elapsed() < Duration::from_millis(120) {
            return false; // echo ostatniego klawisza mogło jeszcze nie wrócić
        }
        let s = self.vt.screen();
        let (y, x) = s.cursor_position();
        let line: String = s.contents_between(y, 0, y, s.size().1);
        let line = line.trim_end();
        line.ends_with('>') && x as usize >= line.chars().count()
    }

    pub fn scroll(&mut self, by: i32) {
        let s = self.vt.screen_mut();
        let now = s.scrollback() as i32;
        s.set_scrollback((now + by).max(0) as usize);
        self.select = None;
    }
    /// Pierwszy widoczny wiersz licząc od początku historii.
    pub fn scroll_to(&mut self, at: f32) {
        let up = self.history as i32 - at.round() as i32;
        self.scroll(up - self.scrolled() as i32);
    }
    /// Kółko w górę nie ma już czego przewinąć i nie należy do żadnego programu.
    pub fn at_top(&self) -> bool {
        let s = self.vt.screen();
        !s.alternate_screen() && s.mouse_protocol_mode() == MouseProtocolMode::None && s.scrollback() >= self.history
    }
    pub fn alternate(&self) -> bool {
        self.vt.screen().alternate_screen()
    }
    pub fn scrolled(&self) -> usize {
        self.vt.screen().scrollback()
    }

    /// Pierwszy wiersz sesji widoczny w obszarze o danej wysokości: w wąskim pasku trzymamy się kursora.
    fn first(&self, rows: i32) -> i32 {
        let s = self.vt.screen();
        let (total, cur) = (s.size().0 as i32, s.cursor_position().0 as i32);
        (cur + 1 - rows).clamp(0, (total - rows).max(0))
    }

    pub fn draw(&self, f: &mut Frame, area: Rect, focus: bool) {
        f.fill(area, ground());
        let s = self.vt.screen();
        let first = self.first(area.h);
        for y in 0..area.h {
            for x in 0..area.w {
                let Some(c) = s.cell((first + y) as u16, x as u16) else { break };
                let (mut fg, mut bg) = (color(c.fgcolor(), TEXT), color(c.bgcolor(), ground()));
                if c.inverse() { std::mem::swap(&mut fg, &mut bg) }
                if c.dim() { fg = fg.mix(bg, 0.45) }
                if self.selected(first + y, x) { (fg, bg) = (ground(), Rgb(214, 214, 214)) }
                let mut chars = c.contents().chars();
                let ch = if c.is_wide_continuation() { '\0' } else { chars.next().filter(|c| !c.is_control()).unwrap_or(' ') };
                let style = if c.bold() { BOLD } else { 0 } | if c.underline() { UNDERLINE } else { 0 } | if c.italic() { ITALIC } else { 0 };
                if let Some(t) = f.at(area.x + x, area.y + y) {
                    *t = Cell { ch, mark: chars.next().unwrap_or('\0'), fg, bg, style };
                }
            }
        }
        let (y, x) = s.cursor_position();
        let y = y as i32 - first;
        if focus && !s.hide_cursor() && s.scrollback() == 0 && y < area.h && self.state != State::Exited {
            f.cursor = Some((area.x + (x as i32).min(area.w - 1), area.y + y));
        }
    }

    fn selected(&self, y: i32, x: i32) -> bool {
        self.select.is_some_and(|(a, b)| {
            let (a, b) = if a <= b { (a, b) } else { (b, a) };
            a != b && (y, x) >= a && (y, x) <= b
        })
    }

    /// Zaznaczony tekst; samo zaznaczenie znika.
    pub fn take_selection(&mut self) -> Option<String> {
        let (a, b) = self.select.take()?;
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let t = self.vt.screen().contents_between(a.0 as u16, a.1 as u16, b.0 as u16, b.1 as u16 + 1);
        let t = t.lines().map(str::trim_end).collect::<Vec<_>>().join("\r\n");
        (a != b && !t.is_empty()).then_some(t)
    }
    pub fn has_selection(&self) -> bool {
        self.select.is_some_and(|(a, b)| a != b)
    }

    /// Program z włączoną obsługą myszy dostaje zdarzenie; z Shiftem mysz zostaje u nas.
    pub fn mouse(&mut self, m: Mouse, area: Rect) -> Option<String> {
        let first = self.first(area.h);
        let (x, y) = ((m.x - area.x).clamp(0, area.w - 1), (m.y - area.y).clamp(0, area.h - 1) + first);
        let s = self.vt.screen();
        let mode = s.mouse_protocol_mode();
        if mode != MouseProtocolMode::None && !m.shift && s.scrollback() == 0 {
            let base = match m.button { Button::Left => 0, Button::Middle => 1, Button::Right => 2, Button::None => 3 };
            let any = mode == MouseProtocolMode::AnyMotion;
            let code = match m.act {
                Act::Down => base,
                Act::Up if mode != MouseProtocolMode::Press => base,
                Act::Drag if any || mode == MouseProtocolMode::ButtonMotion => base + 32,
                Act::Move if any => 35,
                Act::Wheel(n) => if n > 0 { 64 } else { 65 },
                _ => return None,
            };
            return Some(if s.mouse_protocol_encoding() == MouseProtocolEncoding::Sgr {
                format!("\x1b[<{code};{};{}{}", x + 1, y + 1, if m.act == Act::Up { 'm' } else { 'M' })
            } else {
                let c = |v: i32| char::from_u32(32 + v.min(223) as u32).unwrap_or(' ');
                format!("\x1b[M{}{}{}", c(if m.act == Act::Up { 3 } else { code }), c(x + 1), c(y + 1))
            });
        }
        match m.act {
            // Program pełnoekranowy bez myszy (np. less): kółko zamieniamy na strzałki.
            Act::Wheel(n) if s.alternate_screen() => return Some(if n > 0 { "\x1b[A" } else { "\x1b[B" }.repeat(3 * n.unsigned_abs() as usize)),
            Act::Wheel(n) => self.scroll(n * 3),
            Act::Down if m.button == Button::Left => self.select = Some(((y, x), (y, x))),
            Act::Drag if m.button == Button::Left => {
                if let Some(s) = &mut self.select { s.1 = (y, x) }
            }
            _ => {}
        }
        None
    }

    #[cfg(test)]
    pub fn text(&self) -> String {
        self.vt.screen().contents()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slash_is_special_only_on_an_empty_line() {
        let mut t = Term::new("s1", (40, 10));
        t.feed("C:\\Projekty>");
        t.set_state(State::Prompt, "C:\\Projekty");
        assert!(t.at_empty_prompt());
        t.typed();
        t.feed("dir ");
        t.last_key -= Duration::from_secs(1);
        assert!(!t.at_empty_prompt());
        t.feed("\x1b[4D\x1b[K");
        assert!(t.at_empty_prompt());
        t.set_state(State::Running, "");
        assert!(!t.at_empty_prompt());
        assert_eq!(t.label(), "Projekty");
    }

    #[test]
    fn typed_line_is_known_without_echo() {
        let mut t = Term::new("s1", (40, 10));
        t.set_state(State::Prompt, "C:\\");
        for c in "palety".chars() { t.track(&Key::plain(Code::Char(c))) }
        t.track(&Key::plain(Code::Back));
        t.track(&Key::plain(Code::Char('a')));
        assert_eq!(t.line(), Some("paleta"));
        t.track(&Key::plain(Code::Left));
        assert_eq!(t.line(), None);
    }

    #[test]
    fn history_length_is_measured() {
        let mut t = Term::new("s1", (40, 10));
        for i in 0..30 { t.feed(&format!("{i}\r\n")); }
        assert_eq!((t.history, t.scrolled()), (21, 0));
        t.scroll_to(0.0);
        assert!(t.at_top() && t.text().starts_with("0\n"));
    }

    #[test]
    fn terminal_queries_are_answered() {
        let mut t = Term::new("s1", (40, 10));
        assert_eq!(t.feed("ab\x1b[6n"), ["\x1b[1;3R"]);
        assert_eq!(t.feed("\x1b[c").len(), 1);
        assert_eq!(t.text(), "ab");
    }

    #[test]
    fn selection_copies_visible_text() {
        let mut t = Term::new("s1", (40, 10));
        t.feed("Zażółć gęślą\r\njaźń");
        let area = Rect::new(0, 1, 40, 10);
        let m = |x, y, act| Mouse { x, y, act, button: Button::Left, shift: false };
        t.mouse(m(7, 1, Act::Down), area);
        t.mouse(m(3, 2, Act::Drag), area);
        assert_eq!(t.take_selection().unwrap(), "gęślą\r\njaźń");
        assert!(!t.has_selection());
    }
}
