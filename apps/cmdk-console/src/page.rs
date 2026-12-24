//! Lista na całą szerokość: wiersze, szczegóły z przyciskami, wyszukiwanie i animacje zaznaczenia.
use crate::app::{Act, Hit};
use crate::bar::Bar;
use crate::edit::Edit;
use crate::pages::{Data, Kind};
use crate::scene::icons::Art;
use crate::screen::{fit, width, wrap, Frame, Rect, BOLD};
use crate::theme::{Rgb, BAD, ground, BRIGHT, DIM, FAINT, GOOD, raised, TEXT, WARN};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone { Text, Bright, Dim, Hue, Good, Warn, Bad }

impl Tone {
    pub fn rgb(self, hue: Rgb) -> Rgb {
        match self { Tone::Text => TEXT, Tone::Bright => BRIGHT, Tone::Dim => DIM, Tone::Hue => hue, Tone::Good => GOOD, Tone::Warn => WARN, Tone::Bad => BAD }
    }
}

#[derive(Clone, Debug)]
pub struct Span {
    pub text: String,
    pub tone: Tone,
    pub bold: bool,
    /// Najmniejsza szerokość; wyrównuje kolumny.
    pub pad: i32,
    /// Przy braku miejsca zostaw koniec tekstu (ścieżki).
    pub tail: bool,
}

pub fn span(text: impl Into<String>, tone: Tone) -> Span {
    Span { text: text.into(), tone, bold: false, pad: 0, tail: false }
}
impl Span {
    pub fn bold(mut self) -> Self { self.bold = true; self }
    pub fn pad(mut self, n: i32) -> Self { self.pad = n; self }
    pub fn tail(mut self) -> Self { self.tail = true; self }
}

#[derive(Clone)]
pub struct Button { pub label: String, pub act: Act }

/// Miejsce wiersza w drzewie katalogów.
#[derive(Clone, Default)]
pub struct Node { pub path: String, pub open: bool, pub parent: Option<String>, pub fold: bool }

#[derive(Default)]
pub struct Row {
    pub id: String,
    pub group: Option<String>,
    pub main: Vec<Span>,
    pub meta: Vec<Span>,
    /// Drugi wiersz, używany dla najważniejszej pozycji.
    pub sub: Option<String>,
    pub dim: bool,
    pub info: Vec<(String, String)>,
    pub buttons: Vec<Button>,
    pub enter: Option<Act>,
    pub icon: Option<&'static Art>,
    /// Kafelek na karuzeli: podpis pod nazwą i zdanie wyświetlane po najechaniu.
    pub tag: (String, Option<Tone>),
    pub tip: String,
    /// Krótsza nazwa na kafelek, gdy pełna się nie mieści.
    pub short: &'static str,
    /// Kafelek otwiera listę z rozwiniętym wpisem, zamiast działać od razu.
    pub peek: bool,
    /// Przycisk przy prawej krawędzi, widoczny bez rozwijania.
    pub side: Option<Button>,
    pub node: Option<Node>,
}

pub struct Page {
    pub kind: Kind,
    pub query: Edit,
    pub flags: [u8; 6],
    pub data: Data,
    pub loaded: bool,
    pub sel: usize,
    sel_id: String,
    pub open: bool,
    pub button: usize,
    pub ticket: u64,
    /// Lista odpowiada jeszcze starszemu zapytaniu; Enter naciśnięty w tym czasie czeka na właściwą.
    pub outdated: bool,
    pub enter: bool,
    /// Czynność do potwierdzenia drugim naciśnięciem.
    pub sure: Option<(Act, Instant)>,
    grow: f32,
    wipe: f32,
    scroll: f32,
    /// Miejsce wybrane kółkiem albo paskiem przewijania; bez niego lista trzyma się zaznaczenia.
    free: Option<f32>,
    gliding: bool,
    /// Wpis do zaznaczenia i rozwinięcia, gdy przyjdą dane.
    pub want: Option<String>,
    trail: Vec<(String, f32)>,
}

enum Line { Blank, Group(String), Row(usize), Sub(usize), Info(String, String), Buttons(Vec<(usize, i32)>) }

const LEFT: i32 = 3;

impl Page {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind, query: Edit::default(), flags: [0; 6], data: Data::default(), loaded: false, sel: 0, sel_id: String::new(), open: false, button: 0,
            ticket: 0, outdated: false, enter: false, sure: None, grow: 0.0, wipe: 0.0, scroll: 0.0, free: None, gliding: false, want: None, trail: vec![],
        }
    }

    pub fn install(&mut self, d: Data, keep: bool) {
        self.data = d;
        self.loaded = true;
        self.outdated = false;
        let wanted = self.want.take().and_then(|id| self.data.rows.iter().position(|r| r.id == id));
        let found = wanted.or_else(|| keep.then(|| self.data.rows.iter().position(|r| r.id == self.sel_id)).flatten());
        if found.is_none() {
            self.open = false;
        }
        if !keep { self.free = None }
        // Wybrany wpis zniknął: zostajemy w tym samym miejscu listy.
        self.sel = found.unwrap_or(if keep { self.sel } else { 0 }).min(self.data.rows.len().saturating_sub(1));
        self.sel_id = self.current().map(|r| r.id.clone()).unwrap_or_default();
        if wanted.is_some() { self.toggle() }
        self.button = self.button.min(self.current().map_or(0, |r| r.buttons.len().saturating_sub(1)));
    }

    pub fn current(&self) -> Option<&Row> {
        self.data.rows.get(self.sel)
    }

    pub fn select(&mut self, i: usize) {
        let i = i.min(self.data.rows.len().saturating_sub(1));
        self.free = None;
        if i == self.sel || self.data.rows.is_empty() { return }
        self.trail.retain(|t| t.0 != self.data.rows[i].id);
        self.trail.push((std::mem::take(&mut self.sel_id), 1.0));
        self.sel = i;
        self.sel_id = self.data.rows[i].id.clone();
        (self.wipe, self.open, self.button, self.sure) = (0.0, false, 0, None);
    }
    pub fn step_selection(&mut self, by: i32) {
        self.select((self.sel as i32 + by).max(0) as usize);
    }
    pub fn toggle(&mut self) {
        self.free = None;
        self.open = !self.open && self.current().is_some_and(|r| !r.info.is_empty() || !r.buttons.is_empty());
        (self.grow, self.button) = (0.0, 0);
    }

    /// Zwraca czynność przycisku; przy nieodwracalnych dopiero za drugim razem.
    pub fn confirm(&mut self, act: Act) -> Option<Act> {
        let Act::Sure(inner) = act else { return Some(act) };
        match self.sure.take() {
            Some((a, t)) if a == *inner && t.elapsed() < Duration::from_secs(5) => Some(*inner),
            _ => { self.sure = Some((*inner, Instant::now())); None }
        }
    }

    pub fn scroll_to(&mut self, at: f32) {
        self.free = Some(at);
        self.gliding = true;
    }

    pub fn moving(&self) -> bool {
        self.gliding || self.wipe < 1.0 || !self.trail.is_empty() || (self.open && self.grow < 1.0)
    }
    pub fn step(&mut self, dt: f32, still: bool) {
        let dt = if still { 1.0 } else { dt };
        self.wipe = (self.wipe + dt / 0.13).min(1.0);
        self.grow = (self.grow + dt / 0.16).min(1.0);
        for t in &mut self.trail { t.1 -= dt / 0.28 }
        self.trail.retain(|t| t.1 > 0.0);
    }

    fn lines(&self, w: i32) -> (Vec<Line>, i32, i32) {
        let (mut out, mut group) = (vec![], None);
        let (mut top, mut bottom) = (0, 0);
        for (i, r) in self.data.rows.iter().enumerate() {
            if r.group.is_some() && r.group != group {
                if !out.is_empty() { out.push(Line::Blank) }
                out.push(Line::Group(r.group.clone().unwrap()));
                group = r.group.clone();
            }
            if i == self.sel { top = out.len() as i32 }
            out.push(Line::Row(i));
            if r.sub.is_some() { out.push(Line::Sub(i)) }
            if i == self.sel && self.open {
                let mut extra = vec![];
                for (k, v) in &r.info {
                    for (n, part) in wrap(v, w - LEFT - 20).into_iter().take(12).enumerate() {
                        extra.push(Line::Info(if n == 0 { k.clone() } else { String::new() }, part));
                    }
                }
                if !r.buttons.is_empty() {
                    if !extra.is_empty() { extra.push(Line::Blank) }
                    let (mut x, mut row) = (LEFT + 2, vec![]);
                    for (b, button) in r.buttons.iter().enumerate() {
                        let bw = width(&self.label(button)) + 4;
                        if x + bw > w - 2 && !row.is_empty() {
                            extra.push(Line::Buttons(std::mem::take(&mut row)));
                            x = LEFT + 2;
                        }
                        row.push((b, x));
                        x += bw + 1;
                    }
                    extra.push(Line::Buttons(row));
                }
                extra.push(Line::Blank);
                let shown = (extra.len() as f32 * crate::scene::smooth(self.grow)).ceil() as usize;
                out.extend(extra.into_iter().take(shown));
            }
            if i == self.sel { bottom = out.len() as i32 }
        }
        (out, top, bottom)
    }

    fn label(&self, b: &Button) -> String {
        match (&b.act, &self.sure) {
            (Act::Sure(a), Some((s, _))) if **a == *s => "Na pewno? Enter".into(),
            _ => b.label.clone(),
        }
    }

    pub fn draw(&mut self, f: &mut Frame, area: Rect, hue: Rgb, mouse: (i32, i32), hits: &mut Vec<(Rect, Hit)>) -> Option<Bar> {
        if self.data.rows.is_empty() {
            self.gliding = false;
            if self.loaded {
                for (i, l) in wrap(&self.data.empty, area.w - 2 * LEFT).iter().enumerate() {
                    f.text(area.x + LEFT, area.y + 1 + i as i32, area.x + area.w, l, DIM, 0);
                }
            }
            return None;
        }
        let (lines, top, bottom) = self.lines(area.w);
        // Wybrany wpis ma być widoczny razem z nagłówkiem grupy i szczegółami.
        let max = (lines.len() as i32 - area.h).max(0);
        let from = if self.sel == 0 { 0 } else { (top - 2).max(0) };
        let mut s = self.scroll.round() as i32;
        if bottom + 1 > s + area.h { s = bottom + 1 - area.h }
        if from < s { s = from }
        if let Some(at) = self.free { s = at.round() as i32 }
        let goal = s.clamp(0, max) as f32;
        let gap = goal - self.scroll;
        self.scroll = if gap.abs() < 1.0 { goal } else { self.scroll + gap * 0.5 };
        self.gliding = self.scroll != goal;
        let scroll = self.scroll.round() as i32;

        let end = area.x + area.w - 4;
        for y in 0..area.h {
            let Some(line) = lines.get((scroll + y) as usize) else { break };
            let (x0, sy) = (area.x + LEFT, area.y + y);
            match line {
                Line::Blank => {}
                Line::Group(g) => {
                    f.text(x0, sy, end, g, hue.mix(ground(), 0.25), 0);
                }
                Line::Row(i) => self.row(f, *i, Rect::new(area.x + 1, sy, area.w - 4, 1), hue, mouse, hits),
                Line::Sub(i) => {
                    let on = *i == self.sel;
                    if on { self.band(f, Rect::new(area.x + 1, sy, area.w - 4, 1), hue) }
                    let sub = self.data.rows[*i].sub.as_deref().unwrap_or("");
                    f.text(x0 + 2, sy, end, &fit(sub, end - x0 - 2, false), if on { hue.mix(ground(), 0.72) } else { DIM }, 0);
                    hits.push((Rect::new(area.x, sy, area.w - 2, 1), Hit::Row(*i)));
                }
                Line::Info(k, v) => {
                    f.put(x0, sy, '│', hue.mix(ground(), 0.5), ground());
                    f.text(x0 + 2, sy, end, k, DIM, 0);
                    f.text(x0 + 17, sy, end, v, TEXT, 0);
                }
                Line::Buttons(list) => {
                    f.put(x0, sy, '│', hue.mix(ground(), 0.5), ground());
                    for &(b, x) in list {
                        let label = self.label(&self.data.rows[self.sel].buttons[b]);
                        let r = Rect::new(area.x + x, sy, width(&label) + 4, 1);
                        let on = b == self.button;
                        let bg = if on { hue } else if r.has(mouse.0, mouse.1) { FAINT } else { raised() };
                        f.fill(r, bg);
                        f.text(r.x + 2, sy, end, &label, if on { ground() } else { BRIGHT }, 0);
                        hits.push((r, Hit::Button(b)));
                    }
                }
            }
        }
        // Suwak pokazuje cel, a nie klatkę pośrednią, więc nie ucieka spod kursora.
        (max > 0).then(|| Bar { area: Rect::new(area.x + area.w - 1, area.y, 1, area.h), total: lines.len() as f32, view: area.h as f32, at: goal })
    }

    /// Pas zaznaczenia rozwija się od lewej.
    fn band(&self, f: &mut Frame, r: Rect, hue: Rgb) {
        let w = (r.w as f32 * crate::scene::smooth(self.wipe)).round() as i32;
        f.fill(r, hue.mix(ground(), 0.65));
        f.fill(Rect { w, ..r }, hue);
    }

    fn row(&self, f: &mut Frame, i: usize, r: Rect, hue: Rgb, mouse: (i32, i32), hits: &mut Vec<(Rect, Hit)>) {
        let row = &self.data.rows[i];
        let on = i == self.sel;
        if on {
            self.band(f, r, hue);
        } else if let Some(t) = self.trail.iter().find(|t| t.0 == row.id) {
            f.fill(r, ground().mix(hue, t.1 * 0.4));
        } else if r.has(mouse.0, mouse.1) {
            f.fill(r, raised());
        }
        let ink = |t: Tone| match t {
            _ if on => if t == Tone::Dim { hue.mix(ground(), 0.72) } else { ground() },
            _ if row.dim => FAINT.mix(TEXT, 0.35),
            t => t.rgb(hue),
        };
        let (x0, y, mut end) = (r.x + 2, r.y, r.x + r.w - 1);
        let mut side = None;
        if let Some(b) = &row.side {
            let label = self.label(b);
            let w = width(&label) + 2;
            let s = Rect::new(end - w, y, w, 1);
            let hot = s.has(mouse.0, mouse.1);
            let quiet = label.starts_with('√');
            let (fg, bg) = match () {
                _ if on => (if quiet { ground() } else { BRIGHT }, if quiet { hue } else if hot { FAINT } else { hue.mix(ground(), 0.78) }),
                _ if quiet => (GOOD, ground()),
                _ if hot => (ground(), hue),
                _ => (TEXT, raised()),
            };
            for x in s.x..s.x + s.w { f.put(x, y, ' ', fg, bg) }
            f.text(s.x + 1, y, end, &label, fg, 0);
            side = Some(s);
            end -= w.max(12) + 2;
        }
        for s in row.meta.iter().rev() {
            let w = width(&s.text).max(s.pad);
            // Na wąskim ekranie treść jest ważniejsza niż dodatki.
            if end - w < x0 + r.w / 2 - 6 { break }
            f.text(end - width(&s.text), y, end, &s.text, ink(s.tone), if s.bold { BOLD } else { 0 });
            end -= w + 2;
        }
        let mut x = x0;
        for s in &row.main {
            if x >= end { break }
            let t = fit(&s.text, end - x, s.tail);
            let to = f.text(x, y, end, &t, ink(s.tone), if s.bold { BOLD } else { 0 });
            x = to.max(x + s.pad) + 1;
        }
        hits.push((Rect::new(r.x - 1, y, r.w + 2, 1), Hit::Row(i)));
        if let Some(s) = side { hits.push((s, Hit::Side(i))) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(n: usize) -> Page {
        let mut p = Page::new(Kind::Aliases);
        p.install(Data { rows: (0..n).map(|i| Row { id: i.to_string(), main: vec![span(format!("wiersz {i}"), Tone::Text)], info: vec![("a".into(), "b".into())], ..Row::default() }).collect(), ..Data::default() }, false);
        p
    }
    fn shown(p: &mut Page) -> String {
        let mut f = Frame::new(60, 10);
        for _ in 0..30 {
            p.step(0.1, false);
            f.clear();
            p.draw(&mut f, Rect::new(0, 0, 60, 10), BRIGHT, (-1, -1), &mut vec![]);
        }
        f.cells.chunks(60).map(|l| l.iter().map(|c| c.ch).collect::<String>().trim_end().to_owned() + "\n").collect()
    }

    #[test]
    fn selected_row_stays_visible() {
        let mut p = page(40);
        for i in [39, 3, 25, 0] {
            p.select(i);
            assert!(shown(&mut p).contains(&format!("wiersz {i}")), "{i}");
        }
        p.select(20);
        p.toggle();
        assert!(shown(&mut p).contains("│ a"));
        // Przewijanie paskiem nie zmienia zaznaczenia; wybór wiersza wraca do niego.
        p.scroll_to(0.0);
        assert!(shown(&mut p).contains("wiersz 0") && p.sel == 20);
        p.select(21);
        assert!(shown(&mut p).contains("wiersz 21"));
    }

    #[test]
    fn refresh_keeps_the_selected_entry() {
        let mut p = page(5);
        p.select(3);
        let mut d = page(6).data;
        d.rows.remove(0);
        p.install(d, true);
        assert_eq!((p.sel, p.current().unwrap().id.as_str()), (2, "3"));
    }

    #[test]
    fn destructive_actions_need_a_second_press() {
        let mut p = page(1);
        let act = Act::Sure(Box::new(Act::Do("x".into())));
        assert!(p.confirm(act.clone()).is_none());
        assert_eq!(p.confirm(act), Some(Act::Do("x".into())));
    }
}
