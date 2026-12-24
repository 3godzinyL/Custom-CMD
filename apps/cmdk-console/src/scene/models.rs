//! Przedmioty karuzeli zbudowane z wokseli. Lokalny układ: x w prawo, y w górę, z w głąb ekranu.
use super::icons;
use crate::theme::{festive, ground, Rgb, Section, RED, SNOW};
use crate::xmas::{bulb, chance};

#[derive(Clone, Copy)]
pub struct Voxel {
    pub at: [f32; 3],
    pub color: Rgb,
    /// Widoczne ściany: bity −x, +x, −y, +y, −z, +z.
    pub faces: u8,
}

const WHITE: Rgb = Rgb(245, 245, 245);
const SLATE: Rgb = Rgb(46, 50, 60);
const INK: Rgb = Rgb(24, 24, 28);

struct Builder { voxels: Vec<([i32; 3], Rgb)>, w: i32, h: i32 }

impl Builder {
    fn new(w: i32, h: i32) -> Self {
        Self { voxels: vec![], w, h }
    }
    fn plate(&mut self, z: std::ops::RangeInclusive<i32>, color: impl Fn(i32, i32) -> Option<Rgb>) {
        for y in 0..self.h {
            for x in 0..self.w {
                if let Some(c) = color(x, y) {
                    for z in z.clone() {
                        self.voxels.retain(|v| v.0 != [x, y, z]);
                        self.voxels.push(([x, y, z], c));
                    }
                }
            }
        }
    }
    /// Detal po obu stronach, żeby przedmiot dobrze wyglądał także w obrocie.
    fn detail(&mut self, color: impl Fn(i32, i32) -> Option<Rgb>) {
        self.plate(-2..=-2, &color);
        let w = self.w;
        self.plate(2..=2, |x, y| color(w - 1 - x, y));
    }
    /// W trybie świątecznym na górnych krawędziach leży śnieg.
    fn finish(mut self) -> Vec<Voxel> {
        if festive() {
            let tall: std::collections::HashMap<i32, i32> = self.voxels.iter().fold(Default::default(), |mut m: std::collections::HashMap<i32, i32>, v| {
                let y = m.entry(v.0[0]).or_insert(v.0[1]);
                *y = (*y).min(v.0[1]);
                m
            });
            for ([x, y, z], c) in &mut self.voxels {
                let deep = if chance((*x * 13 + *z * 7 + 99) as u32) < 0.45 { 1 } else { 0 };
                if *y <= tall[x] + deep { *c = SNOW }
            }
        }
        self.bare()
    }
    fn bare(self) -> Vec<Voxel> {
        let set: std::collections::HashSet<[i32; 3]> = self.voxels.iter().map(|v| v.0).collect();
        let sides = [[-1, 0, 0], [1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, -1], [0, 0, 1]];
        let (cx, cy) = ((self.w - 1) as f32 / 2.0, (self.h - 1) as f32 / 2.0);
        self.voxels.iter().filter_map(|&([x, y, z], color)| {
            let faces = sides.iter().enumerate().filter(|(_, d)| !set.contains(&[x + d[0], y + d[1], z + d[2]])).fold(0, |f, (i, _)| f | 1 << i);
            (faces != 0).then_some(Voxel { at: [x as f32 - cx, cy - y as f32, z as f32], color, faces })
        }).collect()
    }
}

fn art(rows: &'static [&'static str], pick: impl Fn(u8) -> Option<Rgb>) -> impl Fn(i32, i32) -> Option<Rgb> {
    move |x, y| rows.get(y as usize).and_then(|r| r.as_bytes().get(x as usize)).and_then(|c| pick(*c))
}

/// Ikona jako przedmiot: płytka o grubości trzech wokseli, z tyłu odbita, żeby w obrocie też była czytelna.
pub fn icon(a: &'static icons::Art) -> Vec<Voxel> {
    let hat = icons::dressed(a) != a;
    let a = icons::dressed(a);
    let mut b = Builder::new(icons::SIZE as i32, icons::SIZE as i32);
    b.plate(-1..=1, |x, y| icons::ink(a[y as usize].as_bytes()[x as usize]));
    if hat { b.bare() } else { b.finish() }
}

/// Czapka Mikołaja na głowie robota: futrzany brzeg, stożek opadający na bok i pompon.
fn santa(b: &mut Builder) {
    const HAT: [(i32, i32, i32); 5] = [(1, 1, 13), (0, 2, 13), (-1, 3, 12), (-2, 5, 13), (-3, 7, 14)];
    let mut put = |x: std::ops::Range<i32>, y: i32, z: std::ops::RangeInclusive<i32>, c: Rgb| {
        for x in x {
            for z in z.clone() {
                b.voxels.retain(|v| v.0 != [x, y, z]);
                b.voxels.push(([x, y, z], c));
            }
        }
    };
    for y in 2..4 { put(0..15, y, -3..=2, SNOW) }
    for (y, from, to) in HAT {
        let thick = if y > -1 { -2..=1 } else { -1..=1 };
        put(from..to, y, thick, if (y + 9) % 4 == 1 { RED.mix(Rgb(120, 10, 24), 0.25) } else { RED });
    }
    put(12..15, -2, -1..=1, RED);
    for y in -1..2 { put(13..16, y, -2..=1, SNOW) }
}

/// Choinka: cztery piętra gałęzi ze śniegiem na brzegach, lampki i gwiazda. `size` to wysokość bez gwiazdy.
pub fn tree(t: f32) -> Vec<Voxel> {
    const H: i32 = 22;
    let mut b = Builder::new(17, H);
    let mut n = 0;
    for y in 3..H {
        let (color, reach) = if y >= H - 2 { (Rgb(112, 72, 44), 1.6) } else {
            // Każde piętro rozszerza się ku dołowi i cofa, gdzie zaczyna się następne.
            let tier = (y - 3) as f32 / 4.25;
            (Rgb(28, 128, 66), 0.9 + tier.floor() * 1.35 + tier.fract() * 3.1)
        };
        for x in -8..=8 {
            for z in -8..=8 {
                let d = ((x * x + z * z) as f32).sqrt();
                if d > reach || d < reach - 2.4 { continue }
                n += 1;
                let lucky = chance((x * 91 + z * 57 + y * 313) as u32);
                let rim = d > reach - 1.0 && y < H - 2;
                let edge = ((y - 3) as f32 / 4.25).fract() > 0.7;
                b.voxels.push(([x + 8, y, z], match () {
                    _ if rim && lucky < 0.15 => bulb((lucky * 9000.0) as i32, t),
                    _ if rim && edge && lucky < 0.72 => SNOW,
                    _ if lucky > 0.6 => color.mix(Rgb(10, 70, 40), 0.45),
                    _ => color,
                }));
            }
        }
    }
    debug_assert!(n < 2500);
    let glow = Rgb(255, 214, 80).lit(if (t * 1.3) as i32 % 2 == 0 { 1.25 } else { 1.0 });
    for (x, y) in [(0, -1), (-1, 0), (0, 0), (1, 0), (-2, 0), (2, 0), (0, 1), (-1, 1), (1, 1), (0, 2)] {
        b.voxels.push(([8 + x, y, 0], glow));
    }
    b.bare()
}

/// `t` to czas w sekundach: miga kursor, chodzi zegar, robot mruga.
pub fn build(s: Section, t: f32) -> Vec<Voxel> {
    let hue = s.hue();
    let light = hue.mix(WHITE, 0.45);
    let dark = hue.mix(ground(), 0.45);
    match s {
        Section::Terminal => {
            let mut b = Builder::new(17, 13);
            b.plate(-1..=1, |_, y| Some(if y < 2 { hue } else { SLATE }));
            let on = (t * 1.6).fract() < 0.6;
            b.detail(art(&["", "", "", "", "..gg.............", "...gg............", "....gg...........", "...gg............", "..gg..cccc......."], move |c| match c {
                b'g' => Some(Rgb(97, 214, 110)),
                b'c' if on => Some(WHITE),
                _ => None,
            }));
            // Lampki na ramce monitora.
            if festive() {
                b.detail(|x, y| ((x == 0 || x == 16 || y == 12) && (x + y) % 2 == 0 && y > 1).then(|| bulb(x * 3 + y, t)));
            }
            b.plate(-2..=-2, |x, y| (y == 1 && x >= 13 && x % 2 == 1).then_some(if x == 15 { Rgb(231, 72, 86) } else { SLATE }));
            b.finish()
        }
        Section::Commands => {
            let mut b = Builder::new(15, 15);
            let r = |x: i32, y: i32| (((x - 7).pow(2) + (y - 7).pow(2)) as f32).sqrt();
            b.plate(-1..=1, |x, y| (r(x, y) < 7.6).then_some(if r(x, y) > 5.8 { hue } else { WHITE }));
            // Minutowa robi obrót w 12 s, godzinowa idzie dwanaście razy wolniej.
            let hand = |x: i32, y: i32, turn: f32, len: f32| {
                let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
                let (dx, dy) = ((x - 7) as f32, (7 - y) as f32);
                let along = dx * sin + dy * cos;
                (-0.6..=len).contains(&along) && (dx * cos - dy * sin).abs() < 0.75
            };
            b.detail(|x, y| (hand(x, y, t / 12.0, 5.2) || hand(x, y, 0.82 + t / 144.0, 3.6)).then_some(INK));
            b.finish()
        }
        Section::Projects => {
            let mut b = Builder::new(17, 13);
            b.plate(0..=1, |x, y| match y { 0 => (1..7).contains(&x), 1 => x < 8, _ => true }.then_some(dark.mix(hue, 0.35)));
            b.plate(-1..=-1, |x, y| ((2..15).contains(&x) && y >= 3).then_some(WHITE));
            b.plate(-3..=-2, |x, y| (y >= 5 && (x > 0 || y > 5) && (x < 16 || y > 5)).then_some(if y == 5 { light } else { hue }));
            b.finish()
        }
        Section::Agents => {
            let mut b = Builder::new(15, 14);
            const HEAD: &[&str] = &[".......w.......", ".......h.......", "..hhhhhhhhhhh..", ".hhhhhhhhhhhhh.", ".hhhhhhhhhhhhh.", "hhhhhhhhhhhhhhh", "hhhhhhhhhhhhhhh", "hhhhhhhhhhhhhhh", ".hhhhhhhhhhhhh.", ".hhhhhhhhhhhhh.", ".hhhhhhhhhhhhh.", "..hhhhhhhhhhh..", "", ""];
            let body = art(HEAD, move |c| match c { b'h' => Some(hue), b'w' => Some(WHITE), _ => None });
            b.plate(-1..=1, |x, y| if y < 2 { None } else { body(x, y) });
            b.plate(0..=0, |x, y| if y < 2 && !festive() { body(x, y) } else { None });
            b.plate(-2..=-2, |x, y| ((2..13).contains(&x) && (4..8).contains(&y)).then_some(INK));
            let shut = (t % 3.7) < 0.14;
            b.plate(-3..=-3, |x, y| (((4..6).contains(&x) || (9..11).contains(&x)) && (if shut { y == 6 } else { y == 5 || y == 6 })).then_some(WHITE));
            b.plate(-2..=-2, |x, y| (y == 9 && (5..10).contains(&x)).then_some(INK));
            b.plate(0..=0, |x, y| ((12..14).contains(&y) && (5..10).contains(&x)).then_some(dark));
            if festive() {
                santa(&mut b);
                return b.bare();
            }
            b.finish()
        }
        // Kostka z logami najpopularniejszych języków i narzędzi, po jednym na ścianie.
        Section::Tools => {
            const N: i32 = 14;
            let mut b = Builder::new(N, N);
            let faces = ["node", "python", "rust", "docker"].map(|id| icons::get(id).unwrap());
            let at = |face: usize, u: i32, y: i32| {
                let edge = u == 0 || y == 0 || u == N - 1 || y == N - 1;
                if edge { return hue.mix(ground(), 0.15) }
                icons::ink(faces[face][(y - 1) as usize].as_bytes()[(u - 1) as usize]).unwrap_or(Rgb(30, 34, 42))
            };
            for y in 0..N {
                for u in 0..N {
                    for (at_, face, side) in [([u, y, -N / 2], 0, u), ([N - 1 - u, y, N / 2 - 1], 2, u), ([N - 1, y, u - N / 2], 1, u), ([0, y, N / 2 - 1 - u], 3, u)] {
                        // Krawędzie należą do przedniej i tylnej ściany.
                        if face % 2 == 0 || (1..N - 1).contains(&u) { b.voxels.push((at_, at(face, side, y))) }
                    }
                    if (1..N - 1).contains(&u) {
                        for z in 1..N - 1 {
                            if y == 0 { b.voxels.push(([u, 0, z - N / 2], hue)) }
                            if y == N - 1 { b.voxels.push(([u, N - 1, z - N / 2], dark)) }
                        }
                    }
                }
            }
            let mut v = b.finish();
            // Prezent: wstążka na śniegu i kokarda.
            let bow = festive();
            for v in &mut v {
                if bow && v.at[1] > N as f32 / 2.0 - 1.0 && (v.at[0].abs() < 1.0 || (v.at[2] + 0.5).abs() < 1.0) { v.color = RED }
                v.at[2] += 0.5;
                // Wewnętrzne strony ścianek nigdy nie są widoczne.
                let half = N as f32 / 2.0 - 0.5;
                let out = |a: usize, s: f32| (v.at[a] - s * half).abs() < 0.1;
                let keep = [(0, -1.0), (0, 1.0), (1, -1.0), (1, 1.0), (2, -1.0), (2, 1.0)].iter().enumerate().fold(0u8, |m, (i, (a, s))| if out(*a, *s) { m | 1 << i } else { m });
                v.faces &= keep;
            }
            if bow {
                let top = N as f32 / 2.0 + 0.5;
                const LOOPS: [&str; 3] = [".rr...rr.", "r..r.r..r", ".rrrRrrr."];
                for (y, row) in LOOPS.iter().enumerate() {
                    for (x, c) in row.bytes().enumerate().filter(|c| c.1 != b'.') {
                        for z in [-0.5, 0.5] {
                            v.push(Voxel { at: [x as f32 - 4.0, top + 2.0 - y as f32, z], color: if c == b'R' { Rgb(255, 210, 90) } else { RED }, faces: 63 });
                        }
                    }
                }
            }
            v
        }
        Section::Settings => {
            let mut b = Builder::new(17, 17);
            b.plate(-1..=1, |x, y| {
                let (dx, dy) = ((x - 8) as f32, (y - 8) as f32);
                let (r, a) = ((dx * dx + dy * dy).sqrt(), dy.atan2(dx) / std::f32::consts::FRAC_PI_4);
                let tooth = (a - a.round()).abs() * std::f32::consts::FRAC_PI_4 * r < 1.55;
                (r > 2.6 && (r < 6.3 || (r < 8.4 && tooth))).then_some(if r < 4.3 { light } else { hue })
            });
            b.finish()
        }
        Section::Actions => {
            let mut b = Builder::new(12, 15);
            const BOLT: &[&str] = &["......hhhhh.", ".....hhhhh..", "....hhhhh...", "...hhhhh....", "..hhhhh.....", ".hhhhhhhhhh.", ".hhhhhhhhh..", ".....hhhh...", "....hhhh....", "....hhh.....", "...hhh......", "...hh.......", "..hh........", "..h.........", ""];
            b.plate(-1..=1, art(BOLT, move |c| (c == b'h').then_some(hue)));
            b.detail(|x, y| ((y < 5 && x == 10 - y) || (y == 5 && (5..10).contains(&x))).then_some(WHITE));
            b.finish()
        }
    }
}
