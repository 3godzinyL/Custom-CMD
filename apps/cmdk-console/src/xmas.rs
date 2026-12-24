//! Tryb świąteczny: zimowa sceneria, śnieg, lampki, choinki i sanie. Wszystko jest nakładką na zwykły ekran:
//! nie zmienia układu, nie przyjmuje kliknięć i nie zasłania liter.
use crate::app::{App, Mode};
use crate::scene::raster::Raster;
use crate::scene::{smooth, span};
use crate::screen::{Cell, Frame, Rect};
use crate::theme::{card, ground, raised, Rgb, BULBS, SNOW};
use std::cell::RefCell;

/// Powtarzalne „losowanie”: ta sama liczba daje zawsze tę samą wartość 0–1.
pub fn chance(n: u32) -> f32 {
    let x = n.wrapping_mul(2654435761).wrapping_add(0x9E37_79B9).wrapping_mul(2246822519);
    ((x ^ x >> 15) & 0xffff) as f32 / 65535.0
}

/// Lampka numer `n`: kolor i to, jak mocno teraz świeci. Miga skokami, bo każda zmiana to dane dla konsoli.
pub fn bulb(n: i32, time: f32) -> Rgb {
    let c = BULBS[n.rem_euclid(BULBS.len() as i32) as usize];
    let beat = (time * 1.6 + chance(n as u32) * 3.0) as i32;
    c.lit(if beat % 3 == 0 { 0.38 } else { 1.12 })
}

// ── Sceneria za karuzelą ──

struct Sky { key: (i32, i32, i32, i32), px: Vec<Rgb> }

thread_local! {
    /// Krajobraz stoi w miejscu, więc liczymy go tylko po zmianie rozmiaru.
    static SKY: RefCell<Sky> = const { RefCell::new(Sky { key: (0, 0, 0, 0), px: vec![] }) };
}

/// Grzbiet wzgórza: przesunięcie w górę od horyzontu, w częściach wysokości sceny.
fn ridge(x: f32, seed: f32) -> f32 {
    0.5 + 0.28 * (x * 5.1 + seed).sin() + 0.16 * (x * 11.7 + seed * 2.3).sin() + 0.06 * (x * 29.0 + seed * 0.7).sin()
}

fn landscape(w: f32, floor: f32, height: f32, x: f32, y: f32) -> Rgb {
    let (rx, horizon) = (x / w, floor - height * 0.335);
    let night = ground();
    if y >= horizon {
        // Zamarznięte jezioro: najjaśniejsze w głębi, ku widzowi przechodzi w tło konsoli.
        let k = ((y - horizon) / (floor + height * 0.13 - horizon)).clamp(0.0, 1.0);
        let k = ((1.0 - k).powf(1.25) * 14.0).round() / 14.0;
        return night.mix(Rgb(108, 142, 196), k * 0.5);
    }
    let up = (horizon - y) / height;
    let near = ridge(rx, 1.3) * 0.115;
    if up < near {
        let top = up > near - 0.03;
        return if top { Rgb(150, 178, 218) } else { Rgb(78, 104, 152) };
    }
    // Las na dalszym wzgórzu: trójkątne świerki o różnych wysokościach.
    let far = ridge(rx, 4.4) * 0.17 + 0.03;
    let step = 5.0;
    let n = (x / step).floor();
    let tall = 0.075 + 0.10 * chance(n as u32 + 77);
    let tip = 1.0 - ((x / step).fract() - 0.5).abs() * 2.0;
    if up < far { return Rgb(38, 56, 98) }
    if up < far + tall * tip { return if tip > 0.75 && up > far + tall * 0.55 { Rgb(116, 140, 180) } else { Rgb(20, 52, 62) } }
    // Księżyc z kraterami i poświatą.
    let (mx, my) = ((x - w * 0.67) / 2.0, y - (horizon - height * 0.31));
    let d = (mx * mx + my * my).sqrt() / (height * 0.095).max(1.4);
    if d < 1.0 {
        let spot = |a: f32, b: f32, r: f32| ((mx / height * 13.0 - a).powi(2) + (my / height * 13.0 - b).powi(2)).sqrt() < r;
        return if spot(-0.35, -0.2, 0.25) || spot(0.3, 0.35, 0.2) { Rgb(214, 208, 176) } else { Rgb(250, 244, 214) };
    }
    let halo = ((1.0 - (d - 1.0) / 2.2).max(0.0) * 5.0).round() / 5.0;
    // Łuna nad horyzontem.
    let dusk = ((1.0 - up / 0.55).max(0.0) * 6.0).round() / 6.0;
    night.mix(Rgb(46, 72, 138), dusk * 0.42).mix(Rgb(170, 176, 190), halo * 0.22)
}

/// Rysuje krajobraz, gwiazdy, sanie i daleki śnieg w tle rastra. `show` to 0 przy otwartej liście.
pub fn backdrop(r: &mut Raster, floor: f32, height: f32, time: f32, show: f32) {
    if show < 0.02 { return }
    let (w, h) = r.size();
    let (cols, rows) = (w as f32 / 2.0, h as f32 / 4.0);
    let key = (w as i32, h as i32, (floor * 16.0) as i32, (height * 16.0) as i32);
    SKY.with_borrow_mut(|s| {
        if s.key != key {
            s.key = key;
            s.px = (0..w * h).map(|i| landscape(cols, floor, height, ((i % w) as f32 + 0.5) / 2.0, ((i / w) as f32 + 0.5) / 4.0)).collect();
        }
        r.backdrop(&s.px, show);
    });
    let horizon = floor - height * 0.335;
    let night = ground();
    for i in 0..(cols * height / 46.0) as u32 {
        let (x, y) = (chance(i * 3) * cols, chance(i * 3 + 1) * (horizon - height * 0.22));
        let beat = ((time * 0.7 + chance(i * 3 + 2) * 9.0) as i32) % 5;
        r.spark(x, y, if chance(i * 7) > 0.85 { '+' } else { '·' }, night.mix(Rgb(210, 222, 255), show * if beat == 0 { 0.95 } else { 0.5 }));
    }
    for i in 0..(cols * rows / 26.0) as u32 {
        let (x, y) = flake(i, time * 0.55, cols, rows);
        r.spark(x, y, '·', night.mix(SNOW, show * (0.5 + 0.35 * chance(i + 9))));
    }
    let mut dot = |x: f32, y: f32, c: Rgb, k: f32| r.dot(x, y, c, k * show);
    // Sanie przelatują co jakiś czas nad lasem.
    const EVERY: f32 = 34.0;
    let trip = (time - 5.0).rem_euclid(EVERY);
    if time > 5.0 && trip < 11.0 {
        let k = trip / 11.0;
        let width = SLEIGH[0].len() as f32;
        let x0 = -width + (cols + width * 1.4) * k;
        let y0 = (horizon - height * 0.50).max(1.2) + (trip * 1.3).sin() * 0.5;
        let gallop = (trip * 6.0) as usize % 2;
        for (y, row) in SLEIGH.iter().enumerate() {
            for (x, c) in row.bytes().enumerate() {
                let c = match c {
                    b'1' if gallop == 0 => Rgb(150, 98, 60),
                    b'2' if gallop == 1 => Rgb(150, 98, 60),
                    b'1' | b'2' => continue,
                    b'*' => Rgb(255, 90, 80),
                    c => match crate::scene::icons::ink(c) { Some(c) => c, None => continue },
                };
                let (px, py) = (x0 + x as f32, y0 + y as f32 / 2.0);
                for (a, b) in [(0.0, 0.0), (0.5, 0.0), (0.0, 0.25), (0.5, 0.25)] { dot(px + a, py + b, c, 1.0) }
            }
        }
        // Iskry za saniami gasną po drodze.
        for i in 0..26 {
            let far = i as f32 * 1.1 + chance(i) * 2.0;
            let y = y0 + 3.6 + (x0 - far).mul_add(0.21, 0.0).sin() * 0.7 + chance(i + 50) * 1.2;
            dot(x0 - far, y, BULBS[1], (1.0 - far / 30.0) * if (i + (time * 5.0) as u32) % 3 == 0 { 1.0 } else { 0.4 });
        }
    }
}

const SLEIGH: [&str; 10] = [
    "......rr................................................",
    ".....rrrrw....................n.n.........n.n.........n.",
    "....wwwww.....................nnn.........nnn.........nn",
    "....wttt.......................nnn.........nnn.........*",
    "....wwww...................nnnnnnnn....nnnnnnnn....nnnnn",
    "...rrwwrr...nn..ddddddddddnnnnnnn.ddddnnnnnnn.ddddnnnnnn",
    "y..rrrrrrr.nnnn............nnnnnn......nnnnnn......nnnnn",
    "yyrRRRRRRRRRRRy...y........1.21.2......1.21.2......1.21.",
    "..RRRRRRRRRRRR...yy.......1..21...2...1..21...2...1..21.",
    "yyyyyyyyyyyyyyyyyy......................................",
];

/// Położenie płatka: opada, kołysze się i wraca u góry w innym miejscu.
fn flake(i: u32, time: f32, w: f32, h: f32) -> (f32, f32) {
    let (a, b, c) = (chance(i * 5 + 1), chance(i * 5 + 2), chance(i * 5 + 3));
    let fall = b * (h + 3.0) + time * (2.4 + 3.4 * c);
    let lap = (fall / (h + 3.0)).floor();
    let x = chance(i * 5 + 4 + lap as u32 * 7919) * w + (time * (0.5 + a) + b * 6.0).sin() * 2.2 + time * 0.8;
    (x.rem_euclid(w.max(1.0)), fall - lap * (h + 3.0) - 1.5)
}

// ── Nakładki na gotowy ekran ──

fn blank(c: &Cell) -> bool {
    c.ch == ' ' && c.style == 0
}
fn art(c: &Cell) -> bool {
    matches!(c.ch, '▀' | '▄' | '▌' | '▐' | '▘' | '▝' | '▖' | '▗' | '▚')
}

/// Jeden piksel (pół wiersza). Liter nie rusza.
fn dot(f: &mut Frame, x: i32, y: i32, c: Rgb) {
    let Some(t) = f.at(x, y.div_euclid(2)) else { return };
    if t.ch != '▀' {
        if !blank(t) { return }
        *t = Cell { ch: '▀', fg: t.bg, ..Cell { bg: t.bg, ..Cell::default() } };
    }
    if y.rem_euclid(2) == 0 { t.fg = c } else { t.bg = c }
}

/// Czapa śniegu leżąca na górnej krawędzi wiersza `y`. `deep` (0–1) to ile już napadało.
pub fn pile(f: &mut Frame, x0: i32, x1: i32, y: i32, deep: f32) {
    // Napis i miejsce tuż obok zostają czyste.
    let free: Vec<bool> = (x0..x1).map(|x| (x - 2..=x + 2).all(|n| n < x0 || n >= x1 || f.at(n, y - 1).is_none_or(|c| blank(c)))).collect();
    for x in x0..x1 {
        if !free[(x - x0) as usize] { continue }
        let edge = ((x - x0).min(x1 - 1 - x) as f32 / 3.0).min(1.0);
        let bump = 0.55 + 0.45 * (x as f32 * 0.53 + y as f32).sin() * (x as f32 * 0.17).cos();
        let level = deep * edge * bump;
        if level > 0.12 { dot(f, x, y * 2 - 1, SNOW.mix(Rgb(176, 198, 228), 0.25 * (1.0 - bump))) }
        if level > 0.86 { dot(f, x, y * 2 - 2, SNOW) }
    }
}

/// Śnieg na kafelku: biała krawędź z nierównym brzegiem i sopelkami.
pub fn frost(f: &mut Frame, r: Rect, k: f32) {
    let snow = |x: i32, c: Rgb| c.mix(SNOW, k * (0.86 + 0.14 * chance(x as u32 + 5)));
    for x in r.x..r.x + r.w {
        let Some(c) = f.at(x, r.y) else { continue };
        let long = chance((x * 31) as u32) < 0.3;
        if blank(c) {
            let bg = c.bg;
            *c = Cell { ch: '▀', fg: snow(x, bg), bg: if long { snow(x, bg).mix(bg, 0.35) } else { bg }, ..Cell::default() };
        } else if c.ch == '▀' {
            c.fg = snow(x, c.fg);
        }
    }
}

/// Girlanda pod górnym paskiem: przewód z lampkami, które migają każda po swojemu.
fn garland(f: &mut Frame, from: i32, y: i32, time: f32, show: f32) {
    const SPAN: i32 = 16;
    for x in from..f.w {
        let u = (x % SPAN) as f32 / SPAN as f32 * 2.0 - 1.0;
        let py = y * 2 + ((1.0 - u * u) * 2.2).round() as i32;
        let base = ground();
        dot(f, x, py, base.mix(Rgb(34, 92, 58), show));
        if x % 4 == 2 {
            let c = base.mix(bulb(x / 4, time), show);
            dot(f, x, py + 1, c);
        }
    }
}

/// Lampki w pustej części jednowierszowego paska.
fn string(f: &mut Frame, y: i32, time: f32) {
    for x in (2..f.w - 2).step_by(3) {
        if !(x - 2..=x + 2).all(|n| f.at(n, y).is_some_and(|c| blank(c))) { continue }
        if let Some(c) = f.at(x, y) { *c = Cell { ch: '•', fg: bulb(x / 3, time), bg: c.bg, ..Cell::default() } }
    }
}

impl App {
    /// Czas dla dekoracji; przy ograniczonych animacjach wszystko stoi.
    pub fn frost_time(&self) -> f32 {
        if self.still() { 2.0 } else { self.time }
    }

    /// Ile śniegu już napadało na krawędzie (0–1).
    fn depth(&self) -> f32 {
        if self.still() { 0.8 } else { smooth(self.snowed / 14.0) }
    }

    /// Girlanda, zaspy i płatki. `head` to wiersz nagłówka CMD.
    pub fn decorate(&mut self, f: &mut Frame, stage: Rect, head: i32) {
        let (time, deep) = (self.frost_time(), self.depth());
        let show = span(self.intro, crate::scene::INTRO - 0.9, crate::scene::INTRO);
        let hub = self.open < 0.5;
        if head > 6 && show > 0.0 {
            // Na liście girlanda wisi obok tytułu, a nie na nim.
            let from = if self.open < 0.05 { 0 } else { 26 + crate::scene::title_width(&self.titles.1 .0) };
            garland(f, from, 1, time, show * if hub { 1.0 - span(self.open, 0.05, 0.3) } else { span(self.open, 0.7, 1.0) });
            pile(f, 0, f.w, head, deep * show);
        }
        if show > 0.9 { string(f, head, time) }
        if self.still() { return }

        // Płatki przed ekranem: na scenie zasłaniają przedmioty, wszędzie indziej omijają tekst.
        let quiet = self.term().is_some_and(|t| t.alternate());
        let ends: Vec<i32> = (0..f.h).map(|y| (0..f.w - 1).rev().find(|x| f.at(*x, y).is_some_and(|c| !blank(c))).map_or(0, |x| x + 3)).collect();
        let (w, h) = (f.w as f32, f.h as f32);
        for i in 0..(w * h / 62.0) as u32 {
            let (x, y) = flake(i + 4000, time, w, h);
            let (x, y) = (x as i32, y as i32);
            if y < 1 || y >= f.h { continue }
            let big = chance(i + 31);
            let glyph = if big > 0.86 { '*' } else if big > 0.45 { '•' } else { '·' };
            let front = hub && y < head && stage.has(x, y);
            if y > head {
                // W samym CMD śnieg pada tylko za końcem wiersza, a w programach pełnoekranowych wcale.
                if quiet || x < ends[y as usize] || x >= f.w - 2 { continue }
            } else if !front && !(x - 2..=x + 2).all(|n| f.at(n, y).is_some_and(|c| blank(c) && c.bg == ground())) {
                continue;
            }
            let calm = if y > head { 0.62 } else if front { 0.1 } else { 0.4 };
            let Some(c) = f.at(x, y) else { continue };
            if !(blank(c) || front && art(c)) { continue }
            let bg = if art(c) { c.fg.mix(c.bg, 0.5) } else { c.bg };
            *c = Cell { ch: glyph, fg: SNOW.mix(bg, calm), bg, ..Cell::default() };
        }
        // Życzenia podczas składania napisu.
        let wish = span(self.intro, 0.9, 1.4) * (1.0 - span(self.intro, 2.2, 2.6));
        if wish > 0.02 {
            let s = greeting();
            let x = (f.w - crate::screen::width(s)) / 2;
            f.text(x, f.h * 4 / 5, f.w, s, ground().mix(BULBS[1], wish), crate::screen::BOLD);
        }
    }

    /// Lampki w górnym pasku, narysowane po kartach i podpowiedziach.
    pub fn decorate_bar(&self, f: &mut Frame) {
        if self.intro > crate::scene::INTRO && self.mode != Mode::Page { string(f, 0, self.frost_time()) }
    }
}

/// Czego życzyć dzisiaj.
pub fn greeting() -> &'static str {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    match (t.wMonth, t.wDay) { (12, 27..) | (1, _) => "Szczęśliwego Nowego Roku!", _ => "Wesołych Świąt!" }
}

/// Zmiana wyglądu: nowy ekran zsuwa się z góry jak kurtyna śniegu. `old` to poprzedni obraz, `t` 0–1.
pub fn curtain(f: &mut Frame, old: &Frame, t: f32) {
    let (w, h) = (f.w, f.h);
    for x in 0..w {
        let wave = (x as f32 * 0.21).sin() * 1.6 + (x as f32 * 0.07 + 1.0).sin() * 2.4 + chance(x as u32) * 2.0;
        let edge = smooth(t) * (h as f32 + 14.0) - 8.0 + wave;
        for y in 0..h {
            let d = y as f32 - edge;
            let i = (y * w + x) as usize;
            if d > 0.0 { f.cells[i] = old.cells[i] }
            if d.abs() < 3.0 {
                let k = 1.0 - d.abs() / 3.0;
                if chance((x * 131 + y * 977) as u32) < k {
                    f.cells[i] = Cell { ch: if k > 0.6 { '*' } else { '·' }, fg: SNOW, bg: raised().mix(card(), 0.5), ..Cell::default() };
                }
            }
        }
    }
    f.cursor = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decorations_never_touch_letters() {
        let mut f = Frame::new(80, 12);
        for y in 0..12 { f.text(0, y, 80, "Zażółć gęślą jaźń, katalog C:\\Projekty", SNOW, 0); }
        let before: String = f.cells.iter().filter(|c| c.ch.is_alphabetic()).map(|c| c.ch).collect();
        garland(&mut f, 0, 1, 3.0, 1.0);
        pile(&mut f, 0, 80, 6, 1.0);
        string(&mut f, 8, 3.0);
        frost(&mut f, Rect::new(0, 9, 80, 2), 1.0);
        let after: String = f.cells.iter().filter(|c| c.ch.is_alphabetic()).map(|c| c.ch).collect();
        assert_eq!(before, after);
        assert!(f.cells.iter().any(|c| c.ch == '•') && f.cells.iter().any(|c| c.ch == '▀'));
    }

    #[test]
    fn curtain_ends_on_the_new_screen() {
        let (mut f, mut old) = (Frame::new(60, 20), Frame::new(60, 20));
        old.fill(Rect::new(0, 0, 60, 20), SNOW);
        let new = f.clone();
        curtain(&mut f, &old, 0.0);
        assert!(f.cells.iter().filter(|c| c.bg == SNOW).count() > 1000);
        f = new.clone();
        curtain(&mut f, &old, 1.0);
        assert_eq!(f.cells, new.cells);
    }

    #[test]
    fn flakes_stay_on_the_screen() {
        for i in 0..500 {
            let (x, y) = flake(i, i as f32 * 13.7, 120.0, 30.0);
            assert!((0.0..120.0).contains(&x) && (-2.0..33.0).contains(&y), "{x} {y}");
        }
        assert!(SLEIGH.iter().all(|r| r.len() == SLEIGH[0].len()));
    }
}
