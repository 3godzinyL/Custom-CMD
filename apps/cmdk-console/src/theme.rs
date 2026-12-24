//! Kolory. Tło i 16 kolorów powłoki to schemat Campbell, czyli domyślny wygląd konsoli Windows.

use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

pub const TEXT: Rgb = Rgb(204, 204, 204);
pub const BRIGHT: Rgb = Rgb(242, 242, 242);
pub const DIM: Rgb = Rgb(138, 138, 142);
pub const FAINT: Rgb = Rgb(74, 74, 80);
pub const GOOD: Rgb = Rgb(61, 214, 140);
pub const WARN: Rgb = Rgb(255, 200, 61);
pub const BAD: Rgb = Rgb(255, 98, 98);

thread_local! {
    /// Rysuje tylko wątek główny, więc przełącznik nie musi być wspólny dla innych.
    static FESTIVE: Cell<bool> = const { Cell::new(false) };
}

/// Tryb świąteczny: ta sama konsola w zimowej scenerii.
pub fn festive() -> bool {
    FESTIVE.get()
}
pub fn set_festive(on: bool) {
    FESTIVE.set(on);
}

fn either(plain: Rgb, winter: Rgb) -> Rgb {
    if festive() { winter } else { plain }
}
/// Tło całej konsoli: czerń CMD albo granat zimowej nocy.
pub fn ground() -> Rgb {
    either(Rgb(12, 12, 12), Rgb(9, 15, 34))
}
pub fn raised() -> Rgb {
    either(Rgb(30, 31, 35), Rgb(24, 34, 62))
}
pub fn card() -> Rgb {
    either(Rgb(20, 20, 24), Rgb(17, 26, 52))
}

pub const SNOW: Rgb = Rgb(236, 243, 252);
pub const RED: Rgb = Rgb(226, 48, 58);
/// Lampki: czerwona, złota, zielona, niebieska i różowa.
pub const BULBS: [Rgb; 5] = [Rgb(255, 72, 72), Rgb(255, 204, 72), Rgb(80, 220, 110), Rgb(92, 170, 255), Rgb(255, 120, 200)];

/// Laska cukrowa: na zmianę czerwony i biały, przesuwa się z czasem.
pub fn candy(x: i32, time: f32) -> Rgb {
    if (x + (time * 3.0) as i32).rem_euclid(4) < 2 { RED } else { SNOW }
}

pub const ANSI: [Rgb; 16] = [
    Rgb(12, 12, 12), Rgb(197, 15, 31), Rgb(19, 161, 14), Rgb(193, 156, 0), Rgb(0, 55, 218), Rgb(136, 23, 152), Rgb(58, 150, 221), Rgb(204, 204, 204),
    Rgb(118, 118, 118), Rgb(231, 72, 86), Rgb(22, 198, 12), Rgb(249, 241, 165), Rgb(59, 120, 255), Rgb(180, 0, 158), Rgb(97, 214, 214), Rgb(242, 242, 242),
];

impl Rgb {
    pub fn mix(self, o: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t + 0.5) as u8;
        Rgb(f(self.0, o.0), f(self.1, o.1), f(self.2, o.2))
    }

    /// Oświetlenie: poniżej 1 przyciemnia w stronę tła, powyżej rozjaśnia w stronę bieli.
    pub fn lit(self, s: f32) -> Rgb {
        if s <= 1.0 { ground().mix(self, s) } else { self.mix(Rgb(255, 255, 255), (s - 1.0).min(1.0)) }
    }

    pub fn distance(self, o: Rgb) -> i32 {
        let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
        d(self.0, o.0) * 3 + d(self.1, o.1) * 6 + d(self.2, o.2)
    }
}

/// Pozycje karuzeli.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section { Terminal, Commands, Projects, Agents, Tools, Actions, Settings }

impl Section {
    pub const COUNT: usize = 7;
    pub const ALL: [Section; Self::COUNT] = [Section::Terminal, Section::Commands, Section::Projects, Section::Agents, Section::Tools, Section::Actions, Section::Settings];

    pub fn index(self) -> usize {
        self as usize
    }
    /// Pozycja na pierścieniu; ujemne i duże wartości się zawijają.
    pub fn at(i: i32) -> Section {
        Self::ALL[i.rem_euclid(Self::COUNT as i32) as usize]
    }
    pub fn hue(self) -> Rgb {
        if festive() {
            return [Rgb(252, 240, 214), Rgb(94, 206, 116), Rgb(238, 66, 72), Rgb(246, 142, 74), Rgb(58, 200, 170), Rgb(255, 206, 84), Rgb(152, 214, 255)][self.index()];
        }
        [Rgb(232, 234, 238), Rgb(255, 200, 61), Rgb(74, 163, 255), Rgb(255, 120, 71), Rgb(61, 214, 140), Rgb(179, 136, 255), Rgb(244, 114, 182)][self.index()]
    }
    pub fn name(self) -> &'static str {
        ["Terminal", "Polecenia", "Projekty", "Agenci AI", "Środowiska", "Akcje", "Ustawienia"][self.index()]
    }
    pub fn from_id(s: &str) -> Section {
        match s {
            "terminal" => Section::Terminal,
            "commands" => Section::Commands,
            "projects" => Section::Projects,
            "agents" => Section::Agents,
            "tools" => Section::Tools,
            "settings" => Section::Settings,
            _ => Section::Actions,
        }
    }
}
