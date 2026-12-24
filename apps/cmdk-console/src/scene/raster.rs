//! Mały renderer programowy: ściany z buforem głębi, a potem zamiana próbek na znaki blokowe.
use crate::screen::{Cell, Frame, Rect};
use crate::theme::{Rgb, ground};

type V3 = [f32; 3];

/// Komórka znakowa ma proporcje 1:2, więc próbka 0,5×0,5 daje 2×4 na komórkę.
const SX: usize = 2;
const SY: usize = 4;

pub struct Camera {
    /// Środek obrazu w komórkach.
    pub cx: f32,
    pub cy: f32,
    /// Ile szerokości komórki ma jeden woksel w odległości `dist`.
    pub zoom: f32,
    pub dist: f32,
    pub pitch: f32,
}

impl Camera {
    /// Punkt świata → (kolumna, wiersz, 1/głębia).
    pub fn project(&self, p: V3) -> (f32, f32, f32) {
        let (s, c) = self.pitch.sin_cos();
        let (y, z) = (p[1] * c + p[2] * s, p[2] * c - p[1] * s);
        let inv = 1.0 / (self.dist + z).max(1.0);
        let f = self.zoom * self.dist * inv;
        (self.cx + p[0] * f, self.cy - y * f / 2.0, inv)
    }
}

pub struct Raster { w: usize, h: usize, color: Vec<Rgb>, floor: Vec<Rgb>, depth: Vec<f32>, sparks: Vec<(f32, f32, char, Rgb)> }

/// Osie przedmiotu już przemnożone przez skalę (połowa krawędzi woksela).
pub struct Pose { pub at: V3, pub axes: [V3; 3], pub bright: f32, pub alpha: f32 }

impl Pose {
    pub fn new(at: V3, scale: f32, yaw: f32, tilt: f32, roll: f32) -> Self {
        let ((sy, cy), (st, ct), (sr, cr)) = (yaw.sin_cos(), tilt.sin_cos(), roll.sin_cos());
        let turn = |v: V3| {
            let v = [v[0] * cr - v[1] * sr, v[0] * sr + v[1] * cr, v[2]];
            let v = [v[0], v[1] * ct - v[2] * st, v[1] * st + v[2] * ct];
            [v[0] * cy + v[2] * sy, v[1], v[2] * cy - v[0] * sy]
        };
        let h = scale / 2.0;
        Self { at, axes: [turn([h, 0.0, 0.0]), turn([0.0, h, 0.0]), turn([0.0, 0.0, h])], bright: 1.0, alpha: 1.0 }
    }
    pub fn point(&self, v: V3) -> V3 {
        let k = |i: usize| self.at[i] + 2.0 * (v[0] * self.axes[0][i] + v[1] * self.axes[1][i] + v[2] * self.axes[2][i]);
        [k(0), k(1), k(2)]
    }
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Raster {
    pub fn new(w: i32, h: i32) -> Self {
        let (w, h) = (w.max(1) as usize * SX, h.max(1) as usize * SY);
        Self { w, h, color: vec![ground(); w * h], floor: vec![ground(); w * h], depth: vec![0.0; w * h], sparks: vec![] }
    }

    /// Rozmiar w próbkach.
    pub fn size(&self) -> (usize, usize) {
        (self.w, self.h)
    }
    /// Obraz za przedmiotami.
    pub fn backdrop(&mut self, px: &[Rgb], show: f32) {
        for (i, c) in px.iter().enumerate().take(self.color.len()) {
            let c = if show >= 1.0 { *c } else { ground().mix(*c, show) };
            (self.color[i], self.floor[i]) = (c, c);
        }
    }
    /// Punkt tła w komórkach; przedmioty rysowane później go zasłonią.
    pub fn dot(&mut self, x: f32, y: f32, c: Rgb, k: f32) {
        if x < 0.0 || y < 0.0 { return }
        let (x, y) = ((x * SX as f32) as usize, (y * SY as f32) as usize);
        if x >= self.w || y >= self.h { return }
        let i = y * self.w + x;
        self.color[i] = self.color[i].mix(c, k);
    }

    /// Drobny znak w tle: gwiazda albo daleki płatek. Widać go tylko tam, gdzie nie stoi żaden przedmiot.
    pub fn spark(&mut self, x: f32, y: f32, ch: char, c: Rgb) {
        self.sparks.push((x, y, ch, c));
    }

    /// Miękka poświata na podłodze.
    pub fn glow(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, color: Rgb, strength: f32) {
        for y in 0..self.h {
            let dy = ((y as f32 + 0.5) / SY as f32 - cy) / ry;
            if dy.abs() > 1.0 { continue }
            for x in 0..self.w {
                let dx = ((x as f32 + 0.5) / SX as f32 - cx) / rx;
                let d = 1.0 - (dx * dx + dy * dy);
                if d > 0.0 {
                    // Stopnie zamiast płynnego przejścia: mniej różnych kolorów do przesłania.
                    let k = (d * d * strength * 48.0).round() / 48.0;
                    let c = self.floor[y * self.w + x].mix(color, k);
                    (self.color[y * self.w + x], self.floor[y * self.w + x]) = (c, c);
                }
            }
        }
    }

    /// Sześcian o środku `at` (świat) i osiach z `pose`. `mirror` rysuje odbicie w podłodze (y = 0).
    pub fn cube(&mut self, cam: &Camera, pose: &Pose, at: V3, color: Rgb, faces: u8, mirror: bool) {
        const LIGHT: V3 = [-0.42, 0.66, -0.62];
        let len2 = dot(pose.axes[0], pose.axes[0]).max(1e-6);
        for face in 0..6 {
            if faces >> face & 1 == 0 { continue }
            let (axis, sign) = (face / 2, if face % 2 == 0 { -1.0 } else { 1.0 });
            let a = pose.axes[axis];
            let mut n = [a[0] * sign, a[1] * sign, a[2] * sign];
            let light = (dot(n, LIGHT) / len2.sqrt()).max(0.0);
            let (u, v) = (pose.axes[(axis + 1) % 3], pose.axes[(axis + 2) % 3]);
            let mut c = [at[0] + n[0], at[1] + n[1], at[2] + n[2]];
            let (mut u, mut v) = (u, v);
            let mut shade = (0.40 + 0.78 * light) * pose.bright;
            if mirror {
                let depth = c[1].max(0.0);
                shade *= (0.34 - depth * 0.024).max(0.0);
                if shade <= 0.01 { continue }
                for p in [&mut c, &mut n, &mut u, &mut v] {
                    p[1] = -p[1];
                }
            }
            // Ściana odwrócona od kamery.
            let (s, k) = cam.pitch.sin_cos();
            let eye = [-c[0], -c[1] + cam.dist * s, -c[2] - cam.dist * k];
            if dot(n, eye) <= 0.0 { continue }
            let q = |su: f32, sv: f32| cam.project([c[0] + u[0] * su + v[0] * sv, c[1] + u[1] * su + v[1] * sv, c[2] + u[2] * su + v[2] * sv]);
            let quad = [q(-1.0, -1.0), q(1.0, -1.0), q(1.0, 1.0), q(-1.0, 1.0)];
            let lit = color.lit(shade);
            self.quad(&quad, if pose.alpha < 1.0 { ground().mix(lit, pose.alpha) } else { lit }, mirror);
        }
    }

    fn quad(&mut self, q: &[(f32, f32, f32); 4], color: Rgb, mirror: bool) {
        let p: [(f32, f32, f32); 4] = q.map(|(x, y, d)| (x * SX as f32, y * SY as f32, d));
        let min = |f: fn(&(f32, f32, f32)) -> f32| p.iter().map(f).fold(f32::MAX, f32::min);
        let max = |f: fn(&(f32, f32, f32)) -> f32| p.iter().map(f).fold(f32::MIN, f32::max);
        let (x0, x1) = ((min(|v| v.0) - 0.5).ceil().max(0.0), (max(|v| v.0) - 0.5).floor().min(self.w as f32 - 1.0));
        let (y0, y1) = ((min(|v| v.1) - 0.5).ceil().max(0.0), (max(|v| v.1) - 0.5).floor().min(self.h as f32 - 1.0));
        if x1 < x0 || y1 < y0 { return }
        let area = (p[1].0 - p[0].0) * (p[3].1 - p[0].1) - (p[1].1 - p[0].1) * (p[3].0 - p[0].0);
        let flip = if area < 0.0 { -1.0 } else { 1.0 };
        // Mała ściana ma prawie stałą głębię; płaszczyznę liczymy z trzech rogów.
        let (dx1, dy1, dz1) = (p[1].0 - p[0].0, p[1].1 - p[0].1, p[1].2 - p[0].2);
        let (dx2, dy2, dz2) = (p[3].0 - p[0].0, p[3].1 - p[0].1, p[3].2 - p[0].2);
        let det = dx1 * dy2 - dx2 * dy1;
        let (gx, gy) = if det.abs() < 1e-4 { (0.0, 0.0) } else { ((dz1 * dy2 - dz2 * dy1) / det, (dx1 * dz2 - dx2 * dz1) / det) };
        for y in y0 as usize..=y1 as usize {
            for x in x0 as usize..=x1 as usize {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let inside = (0..4).all(|i| {
                    let (a, b) = (p[i], p[(i + 1) % 4]);
                    ((b.0 - a.0) * (py - a.1) - (b.1 - a.1) * (px - a.0)) * flip >= -0.02
                });
                if !inside { continue }
                let d = p[0].2 + (px - p[0].0) * gx + (py - p[0].1) * gy;
                let i = y * self.w + x;
                if d > self.depth[i] {
                    self.depth[i] = d;
                    // Odbicie dodaje światło do podłogi, a nie zasłania jej.
                    self.color[i] = if mirror {
                        let g = self.floor[i];
                        let add = |a: u8, b: u8, dark: u8| a.saturating_add(b.saturating_sub(dark));
                        let dark = ground();
                        Rgb(add(g.0, color.0, dark.0), add(g.1, color.1, dark.1), add(g.2, color.2, dark.2))
                    } else {
                        color
                    };
                }
            }
        }
    }

    /// Przenosi obraz do klatki. Każda komórka dostaje dwa kolory i kształt, który najlepiej je dzieli.
    pub fn blit(&self, f: &mut Frame, r: Rect, quadrants: bool) {
        for y in 0..r.h {
            for x in 0..r.w {
                let (bx, by) = (x as usize * SX, y as usize * SY);
                if bx + SX > self.w || by + SY > self.h { continue }
                let s = |i: usize, j: usize| {
                    let at = |k: usize| self.color[(by + j * 2 + k) * self.w + bx + i];
                    let (a, b) = (at(0), at(1));
                    if a == b { a } else { a.mix(b, 0.5) }
                };
                let px = [s(0, 0), s(1, 0), s(0, 1), s(1, 1)];
                if px.iter().all(|p| *p == ground()) { continue }
                if let Some(c) = f.at(r.x + x, r.y + y) {
                    *c = pick(px, quadrants);
                }
            }
        }
        for &(x, y, ch, color) in &self.sparks {
            let (x, y) = (x.floor() as i32, y.floor() as i32);
            if x < 0 || y < 0 || x >= r.w || y >= r.h { continue }
            let (bx, by) = (x as usize * SX, y as usize * SY);
            let free = (0..SY).all(|j| (0..SX).all(|i| self.depth.get((by + j) * self.w + bx + i) == Some(&0.0)));
            if !free { continue }
            if let Some(c) = f.at(r.x + x, r.y + y) {
                let bg = if c.ch == ' ' { c.bg } else { c.fg.mix(c.bg, 0.5) };
                *c = Cell { ch, mark: '\0', fg: color, bg, style: 0 };
            }
        }
    }
}

/// Maski: bit 0 lewy górny, 1 prawy górny, 2 lewy dolny, 3 prawy dolny.
const HALVES: [(u8, char); 2] = [(0b0011, '▀'), (0b0101, '▌')];
const QUARTERS: [(u8, char); 5] = [(0b0001, '▘'), (0b0010, '▝'), (0b0100, '▖'), (0b1000, '▗'), (0b1001, '▚')];

fn pick(px: [Rgb; 4], quadrants: bool) -> Cell {
    let cell = |ch, fg, bg| Cell { ch, mark: '\0', fg, bg, style: 0 };
    if px.iter().all(|p| p.distance(px[0]) < 60) {
        return cell(' ', px[0], px[0]);
    }
    let mean = |mask: u8, want: u8| {
        let v: Vec<Rgb> = (0..4).filter(|i| mask >> i & 1 == want).map(|i| px[i]).collect();
        let s = |f: fn(&Rgb) -> u8| (v.iter().map(|c| f(c) as u32).sum::<u32>() / v.len() as u32) as u8;
        Rgb(s(|c| c.0), s(|c| c.1), s(|c| c.2))
    };
    let shapes = HALVES.iter().chain(if quadrants { &QUARTERS[..] } else { &[] });
    let best = shapes.map(|&(mask, ch)| {
        let (a, b) = (mean(mask, 1), mean(mask, 0));
        let e: i32 = (0..4).map(|i| px[i].distance(if mask >> i & 1 == 1 { a } else { b })).sum();
        (e, ch, a, b)
    }).min_by_key(|v| v.0).unwrap();
    cell(best.1, best.2, best.3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_follow_the_edge() {
        let (r, b) = (Rgb(255, 0, 0), Rgb(0, 0, 255));
        assert_eq!(pick([r, r, b, b], false).ch, '▀');
        assert_eq!(pick([r, b, r, b], false).ch, '▌');
        assert_eq!(pick([r, b, b, b], true).ch, '▘');
        assert_eq!(pick([r, r, r, r], true).ch, ' ');
    }
}
