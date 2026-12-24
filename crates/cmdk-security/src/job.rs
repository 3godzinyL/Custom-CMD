//! Windows Job Objects: grupowanie procesów potomnych sesji.
use anyhow::{bail, Result};
use std::mem::{size_of, zeroed};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, WaitForSingleObject,
};
use windows_sys::Win32::System::IO::{CreateIoCompletionPort, GetQueuedCompletionStatus, PostQueuedCompletionStatus};

const STILL_ACTIVE: u32 = 259;
/// winnt.h; w windows-sys siedzi w osobnym, dużym module.
const JOB_OBJECT_MSG_NEW_PROCESS: u32 = 6;
/// Komunikat własny: prośba o zakończenie wątku nasłuchu.
const MSG_STOP: u32 = u32::MAX;

#[derive(Default, Clone, Copy)]
pub struct JobOptions {
    /// Zabij wszystko, gdy zniknie ostatni uchwyt. Dla krótkich zadań w tle, nie dla terminala:
    /// uruchomione z niego okna (np. `code .`) mają przeżyć zamknięcie karty.
    pub kill_on_close: bool,
    /// Limit pamięci całej grupy w bajtach.
    pub memory_limit: Option<usize>,
}

pub struct Job {
    handle: OwnedHandle,
    port: Option<OwnedHandle>,
}

pub struct ChildProcess {
    pub pid: u32,
    handle: OwnedHandle,
}

impl ChildProcess {
    pub fn open(pid: u32) -> Option<Self> {
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!h.is_null()).then(|| Self { pid, handle: unsafe { OwnedHandle::from_raw_handle(h as RawHandle) } })
    }

    /// `None`, dopóki proces działa.
    pub fn exit_code(&self) -> Option<u32> {
        let mut code = 0;
        let ok = unsafe { GetExitCodeProcess(self.handle.as_raw_handle() as HANDLE, &mut code) };
        (ok != 0 && code != STILL_ACTIVE).then_some(code)
    }

    /// Chwila utworzenia. Razem z PID jednoznacznie wskazuje proces, bo sam PID bywa używany ponownie.
    pub fn started(&self) -> Option<i64> {
        let mut t: [FILETIME; 4] = unsafe { zeroed() };
        let [a, b, c, d] = &mut t;
        let ok = unsafe { GetProcessTimes(self.handle.as_raw_handle() as HANDLE, a, b, c, d) };
        (ok != 0).then(|| (t[0].dwHighDateTime as i64) << 32 | t[0].dwLowDateTime as i64)
    }

    pub fn image_path(&self) -> Option<std::path::PathBuf> {
        let mut buf = vec![0u16; 32_768];
        let mut len = buf.len() as u32;
        let ok = unsafe {
            QueryFullProcessImageNameW(self.handle.as_raw_handle() as HANDLE, 0, buf.as_mut_ptr(), &mut len)
        };
        (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]).into())
    }
}

/// Kończy proces i potwierdza, że naprawdę się skończył: `TerminateProcess` tylko zleca zakończenie.
pub fn kill(pid: u32) -> bool {
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return false;
        }
        let h = OwnedHandle::from_raw_handle(h as RawHandle);
        let h = h.as_raw_handle() as HANDLE;
        (0..5).any(|_| TerminateProcess(h, 1) != 0 && WaitForSingleObject(h, 300) == WAIT_OBJECT_0)
    }
}

impl Job {
    pub fn new(opts: JobOptions) -> Result<Self> {
        unsafe {
            let h = CreateJobObjectW(null(), null());
            if h.is_null() {
                bail!("CreateJobObject: {}", std::io::Error::last_os_error());
            }
            let handle = OwnedHandle::from_raw_handle(h as RawHandle);
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            let flags = &mut info.BasicLimitInformation.LimitFlags;
            *flags = JOB_OBJECT_LIMIT_BREAKAWAY_OK;
            if opts.kill_on_close {
                *flags |= JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            }
            if let Some(m) = opts.memory_limit {
                *flags |= JOB_OBJECT_LIMIT_JOB_MEMORY;
                info.JobMemoryLimit = m;
            }
            let ok = SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 {
                bail!("SetInformationJobObject: {}", std::io::Error::last_os_error());
            }
            Ok(Self { handle, port: None })
        }
    }

    /// Włącza powiadomienia o nowych procesach. Wywołać przed `assign`.
    pub fn with_events(mut self) -> Result<Self> {
        unsafe {
            let p = CreateIoCompletionPort(INVALID_HANDLE_VALUE, null_mut(), 0, 1);
            if p.is_null() {
                bail!("CreateIoCompletionPort: {}", std::io::Error::last_os_error());
            }
            let port = OwnedHandle::from_raw_handle(p as RawHandle);
            let assoc = JOBOBJECT_ASSOCIATE_COMPLETION_PORT { CompletionKey: null_mut(), CompletionPort: p };
            let ok = SetInformationJobObject(
                self.raw(),
                JobObjectAssociateCompletionPortInformation,
                (&raw const assoc).cast(),
                size_of::<JOBOBJECT_ASSOCIATE_COMPLETION_PORT>() as u32,
            );
            if ok == 0 {
                bail!("JobObject (port zdarzeń): {}", std::io::Error::last_os_error());
            }
            self.port = Some(port);
        }
        Ok(self)
    }

    fn raw(&self) -> HANDLE {
        self.handle.as_raw_handle() as HANDLE
    }

    pub fn assign(&self, process: RawHandle) -> Result<()> {
        if unsafe { AssignProcessToJobObject(self.raw(), process as HANDLE) } == 0 {
            bail!("AssignProcessToJobObject: {}", std::io::Error::last_os_error());
        }
        Ok(())
    }

    /// Blokuje i woła `on_new(pid)` dla każdego nowego procesu, aż do `stop_events`.
    pub fn watch(&self, mut on_new: impl FnMut(u32)) {
        let Some(port) = &self.port else { return };
        loop {
            let (mut msg, mut key, mut data) = (0u32, 0usize, null_mut());
            let ok = unsafe {
                GetQueuedCompletionStatus(port.as_raw_handle() as HANDLE, &mut msg, &mut key, &mut data, u32::MAX)
            };
            if ok == 0 || msg == MSG_STOP {
                return;
            }
            if msg == JOB_OBJECT_MSG_NEW_PROCESS {
                on_new(data as usize as u32);
            }
        }
    }

    pub fn stop_events(&self) {
        if let Some(p) = &self.port {
            unsafe { PostQueuedCompletionStatus(p.as_raw_handle() as HANDLE, MSG_STOP, 0, null()) };
        }
    }

    pub fn pids(&self) -> Vec<u32> {
        #[repr(C)]
        struct List {
            assigned: u32,
            count: u32,
            ids: [usize; 1024],
        }
        let mut list: Box<List> = Box::new(unsafe { zeroed() });
        let ok = unsafe {
            QueryInformationJobObject(
                self.raw(),
                JobObjectBasicProcessIdList,
                (&raw mut *list).cast(),
                size_of::<List>() as u32,
                null_mut(),
            )
        };
        if ok == 0 {
            return vec![];
        }
        list.ids[..(list.count as usize).min(1024)].iter().map(|&p| p as u32).collect()
    }

    pub fn terminate(&self) {
        unsafe { TerminateJobObject(self.raw(), 1) };
    }
}
