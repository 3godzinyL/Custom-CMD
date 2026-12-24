//! Pasek przewijania: strzałki, tor i suwak, który można chwycić myszą.
use crate::screen::{Frame, Rect};
use crate::theme::{candy, festive, Rgb, ground, FAINT, raised, TEXT};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part { Up, Down, Above, Below, Thumb }

/// Przytrzymany element: suwak (odległość chwytu od jego góry) albo miejsce, które przewija dalej, dopóki trzymamy.
#[derive(Clone, Copy, Debug)]
pub enum Hold { Thumb(f32), Repeat(Part, f32) }

#[derive(Clone, Copy, Debug)]
pub struct Bar {
    /// Jedna kolumna razem ze strzałkami.
    pub area: Rect,
    pub total: f32,
    pub view: f32,
    /// Pierwszy widoczny wiersz.
    pub at: f32,
}

impl Bar {
    fn max(&self) -> f32 {
        (self.total - self.view).max(0.0)
    }
    /// Tor bez strzałek: początek i wysokość.
    fn track(&self) -> (f32, f32) {
        ((self.area.y + 1) as f32, (self.area.h - 2).max(1) as f32)
    }
    /// Początek i wysokość suwaka w wierszach, z dokładnością do ułamka.
    fn thumb(&self) -> (f32, f32) {
        let (top, h) = self.track();
        let size = (h * self.view / self.total.max(1.0)).clamp(1.5_f32.min(h), h);
        let part = if self.max() > 0.0 { (self.at / self.max()).clamp(0.0, 1.0) } else { 0.0 };
        (top + part * (h - size), size)
    }

    pub fn part(&self, y: i32) -> Part {
        let (at, size) = self.thumb();
        let mid = y as f32 + 0.5;
        if y <= self.area.y { Part::Up }
        else if y >= self.area.y + self.area.h - 1 { Part::Down }
        else if mid < at { Part::Above }
        else if mid > at + size { Part::Below }
        else { Part::Thumb }
    }
    pub fn grab(&self, y: i32) -> Hold {
        match self.part(y) {
            Part::Thumb => Hold::Thumb(y as f32 + 0.5 - self.thumb().0),
            p => Hold::Repeat(p, 0.35),
        }
    }
    /// Dokąd przewija strzałka albo kliknięcie w tor.
    pub fn step(&self, p: Part) -> f32 {
        let by = match p { Part::Up => -1.0, Part::Down => 1.0, Part::Above => 1.0 - self.view, Part::Below => self.view - 1.0, Part::Thumb => 0.0 };
        (self.at + by).clamp(0.0, self.max())
    }
    /// Dokąd przewija suwak chwycony w odległości `grip` od góry i przeciągnięty do wiersza `y`.
    pub fn drag(&self, y: i32, grip: f32) -> f32 {
        let (top, h) = self.track();
        let room = h - self.thumb().1;
        if room <= 0.0 { return 0.0 }
        ((y as f32 + 0.5 - grip - top) / room).clamp(0.0, 1.0) * self.max()
    }

    pub fn draw(&self, f: &mut Frame, hue: Rgb, mouse: (i32, i32), held: bool, show: f32) {
        let over = mouse.0 >= self.area.x - 1 && self.area.has(self.area.x, mouse.1);
        let live = self.max() > 0.0;
        let ink = |c| ground().mix(c, show);
        let (at, size) = self.thumb();
        let track = raised().mix(ground(), 0.25);
        let thumb = if held { hue } else if over && self.part(mouse.1) == Part::Thumb { TEXT } else { FAINT.mix(TEXT, 0.35) };
        for y in self.area.y..self.area.y + self.area.h {
            let arrow = if y == self.area.y { Some(('▲', self.at > 0.0)) } else if y == self.area.y + self.area.h - 1 { Some(('▼', self.at < self.max())) } else { None };
            if let Some((ch, on)) = arrow {
                let hot = over && mouse.1 == y && live;
                f.put(self.area.x, y, ch, ink(if !live || !on { FAINT } else if hot { hue } else { TEXT }), ink(if hot { FAINT } else { raised() }));
                continue;
            }
            // Dwie połówki wiersza: suwak przesuwa się płynniej niż o całe znaki.
            let half = |n: f32| {
                let mid = y as f32 + n;
                if live && mid >= at && mid <= at + size { ink(if festive() && !held { candy((mid * 2.0) as i32, 0.0) } else { thumb }) } else { ink(track) }
            };
            f.put(self.area.x, y, '▀', half(0.25), half(0.75));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_follows_the_pointer_to_both_ends() {
        let b = Bar { area: Rect::new(79, 2, 1, 20), total: 200.0, view: 20.0, at: 0.0 };
        let Hold::Thumb(grip) = b.grab(3) else { panic!("suwak powinien być u góry") };
        assert_eq!(b.drag(3, grip), 0.0);
        assert_eq!(b.drag(60, grip), 180.0);
        let mid = b.drag(11, grip);
        assert!((60.0..120.0).contains(&mid), "{mid}");
        // Suwak narysowany w nowym miejscu leży pod kursorem.
        assert_eq!(Bar { at: mid, ..b }.part(11), Part::Thumb);
        assert_eq!((b.part(2), b.part(21), b.part(15)), (Part::Up, Part::Down, Part::Below));
        assert_eq!((b.step(Part::Down), b.step(Part::Up), b.step(Part::Below)), (1.0, 0.0, 19.0));
    }
}
