//! Slash Engine na ekranie: pole z ukośnikiem i zawężająca się lista. Dopasowuje silnik.
use crate::app::{App, Hit};
use crate::edit::Edit;
use crate::screen::{fit, width, Frame, Rect, BOLD};
use crate::theme::{Section, ground, BRIGHT, DIM, raised, TEXT};
use crate::tty::{Code, Key};
use serde_json::{json, Value};

pub struct Palette {
    pub edit: Edit,
    pub items: Vec<Value>,
    pub sel: usize,
    title: String,
    empty: String,
    ticket: u64,
    pub rise: f32,
    scroll: usize,
}

const ROWS: usize = 11;

impl App {
    pub fn open_palette(&mut self, text: &str) {
        self.palette = Some(Palette { edit: Edit::new(text), items: vec![], sel: 0, title: String::new(), empty: String::new(), ticket: 0, rise: 0.0, scroll: 0 });
        self.palette_query(false);
    }

    /// `accept`: Enter bywa szybszy niż odpowiedź na ostatnią literę, więc wykonujemy dopiero świeży wynik.
    pub fn palette_query(&mut self, accept: bool) {
        let session = self.active.clone();
        let Some(p) = &mut self.palette else { return };
        p.ticket += 1;
        let (ticket, query) = (p.ticket, p.edit.text.clone());
        self.job(move |e| e.call("palette.query", json!({ "query": query, "session": session })), move |app, r| {
            let Some(p) = app.palette.as_mut().filter(|p| p.ticket == ticket) else { return };
            match r {
                Ok(v) => {
                    p.items = v["items"].as_array().cloned().unwrap_or_default();
                    p.title = v["title"].as_str().unwrap_or("").into();
                    p.empty = v["empty"].as_str().unwrap_or("").into();
                    p.sel = p.sel.min(p.items.len().saturating_sub(1));
                }
                Err(e) => return app.error(&e),
            }
            if accept { app.palette_accept() }
        });
    }

    pub fn palette_key(&mut self, k: Key) {
        let Some(p) = &mut self.palette else { return };
        let n = p.items.len();
        match k.code {
            Code::Esc => self.palette = None,
            Code::Char('c') if k.ctrl => self.palette = None,
            Code::Down if n > 0 => p.sel = (p.sel + 1) % n,
            Code::Up if n > 0 => p.sel = (p.sel + n - 1) % n,
            Code::PgDn if n > 0 => p.sel = (p.sel + ROWS).min(n - 1),
            Code::PgUp => p.sel = p.sel.saturating_sub(ROWS),
            Code::Enter => self.palette_query(true),
            Code::Tab => {
                if let Some(c) = p.items.get(p.sel).and_then(|i| i["complete"].as_str()) {
                    p.edit.set(c);
                    p.sel = 0;
                    self.palette_query(false);
                }
            }
            _ => {
                if p.edit.key(k) == Some(true) {
                    self.palette_changed();
                }
            }
        }
    }

    pub fn palette_changed(&mut self) {
        let Some(p) = &mut self.palette else { return };
        if !p.edit.text.starts_with('/') {
            self.palette = None;
            return;
        }
        p.sel = 0;
        self.palette_query(false);
    }

    pub fn palette_accept(&mut self) {
        let Some(p) = &mut self.palette else { return };
        let Some(a) = p.items.get(p.sel).map(|i| i["action"].clone()) else { return };
        let t = |k: &str| a[k].as_str().unwrap_or("").to_owned();
        if a["type"] == "fill" {
            p.edit.set(&t("text"));
            p.sel = 0;
            return self.palette_query(false);
        }
        self.palette = None;
        self.palette_action(&t("type"), &t);
    }

    pub fn draw_palette(&mut self, f: &mut Frame) {
        let mouse = self.mouse;
        let Some(p) = &mut self.palette else { return };
        let rows = p.items.len().clamp(1, ROWS.min((f.h - 6).max(1) as usize));
        if p.sel < p.scroll { p.scroll = p.sel }
        if p.sel >= p.scroll + rows { p.scroll = p.sel + 1 - rows }
        p.scroll = p.scroll.min(p.items.len().saturating_sub(rows));
        let k = crate::scene::smooth(p.rise);
        f.dim(Rect::new(0, 0, f.w, f.h), 0.55 * k);
        let w = (f.w - 4).min(104);
        let h = rows as i32 + 4;
        let shown = ((h as f32) * k).ceil() as i32;
        let r = Rect::new((f.w - w) / 2, f.h - shown, w, h);
        f.fill(r, raised());
        self.hits.push((Rect::new(0, 0, f.w, f.h), Hit::Close));
        self.hits.push((r, Hit::None));
        let end = r.x + r.w - 2;
        // Opisy stoją w jednej kolumnie, za najdłuższą widoczną nazwą.
        let names = p.items.iter().skip(p.scroll).take(rows).map(|i| width(i["label"].as_str().unwrap_or(""))).max().unwrap_or(0);
        let column = r.x + 3 + names.clamp(14, r.w / 2) + 2;
        for i in 0..rows {
            let y = r.y + 1 + i as i32;
            let n = p.scroll + i;
            let Some(it) = p.items.get(n) else {
                f.text(r.x + 3, y, end, &p.empty, DIM, 0);
                break;
            };
            let hue = Section::from_id(it["section"].as_str().unwrap_or("")).hue();
            let line = Rect::new(r.x + 1, y, r.w - 2, 1);
            let on = n == p.sel;
            if on { f.fill(line, hue) } else if line.has(mouse.0, mouse.1) { f.fill(line, raised().mix(TEXT, 0.1)) }
            let (label, detail) = (it["label"].as_str().unwrap_or(""), it["detail"].as_str().unwrap_or(""));
            f.put(r.x + 1, y, '▌', hue, if on { hue } else { raised() });
            let room = end - r.x - 3 - if detail.is_empty() { 0 } else { width(detail).min(40) + 2 };
            let x = f.text(r.x + 3, y, end, &fit(label, room, true), if on { ground() } else { BRIGHT }, BOLD);
            f.text((x + 1).max(column), y, end, detail, if on { hue.mix(ground(), 0.72) } else { DIM }, 0);
            self.hits.push((line, Hit::Item(n)));
        }
        let y = r.y + rows as i32 + 2;
        let x = f.text(r.x + 3, y, end, &p.edit.text, BRIGHT, BOLD);
        let hint = "Tab uzupełnij   Enter wykonaj   Esc zamknij";
        let text = if x + width(hint) + 4 < end { hint } else { "" };
        f.text(end - width(text), y, end, text, DIM, 0);
        let start = "zacznij pisać, np. co, cd albo doctor";
        if p.edit.text == "/" && x + 3 + width(start) + 3 < end - width(text) {
            f.text(x + 3, y, end, start, DIM, 0);
        }
        f.cursor = Some((r.x + 3 + width(p.edit.before()), y));
    }
}
