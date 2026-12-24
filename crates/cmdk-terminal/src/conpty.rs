//! Cienka warstwa nad API pseudokonsoli (Windows 10 1809+).
use anyhow::{bail, Context, Result};
use cmdk_security::job::Job;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{HANDLE, S_OK};
use windows_sys::Win32::System::Console::{
    ClosePseudoConsole, CreatePseudoConsole, ResizePseudoConsole, SetConsoleCtrlHandler, COORD, HPCON,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::*;

pub struct ConPty {
    /// `None` po zamknięciu; zamknięcie kończy dołączone procesy konsolowe.
    console: Mutex<Option<HPCON>>,
    process: OwnedHandle,
    pub pid: u32,
}

fn os_err(what: &str) -> anyhow::Error {
    anyhow::anyhow!("{what}: {}", std::io::Error::last_os_error())
}

fn pipe() -> Result<(OwnedHandle, OwnedHandle)> {
    let (mut r, mut w) = (null_mut(), null_mut());
    if unsafe { CreatePipe(&mut r, &mut w, null(), 0) } == 0 {
        return Err(os_err("CreatePipe"));
    }
    unsafe { Ok((OwnedHandle::from_raw_handle(r as RawHandle), OwnedHandle::from_raw_handle(w as RawHandle))) }
}

/// Blok środowiska: `KLUCZ=wartość\0…\0\0`, posortowany bez względu na wielkość liter.
fn env_block(overrides: &[(String, OsString)]) -> Vec<u16> {
    let mut map: BTreeMap<String, (OsString, OsString)> = BTreeMap::new();
    for (k, v) in std::env::vars_os() {
        map.insert(k.to_string_lossy().to_uppercase(), (k, v));
    }
    for (k, v) in overrides {
        map.insert(k.to_uppercase(), (k.into(), v.clone()));
    }
    let mut block = vec![];
    for (k, v) in map.values() {
        block.extend(k.encode_wide());
        block.push(b'=' as u16);
        block.extend(v.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

pub struct Spawned {
    pub pty: ConPty,
    pub output: File,
    pub input: File,
}

pub fn spawn(cmdline: &str, cwd: &Path, env: &[(String, OsString)], size: (u16, u16), job: &Job) -> Result<Spawned> {
    let (in_read, in_write) = pipe()?;
    let (out_read, out_write) = pipe()?;
    let mut console: HPCON = 0;
    let coord = COORD { X: size.0 as i16, Y: size.1 as i16 };
    let hr = unsafe {
        CreatePseudoConsole(coord, in_read.as_raw_handle() as HANDLE, out_write.as_raw_handle() as HANDLE, 0, &mut console)
    };
    if hr != S_OK {
        bail!("CreatePseudoConsole zwróciło 0x{hr:08X}. CMDK wymaga Windows 10 w wersji 1809 lub nowszej.");
    }
    drop((in_read, out_write));
    let guard = ConsoleGuard(console);

    let mut cmd: Vec<u16> = OsStr::new(cmdline).encode_wide().chain([0]).collect();
    let dir: Vec<u16> = cwd.as_os_str().encode_wide().chain([0]).collect();
    let env = env_block(env);
    let info = unsafe {
        let mut bytes = 0;
        InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut bytes);
        // usize zamiast u8, żeby bufor miał wyrównanie wskaźnika
        let mut attrs = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        let list: LPPROC_THREAD_ATTRIBUTE_LIST = attrs.as_mut_ptr().cast();
        if InitializeProcThreadAttributeList(list, 1, 0, &mut bytes) == 0 {
            return Err(os_err("InitializeProcThreadAttributeList"));
        }
        let ok = UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
            console as *const _,
            size_of::<HPCON>(),
            null_mut(),
            null(),
        );
        if ok == 0 {
            return Err(os_err("UpdateProcThreadAttribute"));
        }
        let mut si: STARTUPINFOEXW = zeroed();
        si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        // Puste uchwyty std: bez tego powłoka mogłaby odziedziczyć wyjście procesu-rodzica zamiast ConPTY.
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        si.lpAttributeList = list;
        let mut pi: PROCESS_INFORMATION = zeroed();
        // Flaga „ignoruj Ctrl+C” jest dziedziczona, więc zdejmujemy ją przed utworzeniem powłoki.
        SetConsoleCtrlHandler(None, 0);
        let ok = CreateProcessW(
            null(),
            cmd.as_mut_ptr(),
            null(),
            null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED,
            env.as_ptr().cast(),
            dir.as_ptr(),
            &si.StartupInfo,
            &mut pi,
        );
        let err = os_err("CreateProcess");
        DeleteProcThreadAttributeList(list);
        if ok == 0 {
            return Err(err).with_context(|| format!("Nie udało się uruchomić: {cmdline}"));
        }
        pi
    };
    let (process, thread) = unsafe {
        (OwnedHandle::from_raw_handle(info.hProcess as RawHandle), OwnedHandle::from_raw_handle(info.hThread as RawHandle))
    };
    // Proces startuje wstrzymany, więc żaden potomek nie zdąży powstać poza grupą.
    if let Err(e) = job.assign(process.as_raw_handle()) {
        unsafe { TerminateProcess(process.as_raw_handle() as HANDLE, 1) };
        return Err(e);
    }
    unsafe { ResumeThread(thread.as_raw_handle() as HANDLE) };
    std::mem::forget(guard);
    Ok(Spawned {
        pty: ConPty { console: Mutex::new(Some(console)), process, pid: info.dwProcessId },
        output: File::from(out_read),
        input: File::from(in_write),
    })
}

struct ConsoleGuard(HPCON);
impl Drop for ConsoleGuard {
    fn drop(&mut self) {
        unsafe { ClosePseudoConsole(self.0) };
    }
}

impl ConPty {
    pub fn resize(&self, cols: u16, rows: u16) {
        if let Some(c) = *self.console.lock().unwrap() {
            unsafe { ResizePseudoConsole(c, COORD { X: cols as i16, Y: rows as i16 }) };
        }
    }

    /// Czeka na koniec powłoki i zwraca jej kod wyjścia.
    pub fn wait(&self) -> u32 {
        let h = self.process.as_raw_handle() as HANDLE;
        let mut code = 0;
        unsafe {
            WaitForSingleObject(h, INFINITE);
            GetExitCodeProcess(h, &mut code);
        }
        code
    }

    pub fn close(&self) {
        // Na starszych Windows wywołanie czeka na opróżnienie wyjścia, dlatego blokadę zwalniamy przed nim.
        let taken = self.console.lock().unwrap().take();
        if let Some(c) = taken {
            unsafe { ClosePseudoConsole(c) };
        }
    }
}

impl Drop for ConPty {
    fn drop(&mut self) {
        self.close();
    }
}
