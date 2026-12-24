//! Schowek Windows (tekst Unicode).
use std::ptr::{copy_nonoverlapping, null_mut};
use windows_sys::Win32::Foundation::{GlobalFree, HANDLE};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

/// Schowek bywa przez chwilę zajęty przez inny program.
fn open() -> bool {
    (0..10).any(|i| {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        unsafe { OpenClipboard(null_mut()) != 0 }
    })
}

pub fn set(s: &str) -> bool {
    let wide: Vec<u16> = s.encode_utf16().chain([0]).collect();
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
        if mem.is_null() || !open() {
            return false;
        }
        copy_nonoverlapping(wide.as_ptr(), GlobalLock(mem) as *mut u16, wide.len());
        GlobalUnlock(mem);
        EmptyClipboard();
        let ok = !SetClipboardData(CF_UNICODETEXT as u32, mem as HANDLE).is_null();
        CloseClipboard();
        if !ok {
            GlobalFree(mem);
        }
        ok
    }
}

pub fn get() -> Option<String> {
    if !open() {
        return None;
    }
    unsafe {
        let mem = GetClipboardData(CF_UNICODETEXT as u32);
        let p = if mem.is_null() { null_mut() } else { GlobalLock(mem as _) as *mut u16 };
        let text = (!p.is_null()).then(|| {
            let all = std::slice::from_raw_parts(p, GlobalSize(mem as _) / 2);
            let s = String::from_utf16_lossy(&all[..all.iter().position(|c| *c == 0).unwrap_or(all.len())]);
            GlobalUnlock(mem as _);
            s
        });
        CloseClipboard();
        text
    }
}
