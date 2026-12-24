//! Bufor klatki i różnicowe wysyłanie na konsolę: rysujemy tylko komórki, które się zmieniły.
use crate::theme::{Rgb, ground, TEXT};
use std::fmt::Write;
use unicode_width::UnicodeWidthChar;

pub const BOLD: u8 = 1;
pub const UNDERLINE: u8 = 2;
pub const ITALIC: u8 = 4;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cell {
    /// `\0` oznacza prawą połowę szerokiego znaku.
    pub ch: char,
    /// Znak łączący (np. akcent w postaci rozłożonej); `\0` = brak.
    pub mark: char,
    pub fg: Rgb,
    pub bg: Rgb,
    pub style: u8,
}

impl Default for Cell {
    fn default() -> Self {
        Self { ch: ' ', mark: '\0', fg: TEXT, bg: ground(), style: 0 }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w: w.max(0), h: h.max(0) }
    }
    pub fn has(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

#[derive(Clone, PartialEq)]
pub struct Frame {
    pub w: i32,
    pub h: i32,
    pub cells: Vec<Cell>,
    pub cursor: Option<(i32, i32)>,
}

pub fn width(s: &str) -> i32 {
    s.chars().map(|c| c.width().unwrap_or(0) as i32).sum()
}

/// Skraca tekst do `max` kolumn. `tail` zostawia koniec, co ma sens przy ścieżkach.
pub fn fit(s: &str, max: i32, tail: bool) -> String {
    if width(s) <= max {
        return s.to_owned();
    }
    let take = |it: &mut dyn Iterator<Item = char>| {
        let mut used = 1;
        let mut out = vec![];
        for c in it {
            used += c.width().unwrap_or(0) as i32;
            if used > max { break }
            out.push(c);
        }
        out
    };
    if max < 1 {
        return String::new();
    }
    if tail {
        let mut v = take(&mut s.chars().rev());
        v.push('…');
        v.into_iter().rev().collect()
    } else {
        let mut v = take(&mut s.chars());
        v.push('…');
        v.into_iter().collect()
    }
}

/// Łamie tekst na wiersze, dzieląc na spacjach, a zbyt długie słowa w dowolnym miejscu.
pub fn wrap(s: &str, max: i32) -> Vec<String> {
    let max = max.max(4);
    let mut out = vec![];
    for para in s.lines() {
        let mut line = String::new();
        for word in para.split_inclusive(' ') {
            if width(&line) + width(word.trim_end()) > max && !line.is_empty() {
                out.push(std::mem::take(&mut line).trim_end().to_owned());
            }
            for c in word.chars() {
                if width(&line) + c.width().unwrap_or(0) as i32 > max {
                    if c == ' ' { continue }
                    out.push(std::mem::take(&mut line));
                }
                line.push(c);
            }
        }
        out.push(line.trim_end().to_owned());
    }
    out
}

impl Frame {
    pub fn new(w: i32, h: i32) -> Self {
        Self { w, h, cells: vec![Cell::default(); (w * h) as usize], cursor: None }
    }

    pub fn clear(&mut self) {
        self.cells.fill(Cell::default());
        self.cursor = None;
    }

    pub fn at(&mut self, x: i32, y: i32) -> Option<&mut Cell> {
        (x >= 0 && y >= 0 && x < self.w && y < self.h).then(|| &mut self.cells[(y * self.w + x) as usize])
    }

    pub fn fill(&mut self, r: Rect, bg: Rgb) {
        for y in r.y..r.y + r.h {
            for x in r.x..r.x + r.w {
                if let Some(c) = self.at(x, y) {
                    *c = Cell { bg, ..Cell::default() };
                }
            }
        }
    }

    /// Pisze na istniejącym tle i zwraca kolumnę za tekstem. `end` to pierwsza niedostępna kolumna.
    pub fn text(&mut self, x: i32, y: i32, end: i32, s: &str, fg: Rgb, style: u8) -> i32 {
        let mut x = x;
        for ch in s.chars() {
            let w = ch.width().unwrap_or(0) as i32;
            if w == 0 || ch.is_control() {
                continue;
            }
            if x + w > end { break }
            if let Some(c) = self.at(x, y) {
                *c = Cell { ch, mark: '\0', fg, bg: c.bg, style };
            }
            if w == 2 {
                if let Some(c) = self.at(x + 1, y) {
                    *c = Cell { ch: '\0', mark: '\0', fg, bg: c.bg, style };
                }
            }
            x += w;
        }
        x
    }

    /// Przewija cały obraz o `n` wierszy w górę.
    pub fn lift(&mut self, n: i32) {
        let n = n.clamp(0, self.h) as usize * self.w as usize;
        self.cells.copy_within(n.., 0);
        let len = self.cells.len();
        self.cells[len - n..].fill(Cell::default());
        self.cursor = None;
    }

    pub fn put(&mut self, x: i32, y: i32, ch: char, fg: Rgb, bg: Rgb) {
        if let Some(c) = self.at(x, y) {
            *c = Cell { ch, mark: '\0', fg, bg, style: 0 };
        }
    }

    /// Przygaszenie obszaru, np. pod paletą.
    pub fn dim(&mut self, r: Rect, t: f32) {
        for y in r.y..r.y + r.h {
            for x in r.x..r.x + r.w {
                if let Some(c) = self.at(x, y) {
                    c.fg = c.fg.mix(ground(), t);
                    c.bg = c.bg.mix(ground(), t);
                }
            }
        }
    }
}

/// Pamięta, co jest na ekranie, i zamienia klatkę w najkrótszy sensowny ciąg sekwencji.
pub struct Painter {
    shown: Option<Frame>,
    cursor: Option<(i32, i32)>,
}

impl Painter {
    pub fn new() -> Self {
        Self { shown: None, cursor: None }
    }

    /// Po zmianie rozmiaru konsola sama przestawia treść, więc rysujemy od zera.
    pub fn reset(&mut self) {
        self.shown = None;
    }

    pub fn paint(&mut self, f: &Frame) -> String {
        let full = self.shown.as_ref().is_none_or(|s| s.w != f.w || s.h != f.h);
        let mut out = String::new();
        let (mut fg, mut bg, mut style) = (None, None, 0u8);
        // Pozycja kursora po ostatnim znaku; None = nieznana.
        let mut pos: Option<(i32, i32)> = None;
        for y in 0..f.h {
            let mut x = 0;
            while x < f.w {
                let i = (y * f.w + x) as usize;
                let c = f.cells[i];
                let same = !full && self.shown.as_ref().is_some_and(|s| s.cells[i] == c && (c.ch != '\0'));
                if c.ch == '\0' || same {
                    x += 1;
                    continue;
                }
                if pos != Some((x, y)) {
                    match pos {
                        Some((px, py)) if py == y && x > px && x - px < 100 => { let _ = write!(out, "\x1b[{}C", x - px); }
                        _ => { let _ = write!(out, "\x1b[{};{}H", y + 1, x + 1); }
                    }
                }
                if c.style != style {
                    out.push_str("\x1b[0");
                    if c.style & BOLD != 0 { out.push_str(";1") }
                    if c.style & ITALIC != 0 { out.push_str(";3") }
                    if c.style & UNDERLINE != 0 { out.push_str(";4") }
                    out.push('m');
                    (fg, bg, style) = (None, None, c.style);
                }
                // Spacja nie pokazuje koloru znaku, więc nie warto go przełączać.
                if fg != Some(c.fg) && (c.ch != ' ' || c.style & UNDERLINE != 0) {
                    let _ = write!(out, "\x1b[38;2;{};{};{}m", c.fg.0, c.fg.1, c.fg.2);
                    fg = Some(c.fg);
                }
                if bg != Some(c.bg) {
                    let _ = write!(out, "\x1b[48;2;{};{};{}m", c.bg.0, c.bg.1, c.bg.2);
                    bg = Some(c.bg);
                }
                out.push(c.ch);
                if c.mark != '\0' {
                    out.push(c.mark);
                }
                let w = c.ch.width().unwrap_or(1).max(1) as i32;
                x += w;
                // W ostatniej kolumnie kursor czeka na zawinięcie, więc jego pozycji nie zakładamy.
                pos = (x < f.w).then_some((x, y));
            }
        }
        if out.is_empty() && self.cursor == f.cursor && !full {
            return out;
        }
        let mut all = String::with_capacity(out.len() + 48);
        // 2026: terminal pokaże całą klatkę naraz. Starsze konsole pomijają tę sekwencję.
        all.push_str("\x1b[?2026h\x1b[?25l");
        all.push_str(&out);
        all.push_str("\x1b[0m");
        if let Some((x, y)) = f.cursor {
            let _ = write!(all, "\x1b[{};{}H\x1b[?25h", y + 1, x + 1);
        }
        all.push_str("\x1b[?2026l");
        self.cursor = f.cursor;
        self.shown = Some(f.clone());
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn painted_frames_reproduce_the_buffer() {
        let mut p = Painter::new();
        let mut vt = vt100::Parser::new(6, 20, 0);
        let mut f = Frame::new(20, 6);
        f.text(3, 1, 20, "Zażółć gęślą", ground(), BOLD);
        f.text(0, 5, 20, "aaaaaaaaaaaaaaaaaaaa", TEXT, 0);
        f.text(2, 3, 20, "日本 x", TEXT, 0);
        vt.process(p.paint(&f).as_bytes());
        assert!(vt.screen().contents().contains("   Zażółć gęślą"));
        assert!(vt.screen().contents().contains("  日本 x"));
        // Druga klatka: zmienia się jeden znak, więc wysyłamy tylko jego.
        f.text(4, 1, 20, "A", TEXT, 0);
        let diff = p.paint(&f);
        assert!(diff.len() < 90, "{diff:?}");
        vt.process(diff.as_bytes());
        assert!(vt.screen().contents().contains("   ZAżółć gęślą"));
        assert!(p.paint(&f).is_empty());
    }

    #[test]
    fn long_text_is_shortened_and_wrapped() {
        assert_eq!(fit("C:\\Projects\\Privoty", 8, true), "…Privoty");
        assert_eq!(fit("C:\\Projects", 5, false), "C:\\P…");
        assert_eq!(wrap("ala ma kota", 7), ["ala ma", "kota"]);
        assert_eq!(wrap("abcdefgh", 4), ["abcd", "efgh"]);
    }
}
