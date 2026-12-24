//! Animacja zamknięcia: znaki z ekranu wirują i wpadają do środka, a po błysku zostaje czerń.
use crate::screen::{Cell, Frame};
use crate::theme::{festive, ground, Rgb, SNOW};

pub const TIME: f32 = 1.35;
/// Chwila, w której wszystko jest już w środku.
const CORE: f32 = 0.95;

/// `shot` to ostatni zwykły obraz, `t` czas od początku zamykania.
pub fn draw(f: &mut Frame, shot: &Frame, hue: Rgb, t: f32) {
    f.clear();
    let (cx, cy) = (f.w as f32 / 2.0, f.h as f32 / 2.0);
    // Wiersz jest dwa razy wyższy niż kolumna, więc odległości liczymy w kolumnach.
    let far = (cx * cx + (cy * 2.0) * (cy * 2.0)).sqrt();
    let k = (t / CORE).clamp(0.0, 1.0);
    // Krótkie „nabranie rozpędu” na początku, potem coraz szybciej.
    let size = 1.0 - k * k * (2.6 * k - 1.6).max(k * 0.55);
    for y in 0..f.h {
        for x in 0..f.w {
            let (dx, dy) = (x as f32 + 0.5 - cx, (y as f32 + 0.5 - cy) * 2.0);
            let r = (dx * dx + dy * dy).sqrt();
            // Bliżej środka ruch jest szybszy: obraz rozciąga się w wir.
            let near = 1.0 - r / far;
            let s = size * (1.0 - 0.35 * k * near);
            if s < 0.02 { continue }
            let from = r / s;
            let turn = k * k * (1.2 + 3.4 * near * near);
            let (sin, cos) = turn.sin_cos();
            let (ux, uy) = if r > 0.0 { (dx / r, dy / r) } else { (0.0, 0.0) };
            let (sx, sy) = ((ux * cos + uy * sin) * from + cx, (uy * cos - ux * sin) * from / 2.0 + cy);
            if sx < 0.0 || sy < 0.0 || sx >= f.w as f32 || sy >= f.h as f32 { continue }
            let mut c = shot.cells[sy as usize * f.w as usize + sx as usize];
            // Połówki szerokich znaków rozjeżdżają się, więc nie przenosimy ich pojedynczo.
            if c.ch == '\0' || unicode_width::UnicodeWidthChar::width(c.ch) == Some(2) { c = Cell { ch: '*', mark: '\0', ..c } }
            let heat = (k * 1.3 - r / far * 1.6).clamp(0.0, 0.85);
            c.fg = c.fg.mix(hue.mix(Rgb(255, 255, 255), 0.6), heat);
            if c.bg != ground() { c.bg = c.bg.mix(hue, heat) }
            if let Some(to) = f.at(x, y) { *to = c }
        }
    }
    // Iskry wciągane razem z obrazem, zawsze po tych samych torach.
    for i in 0..if festive() { 260u32 } else { 90 } {
        let rnd = |n: u32| ((i.wrapping_mul(2654435761) ^ n.wrapping_mul(40503)).wrapping_mul(2246822519) >> 12 & 0xfff) as f32 / 4095.0;
        let p = (t - 0.1 - rnd(1) * 0.55) / 0.42;
        if !(0.0..1.0).contains(&p) { continue }
        let r = far * (0.35 + rnd(2) * 0.6) * (1.0 - p * p);
        let a = rnd(3) * std::f32::consts::TAU + p * 2.2;
        let (x, y) = ((cx + a.cos() * r) as i32, (cy + a.sin() * r / 2.0) as i32);
        let ch = if p < 0.4 { '·' } else if p < 0.75 { '+' } else { '*' };
        if let Some(c) = f.at(x, y) { *c = Cell { ch, fg: if festive() { SNOW } else { hue.mix(Rgb(255, 255, 255), p) }, ..Cell::default() } }
    }
    // Rozbłysk rośnie, zapada się w poziomą kreskę i gaśnie jak stary monitor.
    let (rx, ry) = if t < CORE {
        let g = ((t - 0.45) / (CORE - 0.45)).clamp(0.0, 1.0);
        (g * g * 9.0, g * g * 9.0)
    } else {
        let e = ((t - CORE) / (TIME - CORE)).clamp(0.0, 1.0);
        let flat = (e / 0.35).min(1.0);
        (if e < 0.35 { 9.0 + flat * cx * 0.75 } else { cx * 0.84 * (1.0 - (e - 0.35) / 0.65) }, 9.0 * (1.0 - flat).powi(2) + 0.9)
    };
    if rx < 0.6 { return }
    for y in 0..f.h * 2 {
        for x in 0..f.w {
            let (dx, dy) = ((x as f32 + 0.5 - cx) / rx, (y as f32 + 0.5 - cy * 2.0) / ry);
            let d = (dx * dx + dy * dy).sqrt();
            if d >= 1.0 { continue }
            let light = Rgb(255, 255, 255).mix(hue, (d * 1.5 - 0.5).clamp(0.0, 1.0));
            let Some(c) = f.at(x, y / 2) else { continue };
            // Komórka trzyma dwa piksele: górny w `fg`, dolny w `bg`.
            if c.ch != '▀' { *c = Cell { ch: '▀', fg: c.bg, ..Cell { bg: c.bg, ..Cell::default() } } }
            let px = if y % 2 == 0 { &mut c.fg } else { &mut c.bg };
            *px = px.mix(light, ((1.0 - d) * 2.2).min(1.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_empties_at_the_end() {
        let mut shot = Frame::new(100, 30);
        for y in 0..30 { shot.text(0, y, 100, &"x".repeat(100), ground().mix(Rgb(255, 255, 255), 1.0), 0); }
        let left = |t: f32| {
            let mut f = Frame::new(100, 30);
            draw(&mut f, &shot, Rgb(255, 0, 0), t);
            f.cells.iter().filter(|c| c.ch == 'x').count()
        };
        assert_eq!(left(0.0), 3000);
        assert!(left(0.5) < 3000 && left(0.5) > left(0.8));
        assert_eq!(left(CORE), 0);
        let mut f = Frame::new(100, 30);
        draw(&mut f, &shot, Rgb(255, 0, 0), TIME);
        assert!(f.cells.iter().all(|c| c.ch == ' ' && c.bg == ground()));
    }
}
