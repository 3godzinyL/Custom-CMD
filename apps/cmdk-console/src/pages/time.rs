//! Daty i czasy w zapisie dla człowieka.
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn local(ms: i64) -> SYSTEMTIME {
    let t = ((ms + 11_644_473_600_000) * 10_000) as u64;
    let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    unsafe {
        let (mut utc, mut out) = (std::mem::zeroed(), std::mem::zeroed());
        FileTimeToSystemTime(&ft, &mut utc);
        if SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut out) == 0 { utc } else { out }
    }
}

pub fn date(ms: i64) -> String {
    let t = local(ms);
    format!("{}.{:02}.{} {:02}:{:02}", t.wDay, t.wMonth, t.wYear, t.wHour, t.wMinute)
}

/// Początek dzisiejszego dnia w czasie lokalnym.
pub fn midnight() -> i64 {
    let n = now();
    let t = local(n);
    n - ((t.wHour as i64 * 60 + t.wMinute as i64) * 60 + t.wSecond as i64) * 1000 - t.wMilliseconds as i64
}

pub fn ago(ms: i64) -> String {
    match (now() - ms) / 60_000 {
        i64::MIN..=0 => "przed chwilą".into(),
        m @ 1..=59 => format!("{m} min temu"),
        m if m < 24 * 60 => format!("{} godz. temu", m / 60),
        m if m < 48 * 60 => "wczoraj".into(),
        m if m < 30 * 24 * 60 => format!("{} dni temu", m / 1440),
        _ => date(ms).split(' ').next().unwrap_or("").to_owned(),
    }
}

pub fn duration(ms: i64) -> String {
    match ms {
        i64::MIN..=999 => format!("{ms} ms"),
        1000..=59_999 => format!("{:.1} s", ms as f64 / 1000.0).replace('.', ","),
        60_000..=3_599_999 => format!("{} min {} s", ms / 60_000, ms / 1000 % 60),
        _ => format!("{} godz. {} min", ms / 3_600_000, ms / 60_000 % 60),
    }
}

pub fn bytes(n: f64) -> String {
    let (mut n, mut u) = (n, 0);
    while n >= 1024.0 && u < 4 { n /= 1024.0; u += 1 }
    let unit = ["B", "KB", "MB", "GB", "TB"][u];
    if n < 10.0 && u > 0 { format!("{n:.1} {unit}").replace('.', ",") } else { format!("{n:.0} {unit}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times_are_readable() {
        assert_eq!(duration(1500), "1,5 s");
        assert_eq!(duration(125_000), "2 min 5 s");
        assert_eq!(ago(now() - 3 * 60_000), "3 min temu");
        assert_eq!(bytes(2_600_000.0), "2,5 MB");
        assert!(midnight() <= now() && now() - midnight() < 25 * 3_600_000);
        assert!(date(0).contains("1970"));
    }
}
