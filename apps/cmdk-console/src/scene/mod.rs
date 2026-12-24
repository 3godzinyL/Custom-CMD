//! Karuzela: pierścień przedmiotów, jego fizyka, animacja startowa i wielkie tytuły.
pub mod font;
pub mod icons;
mod models;
pub mod raster;
pub mod vanish;

use crate::screen::{Frame, Rect};
use crate::theme::{festive, ground, Rgb, Section, SNOW};
use models::Voxel;
use raster::{Camera, Pose, Raster};
use std::f32::consts::{PI, TAU};

/// Sekundy do samoczynnego przejścia i do wznowienia go po ruchu użytkownika.
pub const STEP: f32 = 6.0;
const REST: f32 = 9.0;

pub struct Ring {
    /// Położenie w jednostkach pozycji; całkowite = przedmiot na wprost.
    pub pos: f32,
    vel: f32,
    /// Nie zawija się, żeby pierścień zawsze jechał krótszą drogą.
    pub target: i32,
    /// Ile z bieżącego odcinka już minęło (0–1); ujemne = przerwa po ruchu użytkownika.
    pub clock: f32,
    /// Obrót przedmiotu wokół osi po wybraniu.
    spin: f32,
    pub dragging: bool,
}

impl Ring {
    pub fn new(at: Section) -> Self {
        let i = at.index() as i32;
        Self { pos: i as f32, vel: 0.0, target: i, clock: 0.0, spin: 0.0, dragging: false }
    }
    pub fn selected(&self) -> Section {
        Section::at(self.target)
    }
    pub fn turn(&mut self, by: i32) {
        self.target += by;
        self.spin = TAU * by.signum() as f32;
        self.clock = 0.0;
    }
    /// Krótszą drogą do wskazanej pozycji.
    pub fn go(&mut self, s: Section) {
        let n = Section::COUNT as i32;
        let d = (s.index() as i32 - self.target).rem_euclid(n);
        let d = if d > n / 2 { d - n } else { d };
        if d != 0 { self.turn(d) }
    }
    /// Obrót w miejscu: przedmiot zmienił wygląd.
    pub fn flip(&mut self) {
        self.spin = TAU;
    }
    /// Użytkownik działa sam: karuzela czeka.
    pub fn touch(&mut self) {
        self.clock = -REST / STEP;
    }
    pub fn drag(&mut self, by: f32) {
        self.dragging = true;
        self.pos -= by;
        self.vel = 0.0;
        self.target = self.pos.round() as i32;
    }
    /// Czy obraz jeszcze się porusza (poza spokojnym kołysaniem).
    pub fn step(&mut self, dt: f32, auto: bool, still: bool) {
        if auto && !self.dragging {
            self.clock += dt / STEP;
            if self.clock >= 1.0 { self.turn(1) }
        }
        if still {
            (self.pos, self.vel, self.spin) = (self.target as f32, 0.0, 0.0);
            return;
        }
        // Sprężyna z lekkim przeskokiem; krótkie kroki trzymają ją stabilną przy niskiej liczbie klatek.
        let n = (dt / 0.008).ceil().max(1.0);
        for _ in 0..n as i32 {
            let h = dt / n;
            if !self.dragging {
                self.vel += ((self.target as f32 - self.pos) * 46.0 - self.vel * 10.5) * h;
                self.pos += self.vel * h;
            }
            self.spin *= 1.0 - (3.4 * h).min(1.0);
        }
    }
    pub fn settled(&self) -> bool {
        (self.pos - self.target as f32).abs() < 0.02 && self.vel.abs() < 0.05
    }
}

pub struct View {
    /// 0 = karuzela na cały ekran, 1 = mały przedmiot w nagłówku listy.
    pub open: f32,
    pub time: f32,
    pub still: bool,
    pub hover: Option<Section>,
    pub quadrants: bool,
    /// Czas od startu programu; animacja startowa trwa do [`INTRO`].
    pub intro: f32,
    /// Ikona wybranego wpisu; przy otwartej liście zastępuje przedmiot sekcji.
    pub emblem: Option<&'static icons::Art>,
}

/// Gdzie na ekranie stoi który przedmiot, od najdalszego.
pub type Spots = Vec<(Section, Rect)>;

pub const INTRO: f32 = 3.3;
/// Jak daleko w bok, po uwzględnieniu perspektywy, sięga sąsiad wybranego przedmiotu (część promienia).
const SIDE: f32 = 0.626;

/// Odchylenie od środka dla przedmiotu o `u` pozycji dalej. Zwykły okrąg chowałby drugi przedmiot za pierwszym,
/// więc dalsze wracają ku środkowi szybciej i widać wszystkie.
fn aside(u: f32) -> f32 {
    let far = Section::COUNT as f32 / 2.0;
    let n = far * 2.0;
    let u = (u + far).rem_euclid(n) - far;
    let d = u.abs();
    SIDE * u.signum() * if d < 1.0 { (d * PI / 2.0).sin() } else { (1.0 - (d - 1.0) / (far - 1.0)).max(0.0).powf(0.8) }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// Odcinek czasu [a, b] jako 0–1 z miękkim początkiem i końcem.
pub fn span(t: f32, a: f32, b: f32) -> f32 {
    smooth((t - a) / (b - a))
}

/// `stage` to miejsce karuzeli przy open = 0, `corner` miejsce małego przedmiotu przy open = 1.
pub fn draw(f: &mut Frame, ring: &Ring, view: &View, stage: Rect, corner: Rect) -> Spots {
    let o = view.open;
    let mix = |a: i32, b: i32| lerp(a as f32, b as f32, o);
    let intro = if view.still { 1.0 } else { span(view.intro, 2.1, INTRO) };
    // Animacja startowa ma dla siebie całe okno, później scena mieści się nad tytułem.
    let full = if intro < 1.0 { Rect::new(0, 0, f.w, f.h) } else { Rect::new(0, stage.y.min(corner.y), f.w, mix(stage.h, corner.h).ceil() as i32) };
    if full.h < 3 {
        return vec![];
    }
    let mut r = Raster::new(full.w, full.h);

    let height = mix(stage.h, corner.h);
    // Podłoga, na której stoją przedmioty; pod nią mieści się odbicie.
    let floor = mix(stage.y, corner.y) - full.y as f32 + height * lerp(0.86, 0.93, o);
    let zoom = height * 2.0 * lerp(0.785, 0.86, o) / 17.0;
    let cam = Camera { cx: mix(stage.x * 2 + stage.w, corner.x * 2 + corner.w) / 2.0, cy: floor, zoom, dist: 64.0, pitch: 0.17 };
    // Pierścień rozciągamy do szerokości okna, ale nie bardziej, niż mieszczą się boczne przedmioty.
    let radius = 42.0;
    let stretch = ((stage.w as f32 * if festive() { 0.33 } else { 0.375 }) / (radius * SIDE * zoom)).clamp(0.4, 1.9);

    let frost = if view.still { 2.0 } else { view.time };
    if festive() {
        crate::xmas::backdrop(&mut r, floor, height, frost, (1.0 - o) * if view.still { 1.0 } else { span(view.intro, 0.1, 1.1) });
    }
    let near = Section::at(ring.pos.round() as i32);
    let off = (ring.pos - ring.pos.round()).abs();
    let hue = near.hue();
    r.glow(cam.cx, floor + 0.2, 34.0 * zoom / 2.0 + 6.0, height * 0.20, hue, (0.26 - off * 0.3).max(0.0) * intro * lerp(1.0, 0.55, o));

    let mut items: Vec<(f32, Section, f32)> = Section::ALL.iter().map(|s| {
        let a = (s.index() as f32 - ring.pos) / Section::COUNT as f32 * TAU;
        (a.cos(), *s, a)
    }).collect();
    items.sort_by(|a, b| a.0.total_cmp(&b.0));

    // Dwie choinki po bokach sceny wyrastają, gdy przedmioty dolatują na miejsca.
    let grown = if festive() { (1.0 - o) * if view.still { 1.0 } else { span(view.intro, 2.2, INTRO + 0.5) } } else { 0.0 };
    if grown > 0.02 {
        let voxels = models::tree(frost);
        for (side, depth, size) in [(-1.0, 26.0, 0.80), (1.0, 38.0, 0.86)] {
            let size = size * smooth(grown);
            let x = side * stage.w as f32 * 0.445 / zoom * (cam.dist + depth) / cam.dist;
            let mut pose = Pose::new([x, 11.0 * size, depth], size, if view.still { 0.3 } else { frost * 0.22 * side }, 0.0, 0.0);
            pose.bright = 0.92;
            for v in &voxels {
                let p = pose.point(v.at);
                r.cube(&cam, &pose, p, v.color, v.faces, false);
                if v.at[1] < -3.0 { r.cube(&cam, &pose, p, v.color, v.faces, true) }
            }
        }
    }

    let mut spots = vec![];
    let mut flying: Vec<(Pose, Voxel)> = vec![];
    for (cos, s, a) in items {
        let front = smooth((cos - 0.65) / 0.35);
        // Przy otwartej liście zostaje tylko przedmiot z przodu.
        let alpha = lerp(1.0, front, o);
        if alpha < 0.02 {
            continue;
        }
        let phase = s.index() as f32 * 1.7;
        let emblem = view.emblem.filter(|_| s == ring.selected() && o > 0.5);
        let shown = emblem.is_some();
        let (sway, bob, roll) = if view.still {
            (0.42, 0.0, 0.0)
        } else {
            (0.42 + 0.34 * (view.time * 0.9 + phase).sin(), 0.45 * (view.time * 1.6 + phase).sin(), if s == Section::Settings && !shown && !festive() { view.time * 0.7 } else { 0.0 })
        };
        // Kostka języków obraca się bez przerwy, żeby pokazać wszystkie ściany.
        let sway = if s == Section::Tools && !shown && !view.still { view.time * 0.8 } else { sway };
        let yaw = lerp(-a.sin() * 0.5, sway, if s == Section::Tools { 1.0 } else { front }) + if s == ring.selected() { ring.spin } else { 0.0 };
        let scale = lerp(0.82, 1.0, front) * match s { Section::Tools if !shown => 0.84, Section::Settings if !shown => 0.9, Section::Agents if !shown && festive() => 0.86, _ if shown => 1.0, Section::Actions | Section::Commands => 0.94, _ => 1.0 };
        let depth = radius * (1.0 - cos);
        let at = [aside(s.index() as f32 - ring.pos) * radius * stretch * (cam.dist + depth) / cam.dist, 9.2 * scale + bob * front + lerp(0.0, 0.4, front), depth];
        let mut pose = Pose::new(at, scale, yaw, 0.0, roll);
        let hovered = view.hover == Some(s) && front < 0.9;
        pose.bright = lerp(0.34, 1.0, ((1.0 + cos) / 2.0).powf(1.5)) + if hovered { 0.3 } else { 0.0 };
        pose.alpha = alpha;
        let voxels = match emblem { Some(a) => models::icon(a), None => models::build(s, if view.still { 1.2 } else { view.time }) };
        if intro < 1.0 {
            flying.extend(voxels.into_iter().map(|v| (Pose { at: pose.at, axes: pose.axes, bright: pose.bright, alpha: 1.0 }, v)));
            continue;
        }
        for v in &voxels {
            let p = pose.point(v.at);
            r.cube(&cam, &pose, p, v.color, v.faces, false);
            r.cube(&cam, &pose, p, v.color, v.faces, true);
        }
        let (l, _, inv) = cam.project([at[0] - 8.0 * scale, at[1], at[2]]);
        let (x2, _, _) = cam.project([at[0] + 8.0 * scale, at[1], at[2]]);
        let (_, top, _) = cam.project([at[0], at[1] + 7.5 * scale, at[2]]);
        let (_, bottom, _) = cam.project([at[0], at[1] - 7.5 * scale, at[2]]);
        if inv > 0.0 {
            spots.push((s, Rect::new(l as i32, full.y + top as i32, (x2 - l) as i32 + 1, (bottom - top) as i32 + 1)));
        }
    }
    if !flying.is_empty() {
        fly(&mut r, &cam, &flying, view.intro, full);
    }
    r.blit(f, full, view.quadrants);
    spots
}

/// Animacja startowa: chmura wokseli składa się w napis CMDK, a potem rozpada na przedmioty karuzeli.
fn fly(r: &mut Raster, cam: &Camera, voxels: &[(Pose, Voxel)], t: f32, full: Rect) {
    let (px, w) = font::pixels("CMDK");
    // Napis zajmuje około dwóch trzecich okna, w jednostkach świata.
    let size = (full.w as f32 * 0.62 / w as f32).min(full.h as f32 * 2.0 * 0.5 / 7.0) / cam.zoom;
    let mid = (cam.cy - full.h as f32 * 0.5) * 2.0 / cam.zoom;
    let turn = (1.0 - span(t, 0.5, 1.7)) * 1.1 + 0.16 * (t * 1.4).sin();
    let logo = Pose::new([0.0, mid, 0.0], 1.0, turn, 0.0, 0.0);
    for (i, (pose, v)) in voxels.iter().enumerate() {
        // Stałe „losowanie”: ten sam woksel ma w każdej klatce tę samą drogę.
        let rnd = |k: u32| {
            let x = (i as u32).wrapping_mul(2654435761).wrapping_add(k.wrapping_mul(40503)).wrapping_mul(2246822519);
            ((x ^ x >> 15) & 0xffff) as f32 / 65535.0
        };
        // Kolejne woksele obchodzą wszystkie piksele napisu, więc wypełniają go równo.
        let (gx, gy) = px[i % px.len()];
        let k = i / px.len();
        let part = size / 2.0;
        let sub = [(k % 2) as f32 - 0.5, (k / 2 % 2) as f32 - 0.5, (k / 4 % 3) as f32 - 1.0];
        let logo_at = logo.point([(gx as f32 + 0.5 - w as f32 / 2.0) * size + sub[0] * part, (5.5 - gy as f32) * size + sub[1] * part, sub[2] * part]);
        let far = {
            let (a, b) = (rnd(1) * TAU, rnd(2) * PI);
            let d = 90.0 + rnd(3) * 120.0;
            [a.cos() * b.sin() * d * 1.6, mid + b.cos() * d * 0.7, a.sin() * b.sin() * d]
        };
        let gather = span(t, 0.15 + rnd(4) * 0.55, 0.95 + rnd(4) * 0.55);
        let wait = (gx as f32 / w as f32) * 0.45 + rnd(5) * 0.25;
        let part_ways = span(t, 1.95 + wait, 2.6 + wait);
        let home = pose.point(v.at);
        let mut at = [0.0; 3];
        for a in 0..3 {
            at[a] = lerp(lerp(far[a], logo_at[a], gather), home[a], part_ways);
        }
        // Łuk zamiast prostej: woksele wznoszą się w drodze na miejsce.
        let arc = (part_ways * PI).sin();
        at[1] += arc * (6.0 + 12.0 * rnd(6));
        at[2] -= arc * 14.0 * rnd(7);
        let edge = lerp(part * 1.02, dotlen(pose.axes[0]) * 2.0, part_ways) * lerp(0.6, 1.0, gather);
        let spin = (1.0 - gather) * 5.0 * (rnd(8) - 0.5) + arc * 5.0 * (rnd(9) - 0.5);
        let mut p = Pose::new(at, edge, lerp(turn, 0.0, part_ways) + spin, spin * 0.7, 0.0);
        if part_ways > 0.98 {
            p.axes = pose.axes;
        }
        p.bright = lerp(lerp(0.25, 1.05, gather), pose.bright, part_ways);
        // Napis przechodzi przez kolory wszystkich sekcji, od lewej do prawej.
        let band = Section::at((gx * Section::COUNT as i32 / w).min(Section::COUNT as i32 - 1)).hue();
        let logo_color = Rgb(204, 204, 204).mix(band, span(t, 1.0 + wait * 0.8, 1.6 + wait * 0.8));
        let color = logo_color.mix(v.color, part_ways);
        r.cube(cam, &p, at, color, 63, false);
        if part_ways > 0.6 && at[1] > 0.0 {
            p.bright *= (part_ways - 0.6) / 0.4;
            r.cube(cam, &p, at, color, v.faces, true);
        }
    }
}

fn dotlen(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// Szerokość wielkiego napisu w kolumnach.
pub fn title_width(text: &str) -> i32 {
    font::pixels(text).1
}
pub const TITLE_ROWS: i32 = 5;

/// Napis, jego kolor i pierwsza kolumna.
pub type Title<'a> = (&'a str, Rgb, i32);

/// Wielki tytuł. `t` prowadzi zmianę: stare piksele opadają, nowe wpadają od góry, kolumna po kolumnie.
pub fn title(f: &mut Frame, r: Rect, old: Option<Title>, new: Title, t: f32) {
    let h = TITLE_ROWS * 2;
    let mut px = vec![ground(); (r.w * h).max(0) as usize];
    let mut put = |x: i32, y: f32, c: Rgb| {
        let y = y.round() as i32;
        if x >= 0 && x < r.w && y >= 0 && y < h {
            px[(y * r.w + x) as usize] = c;
        }
    };
    let mut draw = |(text, hue, left): Title, arriving: bool| {
        let (dots, w) = font::pixels(text);
        for (x, y) in dots {
            let jitter = ((x * 7 + y * 13) % 5) as f32 * 0.03;
            let delay = x as f32 / w.max(1) as f32 * 0.4 + jitter;
            let k = ((t - delay) / 0.42).clamp(0.0, 1.0);
            let y = y as f32;
            if arriving {
                let missing = 1.0 - k;
                if k > 0.0 { put(x + left, y - missing * missing * 14.0, ground().mix(hue, 0.25 + 0.75 * k)) }
            } else if k < 1.0 {
                put(x + left, y + k * k * 14.0, hue.mix(ground(), k));
            }
        }
    };
    if let Some(old) = old.filter(|_| t < 1.0) {
        draw(old, false);
    }
    draw(new, true);
    // Śnieg osiada na gotowych literach.
    let snow = if festive() { span(t, 0.7, 1.0) } else { 0.0 };
    for x in (0..r.w).filter(|_| snow > 0.0) {
        if let Some(y) = (1..h).find(|y| px[(y * r.w + x) as usize] != ground()) { px[((y - 1) * r.w + x) as usize] = ground().mix(SNOW, snow) }
    }
    for y in 0..TITLE_ROWS {
        for x in 0..r.w {
            let (a, b) = (px[(y * 2 * r.w + x) as usize], px[((y * 2 + 1) * r.w + x) as usize]);
            if a == ground() && b == ground() { continue }
            let (ch, fg, bg) = if a == b { (' ', a, a) } else { ('▀', a, b) };
            f.put(r.x + x, r.y + y, ch, fg, bg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_moves_by_itself_and_waits_after_input() {
        let mut r = Ring::new(Section::Terminal);
        for _ in 0..((STEP * 30.0) as i32 + 2) { r.step(1.0 / 30.0, true, false) }
        assert_eq!(r.selected(), Section::Commands);
        r.touch();
        for _ in 0..(REST * 30.0) as i32 { r.step(1.0 / 30.0, true, false) }
        assert_eq!(r.selected(), Section::Commands);
        for _ in 0..(STEP * 30.0) as i32 + 3 { r.step(1.0 / 30.0, true, false) }
        assert_eq!(r.selected(), Section::Projects);
    }

    #[test]
    fn ring_takes_the_shorter_way() {
        let mut r = Ring::new(Section::Terminal);
        r.go(Section::Actions);
        assert_eq!(r.target, -2);
        for _ in 0..200 { r.step(0.02, false, false) }
        assert!(r.settled());
        assert_eq!(r.selected(), Section::Actions);
    }
}
