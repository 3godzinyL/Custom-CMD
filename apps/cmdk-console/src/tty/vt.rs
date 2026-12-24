//! Terminal po drugiej stronie potoków: wejście i wyjście to sekwencje VT.
//! Rozmiar podaje druga strona ciągiem `ESC [ 8 ; wiersze ; kolumny t`.
use super::{Act, Button, Code, Input, Key, Mouse};
use crate::app::Msg;
use std::io::{Read, Write};
use std::sync::mpsc::Sender;

pub struct Vt { pub size: (i32, i32) }

impl Vt {
    pub fn open(size: (i32, i32)) -> Self {
        let v = Self { size };
        v.write("\x1b[?1049h\x1b[?1003h\x1b[?1006h\x1b[?2004h\x1b[?1004h\x1b]0;CMDK\x07");
        v
    }
    pub fn write(&self, s: &str) {
        let mut o = std::io::stdout().lock();
        let _ = o.write_all(s.as_bytes()).and_then(|_| o.flush());
    }
    /// OSC 52, z treścią w Base64.
    pub fn copy(&self, s: &str) {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let b: String = s.as_bytes().chunks(3).flat_map(|c| {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            let ch = move |i: u32, on: bool| if on { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' };
            [ch(0, true), ch(1, true), ch(2, c.len() > 1), ch(3, c.len() > 2)]
        }).collect();
        self.write(&format!("\x1b]52;c;{b}\x07"));
    }
    pub fn listen(&self, tx: Sender<Msg>) {
        std::thread::spawn(move || {
            let mut buf = vec![0u8; 65536];
            let mut kept: Vec<u8> = vec![];
            let mut stdin = std::io::stdin().lock();
            loop {
                let n = match stdin.read(&mut buf) { Ok(n) if n > 0 => n, _ => break };
                kept.extend(&buf[..n]);
                let used = parse(&kept, &mut |i| drop(tx.send(Msg::Input(i))));
                kept.drain(..used);
            }
            let _ = tx.send(Msg::Input(Input::Closed));
        });
    }
}

/// Rozbiera bajty na zdarzenia i zwraca, ile zużył. Niedokończone sekwencje czekają na resztę.
pub fn parse(b: &[u8], emit: &mut dyn FnMut(Input)) -> usize {
    let mut i = 0;
    while i < b.len() {
        let rest = &b[i..];
        if rest.starts_with(b"\x1b[200~") {
            let Some(end) = rest.windows(6).position(|w| w == b"\x1b[201~") else { return i };
            emit(Input::Paste(String::from_utf8_lossy(&rest[6..end]).into_owned()));
            i += end + 6;
            continue;
        }
        if rest[0] == 0x1b && rest.len() > 1 {
            match rest[1] {
                b'[' | b'O' if rest.len() > 2 => {
                    let Some(end) = rest[2..].iter().position(|c| (0x40..=0x7e).contains(c)) else { return i };
                    sequence(&rest[2..2 + end], rest[2 + end], emit);
                    i += end + 3;
                    continue;
                }
                // Alt+klawisz
                c if c != 0x1b => {
                    let Some((mut k, n)) = single(&rest[1..]) else { return i };
                    k.alt = true;
                    emit(Input::Key(k));
                    i += 1 + n;
                    continue;
                }
                _ => {}
            }
        }
        let Some((k, n)) = single(rest) else { return i };
        emit(Input::Key(k));
        i += n;
    }
    i
}

fn single(b: &[u8]) -> Option<(Key, usize)> {
    let mut k = Key::plain(Code::Esc);
    k.code = match b[0] {
        0x1b => Code::Esc,
        b'\r' | b'\n' => Code::Enter,
        b'\t' => Code::Tab,
        0x7f => Code::Back,
        0 => { k.ctrl = true; Code::Char(' ') }
        c @ 1..=26 => { k.ctrl = true; Code::Char((c + 96) as char) }
        c @ 0x1c..=0x1f => { k.ctrl = true; Code::Char((c + 64) as char) }
        c => {
            let n = match c { 0..=0x7f => 1, 0xc0..=0xdf => 2, 0xe0..=0xef => 3, _ => 4 };
            let s = std::str::from_utf8(b.get(..n)?).ok().and_then(|s| s.chars().next());
            k.code = Code::Char(s.unwrap_or('?'));
            k.shift = s.is_some_and(|c| c.is_uppercase());
            return Some((k, n));
        }
    };
    Some((k, 1))
}

fn sequence(params: &[u8], last: u8, emit: &mut dyn FnMut(Input)) {
    let text = std::str::from_utf8(params).unwrap_or("");
    let n: Vec<i32> = text.trim_start_matches('<').split(';').map(|p| p.parse().unwrap_or(0)).collect();
    let get = |i: usize| n.get(i).copied().unwrap_or(0);
    if text.starts_with('<') {
        let b = get(0);
        let button = match b & 3 { 0 => Button::Left, 1 => Button::Middle, 2 => Button::Right, _ => Button::None };
        let (act, button) = match b {
            _ if b & 64 != 0 => (Act::Wheel(if b & 1 == 0 { 1 } else { -1 }), Button::None),
            _ if b & 32 != 0 && button == Button::None => (Act::Move, button),
            _ if b & 32 != 0 => (Act::Drag, button),
            _ => (if last == b'M' { Act::Down } else { Act::Up }, button),
        };
        return emit(Input::Mouse(Mouse { x: get(1) - 1, y: get(2) - 1, act, button, shift: b & 4 != 0 }));
    }
    let code = match last {
        b'A' => Code::Up,
        b'B' => Code::Down,
        b'C' => Code::Right,
        b'D' => Code::Left,
        b'H' => Code::Home,
        b'F' => Code::End,
        b'P'..=b'S' => Code::F(last - b'P' + 1),
        b'Z' => return emit(Input::Key(Key { shift: true, ..Key::plain(Code::Tab) })),
        b'I' => return emit(Input::Focus(true)),
        b'O' => return emit(Input::Focus(false)),
        b't' if get(0) == 8 => return emit(Input::Resize(get(2), get(1))),
        b'~' => match get(0) {
            2 => Code::Ins,
            3 => Code::Del,
            5 => Code::PgUp,
            6 => Code::PgDn,
            x @ 15 => Code::F(x as u8 - 10),
            x @ 17..=21 => Code::F(x as u8 - 11),
            x @ 23..=24 => Code::F(x as u8 - 12),
            _ => return,
        },
        _ => return,
    };
    let m = (get(1) - 1).max(0);
    emit(Input::Key(Key { code, shift: m & 1 != 0, alt: m & 2 != 0, ctrl: m & 4 != 0 }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(s: &str) -> Vec<Input> {
        let mut v = vec![];
        assert_eq!(parse(s.as_bytes(), &mut |i| v.push(i)), s.len());
        v
    }

    #[test]
    fn sequences_are_recognised() {
        assert_eq!(all("\x1b"), [Input::Key(Key::plain(Code::Esc))]);
        assert_eq!(all("\x1b[24~\x1b[A"), [Input::Key(Key::plain(Code::F(12))), Input::Key(Key::plain(Code::Up))]);
        assert_eq!(all("\x1b[1;5C"), [Input::Key(Key { ctrl: true, ..Key::plain(Code::Right) })]);
        assert_eq!(all("\x1bt"), [Input::Key(Key { alt: true, ..Key::plain(Code::Char('t')) })]);
        assert_eq!(all("ż"), [Input::Key(Key::plain(Code::Char('ż')))]);
        assert_eq!(all("\x1b[<0;10;5M"), [Input::Mouse(Mouse { x: 9, y: 4, act: Act::Down, button: Button::Left, shift: false })]);
        assert_eq!(all("\x1b[<35;1;1M"), [Input::Mouse(Mouse { x: 0, y: 0, act: Act::Move, button: Button::None, shift: false })]);
        assert_eq!(all("\x1b[200~a\rb\x1b[201~"), [Input::Paste("a\rb".into())]);
        assert_eq!(all("\x1b[8;40;150t"), [Input::Resize(150, 40)]);
    }

    #[test]
    fn split_input_waits_for_the_rest() {
        assert_eq!(parse(b"\x1b[1;5", &mut |_| panic!()), 0);
        assert_eq!(parse(&"ż".as_bytes()[..1], &mut |_| panic!()), 0);
    }
}
