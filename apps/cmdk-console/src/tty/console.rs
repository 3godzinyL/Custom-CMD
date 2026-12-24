//! Prawdziwa konsola Windows: cmd.exe, Windows Terminal albo okno otwarte z Eksploratora.
use super::{Act, Button, Code, Input, Key, Mouse};
use crate::app::Msg;
use anyhow::{bail, Result};
use std::mem::zeroed;
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use windows_sys::Win32::Foundation::{HANDLE, HWND, INVALID_HANDLE_VALUE, RECT};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::System::Console::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GetClassNameW, GetWindowRect, IsZoomed, SetWindowPos, GA_ROOTOWNER, SWP_NOACTIVATE, SWP_NOZORDER};

const DOUBLE_CLICK: u32 = 2;
const MOVED: u32 = 1;
const WHEELED: u32 = 4;

pub struct Console { input: usize, output: usize }

/// Tryby sprzed startu. Przywracamy je także po panice i przy zamykaniu okna.
static SAVED: Mutex<Option<(usize, u32, usize, u32)>> = Mutex::new(None);

pub fn restore() {
    let Some((i, im, o, om)) = SAVED.lock().unwrap_or_else(|p| p.into_inner()).take() else { return };
    raw_write(o, "\x1b[0m\x1b[?25h\x1b[?1049l\x1b]0;\x07");
    unsafe {
        SetConsoleMode(o as HANDLE, om);
        SetConsoleMode(i as HANDLE, im);
    }
}

fn raw_write(h: usize, s: &str) {
    let wide: Vec<u16> = s.encode_utf16().collect();
    // Starsze konsole mają limit ok. 64 KB na wywołanie.
    let mut at = 0;
    while at < wide.len() {
        let mut end = (at + 16_000).min(wide.len());
        if end < wide.len() && (0xd800..0xdc00).contains(&wide[end - 1]) {
            end -= 1;
        }
        let mut done = 0;
        let ok = unsafe { WriteConsoleW(h as HANDLE, wide[at..].as_ptr(), (end - at) as u32, &mut done, std::ptr::null()) };
        if ok == 0 || done == 0 {
            return;
        }
        at += done as usize;
    }
}

/// Czy w tej konsoli działa już inny program, czyli czy uruchomiono nas z powłoki.
pub fn shared_console() -> bool {
    let mut pids = [0u32; 4];
    unsafe { GetConsoleProcessList(pids.as_mut_ptr(), 4) > 1 }
}

/// Okno otwarte dwuklikiem jest trochę większe od domyślnych 120×30, żeby karuzela i kafelki miały miejsce.
const ROOM: (i32, i32) = (132, 37);

fn class(w: HWND) -> String {
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(w, name.as_mut_ptr(), 64) };
    String::from_utf16_lossy(&name[..n.max(0) as usize])
}

/// Windows Terminal podstawia za okno konsoli ukryte okno zastępcze, którego właścicielem jest jego własne.
pub fn in_windows_terminal() -> bool {
    static KNOWN: OnceLock<bool> = OnceLock::new();
    *KNOWN.get_or_init(|| class(unsafe { GetConsoleWindow() }) == "PseudoConsoleWindow")
}

fn enlarge(output: HANDLE) {
    let Some((w, h, _)) = window(output as usize) else { return };
    // Ktoś, kto ustawił sobie własny, większy rozmiar, ma go zachować.
    if w > 120 || h > 30 { return }
    let own = unsafe { GetConsoleWindow() };
    match class(own).as_str() {
        "ConsoleWindowClass" => unsafe {
            let max = GetLargestConsoleWindowSize(output);
            let (w, h) = (ROOM.0.min(max.X as i32 - 2).max(w) as i16, ROOM.1.min(max.Y as i32 - 2).max(h) as i16);
            let mut i: CONSOLE_SCREEN_BUFFER_INFO = zeroed();
            if GetConsoleScreenBufferInfo(output, &mut i) == 0 { return }
            // Bufor nie może być mniejszy od okna, więc rośnie pierwszy.
            SetConsoleScreenBufferSize(output, COORD { X: w.max(i.dwSize.X), Y: h.max(i.dwSize.Y) });
            let top = i.srWindow.Top.min(i.dwSize.Y.max(h) - h);
            SetConsoleWindowInfo(output, 1, &SMALL_RECT { Left: 0, Top: top, Right: w - 1, Bottom: top + h - 1 });
        },
        // Terminal przypisuje właściciela chwilę po starcie programu.
        "PseudoConsoleWindow" => {
            let own = own as usize;
            std::thread::spawn(move || for _ in 0..12 {
                let host = unsafe { GetAncestor(own as HWND, GA_ROOTOWNER) };
                if class(host) == "CASCADIA_HOSTING_WINDOW_CLASS" {
                    return unsafe { stretch(host, w, h) };
                }
                std::thread::sleep(Duration::from_millis(80));
            });
        }
        _ => {}
    }
}

/// Windows Terminal nie zna polecenia zmiany rozmiaru, więc powiększamy jego okno proporcjonalnie do liczby znaków.
unsafe fn stretch(host: HWND, w: i32, h: i32) {
    let (mut r, mut m): (RECT, MONITORINFO) = (zeroed(), zeroed());
    m.cbSize = size_of::<MONITORINFO>() as u32;
    if IsZoomed(host) != 0 || GetWindowRect(host, &mut r) == 0 || GetMonitorInfoW(MonitorFromWindow(host, MONITOR_DEFAULTTONEAREST), &mut m) == 0 { return }
    let (work, wide, high) = (m.rcWork, r.right - r.left, r.bottom - r.top);
    let nw = (wide * ROOM.0 / w.max(1)).min(work.right - work.left);
    let nh = (high * ROOM.1 / h.max(1)).min(work.bottom - work.top);
    if w >= ROOM.0 || h >= ROOM.1 || nw < wide || nh < high { return }
    let (x, y) = (r.left.min(work.right - nw).max(work.left), r.top.min(work.bottom - nh).max(work.top));
    SetWindowPos(host, std::ptr::null_mut(), x, y, nw, nh, SWP_NOZORDER | SWP_NOACTIVATE);
}

impl Console {
    pub fn open() -> Result<Self> {
        unsafe {
            let (i, o) = (GetStdHandle(STD_INPUT_HANDLE), GetStdHandle(STD_OUTPUT_HANDLE));
            let (mut im, mut om) = (0, 0);
            if i == INVALID_HANDLE_VALUE || GetConsoleMode(i, &mut im) == 0 || GetConsoleMode(o, &mut om) == 0 {
                bail!("CMDK działa w oknie konsoli. Uruchom go bezpośrednio w cmd, PowerShell albo Windows Terminal, bez przekierowania wejścia i wyjścia.");
            }
            *SAVED.lock().unwrap() = Some((i as usize, im, o as usize, om));
            // Bez ENABLE_PROCESSED_INPUT Ctrl+C przychodzi jako klawisz. ENABLE_EXTENDED_FLAGS bez QUICK_EDIT oddaje nam mysz.
            SetConsoleMode(i, ENABLE_EXTENDED_FLAGS | ENABLE_MOUSE_INPUT | ENABLE_WINDOW_INPUT);
            if SetConsoleMode(o, ENABLE_PROCESSED_OUTPUT | ENABLE_WRAP_AT_EOL_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING | DISABLE_NEWLINE_AUTO_RETURN) == 0 {
                restore();
                bail!("Ta konsola nie obsługuje sekwencji sterujących. Wymagany jest Windows 10 w wersji 1809 lub nowszej z wyłączonym trybem „Użyj starszej wersji konsoli”.");
            }
            if !shared_console() { enlarge(o) }
            let c = Self { input: i as usize, output: o as usize };
            c.write("\x1b[?1049h\x1b]0;CMDK\x07");
            Ok(c)
        }
    }

    pub fn size(&self) -> (i32, i32) {
        window(self.output).map(|(w, h, _)| (w, h)).unwrap_or((120, 30))
    }

    pub fn write(&self, s: &str) {
        raw_write(self.output, s);
    }

    pub fn listen(&self, tx: Sender<Msg>) {
        let (input, output) = (self.input, self.output);
        std::thread::spawn(move || {
            let mut high = None;
            let mut buttons = 0;
            let mut last = window(output).map(|(w, h, _)| (w, h));
            let mut records: [INPUT_RECORD; 128] = unsafe { zeroed() };
            loop {
                let mut n = 0;
                if unsafe { ReadConsoleInputW(input as HANDLE, records.as_mut_ptr(), 128, &mut n) } == 0 {
                    let _ = tx.send(Msg::Input(Input::Closed));
                    return;
                }
                for r in &records[..n as usize] {
                    let ev = unsafe {
                        match r.EventType as u32 {
                            KEY_EVENT => key(&r.Event.KeyEvent, &mut high),
                            MOUSE_EVENT => mouse(&r.Event.MouseEvent, &mut buttons, window(output).map_or(0, |w| w.2)),
                            FOCUS_EVENT => Some((Input::Focus(r.Event.FocusEvent.bSetFocus != 0), 1)),
                            _ => None,
                        }
                    };
                    let Some((ev, times)) = ev else { continue };
                    for _ in 0..times {
                        if tx.send(Msg::Input(ev.clone())).is_err() {
                            return;
                        }
                    }
                }
                // Zdarzenie rozmiaru podaje bufor, a nie okno, i nie zawsze przychodzi. Pytamy sami.
                let now = window(output).map(|(w, h, _)| (w, h));
                if now != last {
                    last = now;
                    if let Some((w, h)) = now {
                        let _ = tx.send(Msg::Input(Input::Resize(w, h)));
                    }
                }
            }
        });
    }
}

/// Szerokość i wysokość okna oraz numer pierwszego widocznego wiersza bufora.
fn window(h: usize) -> Option<(i32, i32, i32)> {
    unsafe {
        let mut i: CONSOLE_SCREEN_BUFFER_INFO = zeroed();
        (GetConsoleScreenBufferInfo(h as HANDLE, &mut i) != 0).then(|| {
            let w = i.srWindow;
            ((w.Right - w.Left + 1) as i32, (w.Bottom - w.Top + 1) as i32, w.Top as i32)
        })
    }
}

unsafe fn key(k: &KEY_EVENT_RECORD, high: &mut Option<u16>) -> Option<(Input, u16)> {
    let unit = k.uChar.UnicodeChar;
    let vk = k.wVirtualKeyCode;
    // Alt+kod z klawiatury numerycznej oddaje znak przy puszczeniu Alta.
    let alt_code = k.bKeyDown == 0 && vk == VK_MENU && unit != 0;
    if k.bKeyDown == 0 && !alt_code {
        return None;
    }
    let s = k.dwControlKeyState;
    let (mut ctrl, mut alt) = (s & (LEFT_CTRL_PRESSED | RIGHT_CTRL_PRESSED) != 0, s & (LEFT_ALT_PRESSED | RIGHT_ALT_PRESSED) != 0);
    let shift = s & SHIFT_PRESSED != 0;
    let code = match vk {
        VK_RETURN => Code::Enter,
        VK_ESCAPE => Code::Esc,
        VK_TAB => Code::Tab,
        VK_BACK => Code::Back,
        VK_UP => Code::Up,
        VK_DOWN => Code::Down,
        VK_LEFT => Code::Left,
        VK_RIGHT => Code::Right,
        VK_HOME => Code::Home,
        VK_END => Code::End,
        VK_PRIOR => Code::PgUp,
        VK_NEXT => Code::PgDn,
        VK_INSERT => Code::Ins,
        VK_DELETE => Code::Del,
        VK_F1..=VK_F12 => Code::F((vk - VK_F1 + 1) as u8),
        _ => {
            let c = match unit {
                0xd800..=0xdbff => {
                    *high = Some(unit);
                    return None;
                }
                0xdc00..=0xdfff => char::decode_utf16([high.take()?, unit]).next()?.ok()?,
                // Ctrl+litera przychodzi jako znak sterujący, Ctrl+cyfra bez znaku.
                0..=31 if ctrl => match vk {
                    VK_A..=VK_Z => (vk as u8).to_ascii_lowercase() as char,
                    VK_0..=VK_9 => vk as u8 as char,
                    VK_SPACE => ' ',
                    VK_OEM_4 => '[',
                    VK_OEM_5 => '\\',
                    VK_OEM_6 => ']',
                    VK_OEM_COMMA => ',',
                    VK_OEM_PERIOD => '.',
                    VK_OEM_MINUS => '-',
                    _ => return None,
                },
                0..=31 => return None,
                u => char::from_u32(u as u32)?,
            };
            // AltGr to Ctrl+Alt ze znakiem (ą, ę, @…): zwykłe pisanie, nie skrót.
            if (ctrl && alt && unit >= 32) || alt_code {
                (ctrl, alt) = (false, false);
            }
            Code::Char(c)
        }
    };
    Some((Input::Key(Key { code, ctrl, alt, shift }), k.wRepeatCount.clamp(1, 50)))
}

unsafe fn mouse(m: &MOUSE_EVENT_RECORD, held: &mut u32, top: i32) -> Option<(Input, u16)> {
    let (x, y) = (m.dwMousePosition.X as i32, m.dwMousePosition.Y as i32 - top);
    let shift = m.dwControlKeyState & SHIFT_PRESSED != 0;
    let which = |b: u32| match b {
        b if b & FROM_LEFT_1ST_BUTTON_PRESSED != 0 => Button::Left,
        b if b & RIGHTMOST_BUTTON_PRESSED != 0 => Button::Right,
        b if b & FROM_LEFT_2ND_BUTTON_PRESSED != 0 => Button::Middle,
        _ => Button::None,
    };
    let now = m.dwButtonState & 0xffff;
    let (act, button) = match m.dwEventFlags {
        WHEELED => {
            // Pół obrotu na touchpadzie też liczymy jako krok.
            let delta = (m.dwButtonState >> 16) as i16 as i32;
            (Act::Wheel(if delta > 0 { (delta / 120).max(1) } else { (delta / 120).min(-1) }), Button::None)
        }
        MOVED if now == 0 => (Act::Move, Button::None),
        MOVED => (Act::Drag, which(now)),
        0 | DOUBLE_CLICK => {
            let changed = now ^ *held;
            *held = now;
            if changed & now != 0 { (Act::Down, which(changed & now)) } else { (Act::Up, which(changed)) }
        }
        _ => return None,
    };
    Some((Input::Mouse(Mouse { x, y, act, button, shift }), 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(vk: u16, ch: u16, state: u32) -> Option<Key> {
        let k = KEY_EVENT_RECORD { bKeyDown: 1, wRepeatCount: 1, wVirtualKeyCode: vk, wVirtualScanCode: 0, uChar: KEY_EVENT_RECORD_0 { UnicodeChar: ch }, dwControlKeyState: state };
        match unsafe { key(&k, &mut None) } { Some((Input::Key(k), _)) => Some(k), _ => None }
    }

    #[test]
    fn altgr_types_polish_letters_and_left_alt_is_a_shortcut() {
        let a = press(VK_A, 'ą' as u16, LEFT_CTRL_PRESSED | RIGHT_ALT_PRESSED).unwrap();
        assert_eq!((a.typed(), a.ctrl, a.alt), (Some('ą'), false, false));
        assert_eq!(press(VK_T, 't' as u16, LEFT_ALT_PRESSED).unwrap().chord(), "Alt+T");
        assert_eq!(press(VK_C, 3, LEFT_CTRL_PRESSED).unwrap().encode(false), "\x03");
        assert!(press(VK_SHIFT, 0, SHIFT_PRESSED).is_none());
    }

    #[test]
    fn mouse_records_become_clicks_and_wheel_steps() {
        let mut held = 0;
        let mut m = |buttons: u32, flags: u32| {
            let r = MOUSE_EVENT_RECORD { dwMousePosition: COORD { X: 5, Y: 107 }, dwButtonState: buttons, dwControlKeyState: 0, dwEventFlags: flags };
            match unsafe { mouse(&r, &mut held, 100) } { Some((Input::Mouse(m), _)) => (m.x, m.y, m.act, m.button), _ => panic!() }
        };
        assert_eq!(m(1, 0), (5, 7, Act::Down, Button::Left));
        assert_eq!(m(1, MOVED).2, Act::Drag);
        assert_eq!(m(0, 0), (5, 7, Act::Up, Button::Left));
        assert_eq!(m((-120i32 as u32) << 16, WHEELED).2, Act::Wheel(-1));
        assert_eq!(m(120 << 16, WHEELED).2, Act::Wheel(1));
    }
}
