//! Bezpieczeństwo oparte na mechanizmach Windows, nie na właściwościach języka.
#![cfg(windows)]
pub mod dpapi;
pub mod job;
pub mod secrets;
pub mod verify;

pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain([0]).collect()
}
