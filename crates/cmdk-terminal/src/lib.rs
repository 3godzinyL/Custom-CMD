//! Terminal Engine: prawdziwa powłoka Windows w ConPTY.
//!
//! * [`conpty`] – pseudokonsola i proces powłoki
//! * [`capture`] – ustalanie, co użytkownik wpisał w wierszu poleceń
//! * [`session`] – sesja: stan, wyjście, historia przewijania, procesy potomne
#![cfg(windows)]
pub mod capture;
pub mod conpty;
pub mod session;
pub mod shell;
mod wine;

pub use session::{Event, Session, SessionInfo, SpawnOptions, State};
pub use shell::Shell;
