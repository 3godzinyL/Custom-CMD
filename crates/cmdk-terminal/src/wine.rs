//! Zgodność z Wine, na którym uruchamiamy testy poza Windows. Na Windows ten kod nic nie robi.
use std::borrow::Cow;
use std::sync::OnceLock;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

pub fn is_wine() -> bool {
    static WINE: OnceLock<bool> = OnceLock::new();
    *WINE.get_or_init(|| unsafe {
        let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
        !ntdll.is_null() && GetProcAddress(ntdll, c"wine_get_version".as_ptr().cast()).is_some()
    })
}

/// conhost z Wine uznaje bajt 0x03 za koniec strumienia i zamyka konsolę.
/// Poprzedzony Esc trafia w nim do ścieżki klawiatury i wywołuje zwykłe Ctrl+C.
pub fn encode_input(data: &[u8]) -> Cow<'_, [u8]> {
    if !data.contains(&3) || !is_wine() {
        return Cow::Borrowed(data);
    }
    Cow::Owned(data.iter().flat_map(|&b| if b == 3 { vec![0x1b, 3] } else { vec![b] }).collect())
}
