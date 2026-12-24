//! Szyfrowanie kluczem powiązanym z kontem Windows użytkownika.
use anyhow::{bail, Result};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 }
}

fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    unsafe {
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        v
    }
}

pub fn protect(data: &[u8]) -> Result<Vec<u8>> {
    let (input, mut out) = (blob(data), CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() });
    let ok = unsafe {
        CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
    };
    if ok == 0 {
        bail!("DPAPI: szyfrowanie nie powiodło się ({})", std::io::Error::last_os_error());
    }
    Ok(take(out))
}

pub fn unprotect(data: &[u8]) -> Result<Vec<u8>> {
    let (input, mut out) = (blob(data), CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() });
    let ok = unsafe {
        CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
    };
    if ok == 0 {
        bail!("DPAPI: odszyfrowanie nie powiodło się ({})", std::io::Error::last_os_error());
    }
    Ok(take(out))
}

#[cfg(test)]
mod tests {
    #[test]
    fn roundtrip() {
        let secret = "hasło zażółć".as_bytes();
        let enc = super::protect(secret).unwrap();
        assert!(!enc.windows(secret.len()).any(|w| w == secret));
        assert_eq!(super::unprotect(&enc).unwrap(), secret);
    }
}
