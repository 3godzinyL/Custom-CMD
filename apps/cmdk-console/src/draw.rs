//! Układ ekranu: pasek, karuzela, lista i CMD.
use crate::app::{Act, App, Hit, Mode};
use crate::pages::Kind;
use crate::bar::Bar;
use crate::pages;
use crate::scene::{self, vanish, View, INTRO, TITLE_ROWS};
use crate::screen::{fit, width, Frame, Rect, BOLD};
use crate::term::State;
use crate::theme::{Section, BAD, ground, BRIGHT, DIM, FAINT, raised, TEXT, WARN};

struct Layout {
    tabs: i32,
    caption: i32,
    /// Zawartość wybranej sekcji.
    shelf: Rect,
    title: i32,
    stage: Rect,
    /// Mały ekran: tytuł zwykłym tekstem, lista bez przedmiotu 3D.
    small: bool,
    big_title: bool,
}

fn shelf(h: i32, small: bool) -> i32 {
    match h { _ if small => if h >= 20 { 2 } else { 0 }, 36.. => 9, 32.. => 8, _ => 7 }
}

/// Wysokość paska z żywym CMD na dole, razem z jego nagłówkiem.
pub fn strip((w, h): (i32, i32), mode: Mode, hub: bool, s: Section) -> i32 {
    let small = h < 26 || w < 90;
    let base = match h { 44.. => 7, 40.. => 5, 20.. => 4, _ => 2 };
    match () {
        // Lista zostawia miejsce na sam prompt.
        _ if !hub => if small { 0 } else { 2 },
        // Na pozycji Terminal zamiast kafelków widać więcej sesji.
        _ if s == Section::Terminal && mode != Mode::Page => base + shelf(h, small),
        _ => base,
    }
}

fn layout(w: i32, h: i32) -> Layout {
    let small = h < 26 || w < 90;
    let big_title = !small && h >= 32;
    let rows = shelf(h, small);
    let shelf = h - strip((w, h), Mode::Hub, true, Section::Commands) - rows;
    let caption = shelf - 1 - (h >= 40) as i32;
    let tabs = caption - 2;
    let title = tabs - if big_title { TITLE_ROWS } else { 0 };
    Layout { tabs, caption, shelf: Rect::new(0, shelf, w, rows), title, stage: Rect::new(0, 1, w, title - 1), small, big_title }
}

impl App {
    pub fn draw(&mut self, f: &mut Frame) {
        let hue = self.titles.1 .1.hue();
        if let Some((t, Some(shot))) = &self.closing {
            if (shot.w, shot.h) == (f.w, f.h) { return vanish::draw(f, shot, hue, *t) }
        }
        // Przełącznik wyglądu: stary ekran rysujemy ostatni raz, a nowy zsuwa się po nim jak śnieg.
        if self.settings.festive != crate::theme::festive() {
            if !self.still() {
                self.screen(f);
                self.curtain = Some((0.0, f.clone()));
            }
            self.snowed = 0.0;
            crate::theme::set_festive(self.settings.festive);
        }
        self.screen(f);
        if let Some(p) = self.pages.last().filter(|p| p.kind == Kind::Folders) {
            let rows = self.hits.iter().filter_map(|(r, h)| match h { Hit::Row(i) | Hit::Side(i) => Some((*r, p.data.rows.get(*i)?.id.clone())), _ => None }).collect();
            self.folders.drawn(rows);
        }
        if let Some((t, old)) = &self.curtain {
            if (old.w, old.h) == (f.w, f.h) { crate::xmas::curtain(f, old, *t) }
        }
        if let Some((_, shot)) = &mut self.closing { *shot = Some(f.clone()) }
    }

    fn screen(&mut self, f: &mut Frame) {
        f.clear();
        self.under = self.hit(self.mouse.0, self.mouse.1);
        self.hits.clear();
        self.bar = None;
        if f.w < 40 || f.h < 12 {
            f.text(1, 1, f.w, "Powiększ okno konsoli", BRIGHT, 0);
            return;
        }
        let l = layout(f.w, f.h);
        let rise = scene::smooth(self.rise);
        let show = scene::span(self.intro, INTRO - 0.7, INTRO - 0.2);
        let strip = self.strip.max(0.0) * show;
        // CMD rozwija się w dół: wszystko nad nim odjeżdża w górę, jak przewijana strona.
        let rest = (f.h as f32 - strip).round() as i32;
        let top = (rest as f32 + (1.0 - rest as f32) * rise).round() as i32;
        if self.rise < 1.0 {
            self.scene(f, &l);
            if self.open < 1.0 { self.hub(f, &l) }
            if self.open > 0.35 { self.list(f, &l) }
            if top < rest {
                f.lift(rest - top);
                for h in &mut self.hits { h.0.y -= rest - top }
            }
        }
        if top < f.h { self.terminal(f, top) }
        if crate::theme::festive() { self.decorate(f, l.stage, top.min(f.h)) }
        if self.intro > INTRO - 0.8 { self.top_bar(f) }
        if crate::theme::festive() { self.decorate_bar(f) }
        self.draw_palette(f);
        self.draw_prompt(f);
    }

    /// Nagłówek CMD, sesja i jej pasek przewijania.
    fn terminal(&mut self, f: &mut Frame, top: i32) {
        let on = self.mode == Mode::Term;
        let free = self.palette.is_none() && self.prompt.is_none();
        let hue = self.titles.1 .1.hue();
        let head = Rect::new(0, top, f.w, 1);
        let hover = head.has(self.mouse.0, self.mouse.1);
        let bg = hue.mix(ground(), if hover { 0.62 } else { 0.8 });
        f.fill(Rect::new(0, top, f.w, f.h - top), ground());
        f.fill(head, bg);
        f.fill(Rect::new(0, top, 5, 1), hue);
        f.text(1, top, f.w, if self.term().is_some_and(|t| t.shell == "powershell") { "PS" } else { "CMD" }, ground(), BOLD);
        let (cwd, history, scrolled) = self.term().map_or_else(Default::default, |t| (t.cwd.clone(), t.history as i32, t.scrolled() as i32));
        let hint = match () {
            _ if on && scrolled > 0 => format!("{scrolled} wierszy wyżej   Esc wraca na koniec"),
            _ if on => (if f.w < 90 { "▲ Esc zwiń" } else if history > 0 { "▲ zwiń: Esc, F12 albo kliknij ten pasek" } else { "▲ zwiń: Esc, F12 albo kółko w górę" }).into(),
            _ => (if f.w >= 90 { "Tab albo kliknięcie: pisz tutaj ▼" } else { "Tab pisz ▼" }).into(),
        };
        let at = f.w - 2 - width(&hint);
        f.text(at, top, f.w, &hint, if on && scrolled > 0 { WARN } else if hover { BRIGHT } else { TEXT.mix(ground(), 0.15) }, 0);
        f.text(6, top, at - 2, &fit(&cwd, at - 9, true), TEXT, 0);

        let area = Rect::new(0, top + 1, self.term_area().w, f.h - top - 1);
        self.hits.push((Rect::new(0, top, f.w, f.h - top), if on { Hit::Term } else { Hit::Strip }));
        if on { self.hits.push((head, Hit::Fold)) }
        if area.h < 1 { return }
        let small = self.mode == Mode::Page;
        if let Some(t) = self.term() { t.draw(f, area, free && !small) }
        if self.rise > 0.5 && !self.term().is_some_and(|t| t.alternate()) {
            let bar = Bar { area: Rect::new(f.w - 1, top + 1, 1, f.h - top - 1), total: (history + self.term_size().1) as f32, view: self.term_size().1 as f32, at: (history - scrolled) as f32 };
            bar.draw(f, hue, self.mouse, self.hold.is_some(), scene::span(self.rise, 0.5, 1.0));
            if on {
                self.hits.push((Rect::new(f.w - 2, top + 1, 2, bar.area.h), Hit::Bar));
                self.bar = Some(bar);
            }
        }
    }

    fn scene(&mut self, f: &mut Frame, l: &Layout) {
        let corner = Rect::new(1, 1, 21, 7);
        if l.small && self.open > 0.6 {
            self.spots.clear();
            return;
        }
        let hover = self.hits_before(self.mouse);
        let view = View { open: scene::smooth(self.open), time: self.time, still: self.still(), hover, quadrants: self.tty.quadrants(), intro: self.intro, emblem: self.emblem };
        self.spots = scene::draw(f, &self.ring, &view, l.stage, corner);
        if self.mode == Mode::Hub {
            self.hits.extend(self.spots.iter().map(|(s, r)| (*r, Hit::Spot(*s))));
        }
    }

    /// Przedmiot pod kursorem, na podstawie poprzedniej klatki.
    fn hits_before(&self, (x, y): (i32, i32)) -> Option<Section> {
        (self.mode == Mode::Hub).then(|| self.spots.iter().rev().find(|s| s.1.has(x, y)).map(|s| s.0)).flatten()
    }

    fn big_title(&self, f: &mut Frame, l: &Layout, o: f32) {
        let (old, new, t) = &self.titles;
        let left = |text: &str| ((f.w - scene::title_width(text)) as f32 / 2.0 * (1.0 - o) + 24.0 * o).round() as i32;
        let y = (l.title as f32 * (1.0 - o) + 1.0 * o).round() as i32;
        let r = Rect::new(0, y, f.w, TITLE_ROWS);
        let (lo, ln) = (old.as_ref().map(|o| left(&o.0)).unwrap_or(0), left(&new.0));
        scene::title(f, r, old.as_ref().map(|o| (o.0.as_str(), o.1.hue(), lo)), (&new.0, new.1.hue(), ln), *t * 1.02);
    }

    fn hub(&mut self, f: &mut Frame, l: &Layout) {
        let o = scene::smooth(self.open);
        // Napisy pojawiają się, gdy przedmioty dolatują na miejsca, i znikają przy otwieraniu listy.
        let show = scene::span(self.intro, INTRO - 0.7, INTRO) * (1.0 - scene::span(self.open, 0.0, 0.5));
        let sel = self.ring.selected();
        if l.big_title && self.intro > INTRO - 0.7 {
            self.big_title(f, l, o);
        }
        if show <= 0.02 { return }
        let ink = |c| ground().mix(c, show);

        // Nazwy sekcji; kreska pod wybraną pokazuje, ile zostało do samoczynnego przejścia.
        let count = Section::COUNT as i32;
        let cell = ((f.w - 4) / count).min(17);
        let x0 = (f.w - cell * count) / 2;
        for s in Section::ALL {
            let r = Rect::new(x0 + s.index() as i32 * cell, l.tabs, cell, 2);
            let on = s == sel;
            let hover = r.has(self.mouse.0, self.mouse.1) && self.mode == Mode::Hub;
            let name = fit(s.name(), cell - 1, false);
            f.text(r.x + (cell - width(&name)) / 2, r.y, f.w, &name, ink(if on { s.hue() } else if hover { BRIGHT } else { DIM }), if on { BOLD } else { 0 });
            let (from, len) = (r.x + 1, cell - 2);
            let filled = if !on { 0.0 } else if self.still() || self.focus || self.ring.clock < 0.0 { len as f32 } else { self.ring.clock * len as f32 };
            for x in 0..len {
                let c = if (x as f32) < filled { if crate::theme::festive() { crate::theme::candy(x, self.frost_time()) } else { s.hue() } } else { FAINT.mix(ground(), 0.45) };
                f.put(from + x, r.y + 1, '▀', ink(c), ground());
            }
            if self.mode == Mode::Hub { self.hits.push((r, Hit::Tab(s))) }
        }
        let text = fit(&self.caption(), f.w - 8, false);
        f.text((f.w - width(&text)) / 2, l.caption, f.w - 2, &text, ink(TEXT.mix(ground(), 1.0 - self.titles.2)), 0);
        self.draw_shelf(f, l.shelf, show);
    }

    fn list(&mut self, f: &mut Frame, l: &Layout) {
        let o = scene::span(self.open, 0.35, 1.0);
        let mouse = self.mouse;
        let sel = self.titles.1 .1;
        let (hue, name) = (sel.hue(), self.titles.1 .0.clone());
        if !l.small && (self.open >= 1.0 || !l.big_title) { self.big_title(f, l, 1.0) }
        let w = f.w;
        let Some(p) = self.pages.last_mut() else { return };
        let ink = |c| ground().mix(c, o);
        let (x, mut y) = if l.small { (3, 2) } else { (24, 6) };
        if l.small {
            f.text(x, y, w, &name.to_uppercase(), ink(hue), BOLD);
            f.text(x + width(&name) + 3, y, w - 2, &p.data.summary, ink(DIM), 0);
        } else {
            f.text(x, y, w - 2, &fit(&p.data.summary, w - x - 2, true), ink(DIM), 0);
        }
        y += 1;
        // Pole wyszukiwania: wystarczy zacząć pisać. Ścieżka dostaje cały wiersz, filtry wracają po jej skasowaniu.
        let long = p.kind == Kind::Folders && width(&p.query.text) > 22;
        let room = if long { w - x - 5 } else { 24 };
        f.put(x, y, '>', ink(hue), ground());
        if p.query.text.is_empty() {
            f.text(x + 4, y, w, if p.kind == Kind::Folders { "nazwa albo ścieżka" } else { "pisz, aby szukać" }, ink(DIM), 0);
        } else {
            f.text(x + 2, y, x + room + 2, &fit(&p.query.text, room, true), ink(BRIGHT), BOLD);
        }
        if self.mode == Mode::Page && self.palette.is_none() && self.prompt.is_none() && self.open > 0.9 {
            f.cursor = Some((x + 2 + width(p.query.before()).min(room), y));
        }
        let mut cx = x + 28;
        for (n, label, on) in pages::chips(p.kind, &p.flags) {
            let s = format!(" F{n} {label} ");
            let r = Rect::new(cx, y, width(&s), 1);
            if cx + r.w > w - 1 || long { break }
            let hover = r.has(mouse.0, mouse.1);
            f.fill(r, ink(if on { hue } else if hover { FAINT } else { raised() }));
            f.text(cx, y, w, &s, ink(if on { ground() } else { TEXT }), 0);
            self.hits.push((r, Hit::Chip(n)));
            cx += r.w + 1;
        }
        let top = if l.small { 5 } else { 9 } + ((1.0 - o) * 8.0).round() as i32;
        let foot = f.h - 1 - self.strip.round() as i32;
        let area = Rect::new(0, top, w, foot - 1 - top);
        if area.h > 0 {
            if let Some(b) = p.draw(f, area, ink(hue), mouse, &mut self.hits) {
                b.draw(f, hue, mouse, self.hold.is_some(), o);
                self.hits.push((Rect::new(w - 3, area.y, 3, area.h), Hit::Bar));
                self.bar = Some(b);
            }
        }

        let more = p.open && p.current().is_some_and(|r| r.buttons.len() > 1);
        let details = p.current().is_some_and(|r| !r.info.is_empty() || !r.buttons.is_empty());
        let hints = [("↑↓", "wybór"), ("Enter", if p.open { "wybierz" } else { p.kind.enter() }), ("Spacja", if p.open { "zwiń" } else { "szczegóły" }), ("←→", if more { "przycisk" } else { "sekcja" }), ("/", "paleta"), ("Tab", "pisz w CMD"), ("Esc", "wróć")];
        let tree = p.kind == Kind::Folders;
        let folds = p.current().is_some_and(|r| matches!(r.enter, Some(Act::Fold(..))));
        let hints = if tree { [("↑↓", "wybór"), ("Enter", if folds { "rozwiń" } else { "dodaj" }), ("→", "rozwiń"), ("←", "zwiń"), ("F5", "odśwież"), ("Tab", "pisz w CMD"), ("Esc", "wróć")] } else { hints };
        let mut hx = 3;
        for (k, v) in hints.into_iter().filter(|h| h.0 != "Spacja" || details) {
            if hx + width(k) + width(v) + 1 > w - 1 { break }
            hx = f.text(hx, foot, w, k, ink(hue), 0) + 1;
            hx = f.text(hx, foot, w, v, ink(DIM), 0) + 3;
        }
    }

    /// Górny wiersz: powrót do karuzeli, karty CMD, podpowiedzi albo komunikat i zamknięcie.
    fn top_bar(&mut self, f: &mut Frame) {
        let show = scene::span(self.intro, INTRO - 0.8, INTRO);
        let ink = |c| ground().mix(c, show);
        let hue = self.titles.1 .1.hue();
        let mouse = self.mouse;
        f.fill(Rect::new(0, 0, f.w, 1), ink(raised()));
        f.fill(Rect::new(0, 0, 6, 1), ink(hue));
        f.text(1, 0, f.w, "CMDK", ink(ground()), BOLD);
        self.hits.push((Rect::new(0, 0, 6, 1), Hit::Home));
        let mut x = 7;
        if f.w >= 100 { x = f.text(x + 1, 0, f.w, "karty:", ink(DIM), 0) + 1 }
        for (i, t) in self.terms.iter().enumerate() {
            let s = format!("{} {}", i + 1, fit(&t.label(), 18, false));
            let busy = t.state == State::Running;
            let r = Rect::new(x, 0, width(&s) + 5 + if busy { 2 } else { 0 }, 1);
            if r.x + r.w + 34 > f.w && i > 0 { break }
            let on = Some(&t.id) == self.active.as_ref();
            let bg = if on { hue.mix(ground(), 0.55) } else if r.has(mouse.0, mouse.1) { FAINT } else { FAINT.mix(ground(), 0.4) };
            f.fill(r, ink(bg));
            // Boczna krawędź i przerwa między kartami odróżniają je od zwykłego napisu.
            f.put(x, 0, '▌', ink(if on { hue } else { FAINT }), ink(bg));
            let mut e = f.text(x + 2, 0, f.w, &s, ink(if on { BRIGHT } else { TEXT }), if on { BOLD } else { 0 });
            if busy { e = f.text(e + 1, 0, f.w, "■", ink(WARN), 0); }
            let close = Rect::new(e, 0, 3, 1);
            let hot = close.has(mouse.0, mouse.1);
            f.text(e + 1, 0, f.w, "×", ink(if hot { BAD } else { DIM }), if hot { BOLD } else { 0 });
            self.hits.push((r, Hit::Session(t.id.clone())));
            self.hits.push((close, Hit::CloseTab(t.id.clone())));
            x += r.w + 1;
        }
        let plus = if f.w >= 100 && self.terms.len() < 3 { " + nowa " } else { " + " };
        let r = Rect::new(x, 0, width(plus), 1);
        let hot = r.has(mouse.0, mouse.1);
        f.fill(r, ink(if hot { FAINT } else { FAINT.mix(ground(), 0.6) }));
        f.text(x, 0, f.w, plus, ink(if hot { BRIGHT } else { TEXT }), 0);
        self.hits.push((r, Hit::New));
        x += r.w + 1;

        let quit = Rect::new(f.w - 3, 0, 3, 1);
        let hot = quit.has(mouse.0, mouse.1);
        f.fill(quit, ink(if hot { BAD } else { FAINT.mix(ground(), 0.4) }));
        f.text(quit.x + 1, 0, f.w, "×", ink(if hot { ground() } else { TEXT }), BOLD);
        self.hits.push((quit, Hit::Quit));

        if let Some((text, bad, _)) = &self.toast {
            let s = format!("  {}  ", fit(text, f.w - x - 9, false));
            let r = Rect::new(f.w - 3 - width(&s), 0, width(&s), 1);
            let c = if *bad { BAD } else { hue };
            f.fill(r, c);
            f.text(r.x, 0, f.w, &s, ground(), 0);
            return;
        }
        let hints = match self.mode {
            Mode::Hub => "←→ obróć   Enter otwórz   / paleta   Tab pisz w CMD",
            Mode::Term => "/ paleta",
            Mode::Page => "",
        };
        let mut right = f.w - 5;
        if self.scanning {
            let s = ["|", "/", "-", "\\"][(self.time * 6.0) as usize % 4];
            right = right - 11;
            f.text(right, 0, f.w, &format!("skanuję {s}"), ink(hue), 0);
            right -= 3;
        }
        if x + width(hints) < right { f.text(right - width(hints), 0, right, hints, ink(DIM), 0); }
    }

    fn draw_prompt(&mut self, f: &mut Frame) {
        let Some(p) = &self.prompt else { return };
        f.dim(Rect::new(0, 0, f.w, f.h), 0.55);
        let w = (f.w - 4).min(104);
        let r = Rect::new((f.w - w) / 2, f.h - 5, w, 5);
        f.fill(r, raised());
        self.hits.push((Rect::new(0, 0, f.w, f.h), Hit::Close));
        self.hits.push((r, Hit::None));
        let x = f.text(r.x + 3, r.y + 1, r.x + w - 2, &p.label, self.titles.1 .1.hue(), BOLD);
        f.text(x + 3, r.y + 1, r.x + w - 2, &p.hint, DIM, 0);
        f.text(r.x + 3, r.y + 3, r.x + w - 2, &p.edit.text, BRIGHT, BOLD);
        f.cursor = Some((r.x + 3 + width(p.edit.before()), r.y + 3));
        if let Some((text, true, _)) = &self.toast {
            f.fill(Rect::new(r.x, r.y - 1, w, 1), BAD);
            f.text(r.x + 3, r.y - 1, r.x + w - 2, text, ground(), 0);
        }
    }
}
