//! Półka pod karuzelą: zawartość wybranej sekcji widoczna od razu, jako kafelki albo krótka lista poleceń.
use crate::app::{Act, App, Hit, Mode};
use crate::page::{Row, Tone};
use crate::pages::Kind;
use crate::scene::{icons, smooth};
use crate::screen::{fit, width, Frame, Rect, BOLD};
use crate::theme::{card, Rgb, Section, ground, BRIGHT, DIM, FAINT, raised, TEXT};

pub const TILE: i32 = 16;

/// Ile kafelków mieści się obok siebie, z miejscem na strzałki po bokach.
fn columns(w: i32) -> usize {
    ((w - 8 + 1) / (TILE + 1)).max(1) as usize
}

impl App {
    /// Liczba pozycji: wpisy i kafelek „wszystko”.
    fn shelf_len(&self, s: Section) -> usize {
        match (s, self.shelves.get(s.index()).map_or(0, |x| x.rows.len())) {
            (_, 0) => 0,
            (Section::Commands, n) => n.min(self.shelf_rows.max(1)),
            (_, n) => n + 1,
        }
    }
    fn shelf_row(&self, s: Section, i: usize) -> Option<&Row> {
        self.shelves.get(s.index())?.rows.get(i)
    }

    /// Pierwszy kafelek Projektów to „Dodaj katalog”, więc zaznaczenie zaczyna od drugiego, o ile jest.
    pub fn install_shelves(&mut self, s: Vec<crate::pages::Shelf>) {
        let i = Section::Projects.index();
        let count = |s: &[crate::pages::Shelf]| s.get(i).map_or(0, |x| x.rows.len());
        if count(&self.shelves) < 2 { self.picks[i] = (count(&s) > 1) as usize }
        self.shelves = s;
    }

    pub fn shelf_focus(&mut self) -> bool {
        let s = self.ring.selected();
        let n = self.shelf_len(s);
        if n == 0 { return false }
        self.focus = true;
        self.picks[s.index()] = self.picks[s.index()].min(n - 1);
        true
    }
    /// Zwraca fałsz, gdy nie ma dokąd iść.
    pub fn shelf_step(&mut self, by: i32) -> bool {
        let s = self.ring.selected();
        let to = self.picks[s.index()] as i32 + by;
        if to < 0 || to >= self.shelf_len(s) as i32 { return false }
        self.picks[s.index()] = to as usize;
        true
    }
    pub fn shelf_slide(&mut self, by: i32) {
        let s = self.ring.selected().index();
        let max = self.shelf_len(self.ring.selected()).saturating_sub(columns(self.size.0)) as i32;
        self.slides[s].0 = (self.slides[s].0 as i32 + by).clamp(0, max) as usize;
        // Zaznaczenie zostaje w widocznej części, inaczej półka wróciłaby do niego.
        self.picks[s] = self.picks[s].clamp(self.slides[s].0, self.slides[s].0 + columns(self.size.0) - 1);
    }

    pub fn shelf_enter(&mut self, i: usize, click: bool) {
        let s = self.ring.selected();
        self.picks[s.index()] = i;
        let Some(r) = self.shelf_row(s, i) else { return self.open_page(Kind::Section(s)) };
        let (id, act) = (r.id.clone(), r.enter.clone().unwrap_or(Act::Expand));
        let peek = r.peek && (click || s != Section::Commands) || matches!(act, Act::Expand | Act::Sure(_));
        if peek {
            self.open_page(Kind::Section(s));
            if let Some(p) = self.page() { p.want = Some(id) }
        } else {
            self.act(act);
        }
    }

    /// Zdanie nad półką: o wskazanym wpisie, a bez wskazania o całej sekcji.
    pub fn caption(&self) -> String {
        let s = self.ring.selected();
        let pointed = match self.under { Hit::Tile(i) => Some(i), _ => self.focus.then_some(self.picks[s.index()]) };
        match pointed.map(|i| self.shelf_row(s, i)) {
            Some(Some(r)) if !r.tip.is_empty() => r.tip.clone(),
            Some(None) => "Pełna lista z wyszukiwaniem, filtrami i dodatkowymi czynnościami.".into(),
            _ => self.shelves.get(s.index()).map(|x| x.caption.clone()).unwrap_or_default(),
        }
    }

    pub fn draw_shelf(&mut self, f: &mut Frame, area: Rect, show: f32) {
        let s = self.ring.selected();
        self.shelf_rows = area.h.max(1) as usize;
        if s == Section::Terminal || area.h < 2 { return }
        let ink = |c: Rgb| ground().mix(c, show);
        let Some(shelf) = self.shelves.get(s.index()) else { return };
        if shelf.rows.is_empty() {
            let t = fit(&shelf.empty, area.w - 6, false);
            f.text(area.x + (area.w - width(&t)) / 2, area.y + area.h / 2, area.x + area.w, &t, ink(DIM), 0);
            return;
        }
        if s == Section::Commands { self.command_rows(f, area, show) } else { self.tiles(f, area, show) }
    }

    /// Pozycja wjeżdża z dołu z opóźnieniem zależnym od miejsca w rzędzie.
    fn arrival(&self, place: usize) -> f32 {
        if self.still() { 1.0 } else { smooth((self.deal - 0.12 - place as f32 * 0.045) / 0.26) }
    }

    fn command_rows(&mut self, f: &mut Frame, area: Rect, show: f32) {
        let s = Section::Commands;
        let hue = s.hue();
        let w = (area.w - 6).min(116);
        let x0 = area.x + (area.w - w) / 2;
        let live = self.mode == Mode::Hub;
        let mut hits = vec![];
        for (i, r) in self.shelves[s.index()].rows.iter().take(area.h as usize).enumerate() {
            let k = self.arrival(i) * show;
            let line = Rect::new(x0, area.y + i as i32, w, 1);
            let hover = live && line.has(self.mouse.0, self.mouse.1);
            let on = self.focus && live && self.picks[s.index()] == i;
            let bg = if on { hue } else if hover { FAINT.mix(ground(), 0.4) } else if i % 2 == 0 { card() } else { ground() };
            f.fill(line, ground().mix(bg, k));
            let color = |t: Tone| ground().mix(if on { if t == Tone::Dim { hue.mix(ground(), 0.72) } else { ground() } } else { t.rgb(hue) }, k);
            let (x, y, mut end) = (line.x + 2, line.y, line.x + w - 1);
            for m in r.meta.iter().rev() {
                f.text(end - width(&m.text), y, end, &m.text, color(m.tone), 0);
                end -= width(&m.text).max(m.pad) + 2;
            }
            let mut x = f.text(x, y, end, ">", color(Tone::Hue), 0) + 1;
            for m in &r.main { x = f.text(x, y, end, &fit(&m.text, end - x, false), color(m.tone), if m.bold { BOLD } else { 0 }) + 1; }
            hits.push((line, Hit::Tile(i)));
        }
        if live { self.hits.extend(hits) }
    }

    fn tiles(&mut self, f: &mut Frame, area: Rect, show: f32) {
        let s = self.ring.selected();
        let (hue, n, fits) = (s.hue(), self.shelf_len(s), columns(area.w));
        let live = self.mode == Mode::Hub;
        let pick = self.picks[s.index()].min(n - 1);
        let shown = n.min(fits);
        let wide = shown as i32 * (TILE + 1) - 1;
        let view = Rect::new(area.x + (area.w - wide) / 2, area.y, wide, area.h);
        // Wybrany kafelek jest zawsze widoczny.
        let slide = &mut self.slides[s.index()];
        slide.0 = slide.0.min(n - shown);
        if self.focus { slide.0 = slide.0.clamp((pick + 1).saturating_sub(shown), pick) }
        let (first, at) = (slide.0, slide.1);

        let mut hits = vec![];
        for i in 0..n {
            let x = view.x + ((i as f32 - at) * (TILE + 1) as f32).round() as i32;
            if x + TILE <= view.x || x >= view.x + view.w { continue }
            let k = self.arrival(i.saturating_sub(first)) * show;
            // Przesunięcie w połówkach wiersza.
            let down = ((1.0 - self.arrival(i.saturating_sub(first))) * 7.0).round() as i32;
            let r = Rect::new(x.max(view.x), area.y + (down + 1) / 2, (x + TILE).min(view.x + view.w) - x.max(view.x), area.h - (down + 1) / 2);
            if r.h < 1 { continue }
            let hover = live && Rect::new(r.x, area.y, r.w, area.h).has(self.mouse.0, self.mouse.1);
            let on = self.focus && live && i == pick;
            let bg = ground().mix(if on { hue.mix(ground(), 0.72) } else if hover { raised().mix(TEXT, 0.06) } else { card() }, k);
            f.fill(r, bg);
            let row = self.shelf_row(s, i);
            let cold = crate::theme::festive() && down == 0;
            let dim = row.is_some_and(|r| r.dim);
            let names = if area.h >= 7 {
                let art = row.map_or_else(|| icons::get("more"), |r| r.icon);
                let lift = if on || hover { 0 } else { 1 };
                let pad = if area.h >= 9 { lift } else { 0 };
                if let Some(a) = art { icons::paint(f, r, x + (TILE - 12) / 2, area.y * 2 + pad + down, a, bg, k * if dim { 0.35 } else if on || hover { 1.0 } else { 0.9 }) }
                area.y + if area.h >= 9 { 7 } else { 6 }
            } else {
                area.y
            } + down / 2;
            let name = row.map_or("Pokaż wszystko", |r| if r.short.is_empty() { r.main.iter().find(|m| m.bold).map_or("", |m| m.text.as_str()) } else { r.short });
            let whole = x >= view.x && x + TILE <= view.x + view.w;
            if whole && names < area.y + area.h {
                let t = fit(name, TILE - 2, false);
                if on { f.fill(Rect::new(x, names, TILE, 1), ink(hue, k)) }
                f.text(x + (TILE - width(&t)) / 2, names, x + TILE, &t, if on { ground() } else { ink(if dim { DIM } else { BRIGHT }, k) }, BOLD);
            }
            if let (true, Some((note, tone))) = (whole && names + 1 < area.y + area.h, row.map(|r| &r.tag)) {
                let t = fit(note, TILE - 2, false);
                f.text(x + (TILE - width(&t)) / 2, names + 1, x + TILE, &t, bg.mix(tone.unwrap_or(Tone::Hue).rgb(hue), k), 0);
            }
            if cold { crate::xmas::frost(f, Rect::new(r.x, r.y, r.w, 1), k) }
            hits.push((Rect::new(r.x, area.y, r.w, area.h), Hit::Tile(i)));
        }
        // Strzałki po bokach, gdy coś się nie mieści.
        for (x, by, ch, more) in [(view.x - 3, -1, '◄', first > 0), (view.x + view.w, 1, '►', first + shown < n)] {
            if !more { continue }
            let r = Rect::new(x, area.y, 3, area.h);
            let hover = live && r.has(self.mouse.0, self.mouse.1);
            if hover { f.fill(r, ink(raised(), show)) }
            let bg = if hover { raised() } else { ground() };
            f.put(x + 1, area.y + area.h / 2, ch, ink(if hover { hue } else { TEXT }, show), ink(bg, show));
            hits.push((r, Hit::Slide(by)));
        }
        if live { self.hits.extend(hits) }
    }

    pub fn step_shelf(&mut self, dt: f32) {
        self.deal += dt;
        let still = self.still();
        for (goal, at) in &mut self.slides {
            let gap = *goal as f32 - *at;
            *at = if still || gap.abs() < 0.01 { *goal as f32 } else { *at + gap * (1.0 - (-14.0 * dt).exp()) };
        }
    }
}

fn ink(c: Rgb, k: f32) -> Rgb {
    ground().mix(c, k)
}
