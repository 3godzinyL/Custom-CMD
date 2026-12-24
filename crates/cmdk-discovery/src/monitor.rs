//! Warstwa 5: tani odcisk środowiska. Zmiana odcisku oznacza, że warto przeskanować ponownie.
use crate::env_path;
use std::hash::{DefaultHasher, Hash, Hasher};

/// PATH i czasy modyfikacji jego katalogów: instalacja lub usunięcie programu zmienia jedno albo drugie.
pub fn fingerprint() -> u64 {
    let mut h = DefaultHasher::new();
    for d in env_path::dirs() {
        d.hash(&mut h);
        std::fs::metadata(&d).and_then(|m| m.modified()).ok().hash(&mut h);
    }
    h.finish()
}
