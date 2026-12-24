//! Sesja terminala. Żyje w procesie głównym, więc przetrwa przeładowanie albo awarię interfejsu:
//! po powrocie UI odtwarza ekran z [`Session::snapshot`].
use crate::capture::{self, Line};
use crate::conpty::{self, ConPty};
use crate::shell::Shell;
use anyhow::{bail, Result};
use base64::Engine as _;
use cmdk_security::job::{ChildProcess, Job, JobOptions};
use cmdk_security::verify::{self, Kind};
use serde::Serialize;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{sync_channel, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Ile wyjścia trzymamy do odtworzenia widoku.
const SCROLLBACK_BYTES: usize = 1 << 20;
/// Tyle danych może czekać na potwierdzenie z interfejsu, zanim wstrzymamy odczyt.
const MAX_UNACKED: usize = 2 << 20;
const BATCH: Duration = Duration::from_millis(4);
/// Ile czekamy na znacznik promptu, zanim uznamy sam jego kształt.
const UNMARKED_PROMPT_DELAY: Duration = Duration::from_millis(60);
const BATCH_BYTES: usize = 64 << 10;

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Starting,
    /// Powłoka czeka na polecenie.
    Prompt,
    Running,
    Exited,
}

#[derive(Clone, Debug)]
pub enum Event {
    Output { seq: u64, data: String },
    State { state: State, cwd: PathBuf },
    CommandStarted { token: u64, command: String, cwd: PathBuf, started_at: i64 },
    CommandFinished { token: u64, command: Option<String>, duration: Duration, exit_code: Option<i64> },
    Exited { code: u32 },
}

pub type Sink = Arc<dyn Fn(&str, Event) + Send + Sync>;

pub struct SpawnOptions {
    pub id: String,
    pub shell: Shell,
    pub cwd: PathBuf,
    pub size: (u16, u16),
    pub env: Vec<(String, OsString)>,
    pub utf8: bool,
    pub doskey: Option<PathBuf>,
    pub memory_limit: Option<usize>,
    /// Polecenie wykonywane przy pierwszym prompcie.
    pub run: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: String,
    pub shell: Shell,
    pub title: String,
    pub cwd: String,
    pub state: State,
    pub running: Option<String>,
    pub started_at: i64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    pub path: String,
    pub is_shell: bool,
}

struct Running {
    token: u64,
    command: String,
    since: Instant,
}

#[derive(Default)]
struct Marks {
    seen: Vec<Mark>,
    /// Prompt zaczął się od 133;D. Samo 133;B to przerysowany wiersz: konsola wysyła go
    /// drugi raz, gdy długie polecenie zawija się do następnego wiersza.
    prompt_open: bool,
}

enum Mark {
    PromptEnd,
    Cwd(PathBuf),
    /// PowerShell podaje treść i kod ostatniego polecenia.
    Reported { code: i64, command: String },
}

impl vt100::Callbacks for Marks {
    fn unhandled_osc(&mut self, _: &mut vt100::Screen, params: &[&[u8]]) {
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        match params {
            [b"133", b"D", ..] => self.prompt_open = true,
            [b"133", b"B", ..] => {
                if std::mem::take(&mut self.prompt_open) {
                    self.seen.push(Mark::PromptEnd);
                }
            }
            // Ścieżka może zawierać średnik, a parser dzieli po nim parametry.
            [b"9", b"9", rest @ ..] if !rest.is_empty() => {
                self.seen.push(Mark::Cwd(text(&rest.join(&b';')).trim_matches('"').into()))
            }
            [b"7770", code, b64] => {
                let command = base64::engine::general_purpose::STANDARD.decode(b64).unwrap_or_default();
                self.seen.push(Mark::Reported { code: text(code).parse().unwrap_or(1), command: text(&command) });
            }
            _ => {}
        }
    }
}

struct Inner {
    vt: vt100::Parser<Marks>,
    state: State,
    cwd: PathBuf,
    /// Tekst promptu zapamiętany w chwili znacznika 133;B.
    prompt: Option<String>,
    /// Powłoka wysłała choć jeden znacznik, więc następny prompt też go zapowie.
    marked: bool,
    /// Porcja wyjścia, której prompt bez znacznika już uznano. Drugi raz zakończyłby następne polecenie.
    settled: u64,
    line: Line,
    current: Option<Running>,
    reported: Option<(i64, String)>,
    /// Kolejne wiersze wklejone razem z pierwszym.
    pasted: VecDeque<String>,
    startup: Option<String>,
    scrollback: VecDeque<String>,
    scrollback_bytes: usize,
    seq: u64,
    unacked: usize,
    last_output: Instant,
    children: Vec<ChildProcess>,
    next_token: u64,
}

pub struct Session {
    pub id: String,
    pub shell: Shell,
    started_at: i64,
    pty: ConPty,
    job: Job,
    input: Mutex<File>,
    inner: Mutex<Inner>,
    /// Trzymana od zmiany stanu do jej ogłoszenia, żeby zdarzenia szły w kolejności zmian.
    /// Zawsze zajmowana przed `inner`, nigdy podczas zapisu do konsoli.
    order: Mutex<()>,
    acked: Condvar,
    sink: Sink,
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

impl Session {
    pub fn spawn(opts: SpawnOptions, sink: Sink) -> Result<Arc<Self>> {
        if !opts.cwd.is_dir() {
            bail!("Katalog nie istnieje: {}", opts.cwd.display());
        }
        let size = (opts.size.0.clamp(20, 1000), opts.size.1.clamp(4, 500));
        let launch = opts.shell.launch(opts.utf8, opts.doskey.as_deref())?;
        let mut env = opts.env;
        env.extend(launch.env);
        env.extend([
            ("CMDK_SESSION".to_owned(), OsString::from(&opts.id)),
            ("TERM_PROGRAM".to_owned(), "CMDK".into()),
            ("COLORTERM".to_owned(), "truecolor".into()),
        ]);
        let job = Job::new(JobOptions { kill_on_close: false, memory_limit: opts.memory_limit })?.with_events()?;
        let conpty::Spawned { pty, output, input } = conpty::spawn(&launch.cmdline, &opts.cwd, &env, size, &job)?;

        let session = Arc::new(Self {
            id: opts.id,
            shell: opts.shell,
            started_at: now_ms(),
            pty,
            job,
            input: Mutex::new(input),
            inner: Mutex::new(Inner {
                vt: vt100::Parser::new_with_callbacks(size.1, size.0, 0, Marks::default()),
                state: State::Starting,
                cwd: opts.cwd,
                prompt: None,
                marked: false,
                settled: 0,
                line: Line::default(),
                current: None,
                reported: None,
                pasted: VecDeque::new(),
                startup: opts.run,
                scrollback: VecDeque::new(),
                scrollback_bytes: 0,
                seq: 0,
                unacked: 0,
                last_output: Instant::now(),
                children: vec![],
                next_token: 1,
            }),
            order: Mutex::new(()),
            acked: Condvar::new(),
            sink,
        });
        session.clone().start_threads(output);
        Ok(session)
    }

    fn start_threads(self: Arc<Self>, mut output: File) {
        let (tx, rx) = sync_channel::<Vec<u8>>(64);
        std::thread::spawn(move || {
            let mut buf = vec![0u8; BATCH_BYTES];
            while let Ok(n) = output.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });

        let s = self.clone();
        let pump = std::thread::spawn(move || {
            let mut carry: Vec<u8> = vec![];
            while let Ok(first) = rx.recv() {
                carry.extend(first);
                // ConPTY pisze drobnymi porcjami; sklejamy je w jedną klatkę dla interfejsu.
                let deadline = Instant::now() + BATCH;
                while carry.len() < BATCH_BYTES {
                    match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                        Ok(more) => carry.extend(more),
                        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
                    }
                }
                let text = take_utf8(&mut carry);
                if !text.is_empty() {
                    s.on_output(text);
                }
            }
        });

        let s = self.clone();
        std::thread::spawn(move || {
            s.job.watch(|pid| {
                // Interesują nas tylko procesy uruchomione bezpośrednio przez powłokę.
                if pid != s.pty.pid && cmdk_native::process_parent(pid) == Some(s.pty.pid) {
                    if let Some(c) = ChildProcess::open(pid) {
                        s.lock().children.push(c);
                    }
                }
            });
        });

        std::thread::spawn(move || {
            let code = self.pty.wait();
            // Zamknięcie konsoli kończy potok wyjścia; czekamy, aż trafi do UI w całości.
            self.pty.close();
            let _ = pump.join();
            self.job.stop_events();
            let _order = self.ordered();
            let (finished, cwd) = {
                let mut g = self.lock();
                g.state = State::Exited;
                (Self::finish_command(&mut g), g.cwd.clone())
            };
            if let Some(e) = finished {
                self.emit(e);
            }
            self.emit(Event::State { state: State::Exited, cwd });
            self.emit(Event::Exited { code });
        });
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn ordered(&self) -> MutexGuard<'_, ()> {
        self.order.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn emit(&self, e: Event) {
        (self.sink)(&self.id, e);
    }

    fn on_output(self: &Arc<Self>, text: String) {
        let mut g = self.lock();
        g.vt.process(text.as_bytes());
        g.last_output = Instant::now();
        g.seq += 1;
        g.unacked += text.len();
        g.scrollback_bytes += text.len();
        g.scrollback.push_back(text.clone());
        while g.scrollback_bytes > SCROLLBACK_BYTES {
            let Some(old) = g.scrollback.pop_front() else { break };
            g.scrollback_bytes -= old.len();
        }
        let seq = g.seq;
        let marks = std::mem::take(&mut g.vt.callbacks_mut().seen);
        let prompts = marks.iter().filter(|m| matches!(m, Mark::PromptEnd)).count();
        if prompts > 1 {
            // Kilka szybkich poleceń w jednej porcji: nie wiadomo, który proces należał do którego.
            g.children.clear();
        }
        // Własny PROMPT może usunąć znaczniki. Wtedy rozpoznajemy domyślny kształt `katalog>`.
        let maybe_prompt = prompts == 0 && g.state != State::Prompt && self.shell == Shell::Cmd && {
            let (text, at_end) = logical_line(g.vt.screen());
            at_end && text.ends_with('>')
        };
        drop(g);
        self.emit(Event::Output { seq, data: text });
        for m in marks {
            match m {
                Mark::Cwd(p) => self.lock().cwd = p,
                Mark::Reported { code, command } => self.lock().reported = Some((code, command)),
                Mark::PromptEnd => {
                    self.lock().marked = true;
                    self.on_prompt();
                }
            }
        }
        if maybe_prompt {
            // Znacznik mógł utknąć w następnej porcji. Uznany za późno zakończyłby już kolejne polecenie,
            // więc kształt promptu liczy się dopiero wtedy, gdy przez chwilę nic więcej nie przyszło.
            let s = self.clone();
            std::thread::spawn(move || {
                std::thread::sleep(UNMARKED_PROMPT_DELAY);
                if s.settle_unmarked_prompt(seq) {
                    s.on_prompt();
                }
            });
        }

        // Kontrola przepływu: `type duzy.log` nie może zalać okna. Bez podłączonego UI nie blokujemy.
        let mut g = self.lock();
        while g.unacked > MAX_UNACKED {
            let (next, timeout) =
                self.acked.wait_timeout(g, Duration::from_secs(3)).unwrap_or_else(|p| p.into_inner());
            g = next;
            if timeout.timed_out() {
                g.unacked = 0;
            }
        }
    }

    /// Prompt bez znacznika: ekran kończy się na `katalog>`, a wyjście od porcji `seq` stoi.
    fn settle_unmarked_prompt(&self, seq: u64) -> bool {
        let Some(cwd) = cmdk_native::process_cwd(self.pty.pid) else { return false };
        let mut g = self.lock();
        if g.seq != seq || g.settled == seq || matches!(g.state, State::Prompt | State::Exited) {
            return false;
        }
        let (text, _) = logical_line(g.vt.screen());
        let matches = text.strip_suffix('>').is_some_and(|t| t.eq_ignore_ascii_case(&cwd.to_string_lossy()));
        if matches {
            g.cwd = cwd;
            g.state = State::Prompt;
            g.settled = seq;
        }
        matches
    }

    fn on_prompt(self: &Arc<Self>) {
        let _order = self.ordered();
        let mut g = self.lock();
        let finished = Self::finish_command(&mut g);
        let typed_ahead = !g.line.is_untouched();
        g.prompt = (!typed_ahead).then(|| logical_line(g.vt.screen()).0);
        // Znaki wpisane w trakcie działania programu powłoka dopisze do wiersza sama.
        if typed_ahead {
            g.line.mark_complex();
        }
        g.state = State::Prompt;
        let cwd = g.cwd.clone();
        let next_pasted = g.pasted.pop_front();
        let startup = g.startup.take();
        let started = next_pasted.and_then(|c| self.begin(&mut g, c));
        let state = g.state;
        drop(g);
        if let Some(e) = finished {
            self.emit(e);
        }
        self.emit(Event::State { state, cwd });
        if let Some(e) = started {
            self.emit(e);
        }
        if let Some(cmd) = startup {
            // Osobny wątek: jesteśmy w wątku wyjścia, a zapis do konsoli może czekać na jego opróżnienie.
            let s = self.clone();
            std::thread::spawn(move || s.run(&cmd));
        }
    }

    fn finish_command(g: &mut Inner) -> Option<Event> {
        let reported = g.reported.take();
        let children = std::mem::take(&mut g.children);
        let cur = g.current.take()?;
        // cmd.exe nie udostępnia ERRORLEVEL z zewnątrz, więc bierzemy kod ostatniego procesu,
        // który sam uruchomił. Polecenia wbudowane (cd, echo) nie mają własnego kodu.
        let from_child = children.iter().rev().find_map(ChildProcess::exit_code).map(|c| c as i32 as i64);
        let (exit_code, command) = match reported {
            Some((code, cmd)) => (Some(code), Some(cmd).filter(|c| !c.is_empty() && *c != cur.command)),
            None => (from_child, None),
        };
        Some(Event::CommandFinished { token: cur.token, command, duration: cur.since.elapsed(), exit_code })
    }

    fn begin(&self, g: &mut Inner, command: String) -> Option<Event> {
        g.state = State::Running;
        g.line.reset();
        g.children.clear();
        let command = command.trim().to_owned();
        if command.is_empty() {
            return None;
        }
        let token = g.next_token;
        g.next_token += 1;
        g.current = Some(Running { token, command: command.clone(), since: Instant::now() });
        Some(Event::CommandStarted { token, command, cwd: g.cwd.clone(), started_at: now_ms() })
    }

    /// Surowe wejście z klawiatury. Wywołania dla jednej sesji muszą przychodzić po kolei.
    pub fn write(self: &Arc<Self>, data: &str) -> Result<()> {
        // Ktoś pisze przy widocznym prompcie bez znaczników: nie ma na co czekać, to już wiersz polecenia.
        let visible = {
            let g = self.lock();
            let waiting = self.shell == Shell::Cmd && !g.marked && !matches!(g.state, State::Prompt | State::Exited) && g.line.is_untouched();
            waiting.then(|| (g.seq, logical_line(g.vt.screen()))).filter(|(_, (text, at_end))| *at_end && text.ends_with('>')).map(|v| v.0)
        };
        if visible.is_some_and(|seq| self.settle_unmarked_prompt(seq)) {
            self.on_prompt();
        }
        let mut pasting = false;
        for part in data.split_inclusive('\r') {
            let (body, enter) = match part.strip_suffix('\r') {
                Some(b) => (b, true),
                None => (part, false),
            };
            let mut order = self.ordered();
            let mut g = self.lock();
            if g.state == State::Exited {
                bail!("Sesja została zakończona.");
            }
            if g.state != State::Prompt {
                if data == "\x03" {
                    g.pasted.clear();
                    g.line.reset();
                } else if pasting && enter {
                    g.pasted.push_back(body.trim_matches('\n').to_owned());
                } else {
                    g.line.feed(part.trim_end_matches('\r'));
                    if enter {
                        g.line.reset();
                    }
                }
                drop(g);
                drop(order);
                self.send(part.as_bytes())?;
                continue;
            }
            g.line.feed(body.trim_start_matches('\n'));
            if !enter {
                drop(g);
                drop(order);
                self.send(part.as_bytes())?;
                continue;
            }
            let mut rest = part;
            let command = match g.line.exact() {
                Some(t) => t.to_owned(),
                None => {
                    // Treść zna tylko powłoka: najpierw dosyłamy tekst sprzed Entera, potem czytamy ekran.
                    drop(g);
                    drop(order);
                    if !body.is_empty() {
                        self.send(body.as_bytes())?;
                    }
                    rest = "\r";
                    self.settle();
                    order = self.ordered();
                    g = self.lock();
                    let line = logical_line(g.vt.screen()).0;
                    capture::from_screen(&line, g.prompt.as_deref(), &g.cwd.to_string_lossy())
                }
            };
            let started = self.begin(&mut g, command);
            let cwd = g.cwd.clone();
            drop(g);
            self.emit(Event::State { state: State::Running, cwd });
            if let Some(e) = started {
                self.emit(e);
            }
            drop(order);
            self.send(rest.as_bytes())?;
            pasting = true;
        }
        Ok(())
    }

    /// Czeka, aż konsola odrysuje ostatnie klawisze (zwykle kilka ms, najwyżej 80).
    fn settle(&self) {
        let start = Instant::now();
        std::thread::sleep(Duration::from_millis(8));
        while start.elapsed() < Duration::from_millis(80) && self.lock().last_output.elapsed() < Duration::from_millis(12) {
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    fn send(&self, data: &[u8]) -> Result<()> {
        let mut f = self.input.lock().unwrap_or_else(|p| p.into_inner());
        f.write_all(&crate::wine::encode_input(data))?;
        Ok(())
    }

    /// Wykonuje gotowe polecenie w wierszu poleceń. Wymaga, by powłoka czekała na wejście.
    pub fn run(self: &Arc<Self>, command: &str) -> Result<()> {
        let command = command.trim();
        if command.is_empty() || command.contains(['\r', '\n']) {
            bail!("Polecenie musi być jednym niepustym wierszem.");
        }
        let dirty = {
            let g = self.lock();
            if g.state != State::Prompt {
                bail!("Sesja jest zajęta.");
            }
            !g.line.is_untouched()
        };
        if dirty {
            // Esc czyści rozpoczęty wiersz. Musi trafić osobno, inaczej konsola odczyta Alt+klawisz.
            self.write("\x1b")?;
            std::thread::sleep(Duration::from_millis(30));
            self.lock().line.reset();
        }
        self.write(&format!("{command}\r"))
    }

    pub fn is_ready(&self) -> bool {
        self.lock().state == State::Prompt
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        let (cols, rows) = (cols.clamp(20, 1000), rows.clamp(4, 500));
        self.lock().vt.screen_mut().set_size(rows, cols);
        self.pty.resize(cols, rows);
    }

    /// Interfejs potwierdza przetworzenie `bytes` bajtów wyjścia.
    pub fn ack(&self, bytes: usize) {
        let mut g = self.lock();
        g.unacked = g.unacked.saturating_sub(bytes);
        self.acked.notify_all();
    }

    /// Dotychczasowe wyjście i numer ostatniej porcji, od której UI ma dalej nasłuchiwać.
    pub fn snapshot(&self) -> (u64, String) {
        let mut g = self.lock();
        g.unacked = 0;
        self.acked.notify_all();
        (g.seq, g.scrollback.iter().map(String::as_str).collect())
    }

    pub fn screen_text(&self) -> String {
        self.lock().vt.screen().contents()
    }

    pub fn cwd(&self) -> PathBuf {
        self.lock().cwd.clone()
    }

    pub fn info(&self) -> SessionInfo {
        let g = self.lock();
        SessionInfo {
            id: self.id.clone(),
            shell: self.shell,
            title: self.shell.title().into(),
            cwd: g.cwd.to_string_lossy().into_owned(),
            state: g.state,
            running: g.current.as_ref().map(|c| c.command.clone()),
            started_at: self.started_at,
        }
    }

    pub fn processes(&self) -> Vec<ProcessInfo> {
        self.job
            .pids()
            .into_iter()
            .filter_map(|pid| {
                let path = ChildProcess::open(pid)?.image_path().unwrap_or_default();
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| format!("PID {pid}"));
                Some(ProcessInfo { pid, name, path: path.to_string_lossy().into_owned(), is_shell: pid == self.pty.pid })
            })
            .collect()
    }

    /// Kończy proces, o ile należy do tej sesji.
    pub fn kill_process(&self, pid: u32) -> Result<()> {
        if !self.job.pids().contains(&pid) {
            bail!("Proces {pid} nie należy do tej sesji.");
        }
        if !cmdk_security::job::kill(pid) {
            bail!("Nie udało się zakończyć procesu {pid}.");
        }
        Ok(())
    }

    /// Zamyka sesję: procesy konsolowe dostają sygnał zamknięcia, a te, które go zignorują,
    /// są kończone. Aplikacje okienkowe uruchomione z terminala zostają.
    pub fn close(self: &Arc<Self>) {
        let s = self.clone();
        std::thread::spawn(move || s.close_blocking(Duration::from_secs(2)));
    }

    pub fn close_blocking(&self, grace: Duration) {
        self.pty.close();
        let start = Instant::now();
        while start.elapsed() < grace && !self.console_pids().is_empty() {
            std::thread::sleep(Duration::from_millis(50));
        }
        for pid in self.console_pids() {
            cmdk_security::job::kill(pid);
        }
    }

    fn console_pids(&self) -> Vec<u32> {
        self.job
            .pids()
            .into_iter()
            .filter(|&p| {
                p == self.pty.pid
                    || ChildProcess::open(p)
                        .and_then(|c| c.image_path())
                        .is_some_and(|path| verify::kind(&path) == Kind::Console)
            })
            .collect()
    }
}

/// Zabiera z bufora najdłuższy poprawny fragment UTF-8, zostawiając uciętą końcówkę znaku.
fn take_utf8(buf: &mut Vec<u8>) -> String {
    let cut = match std::str::from_utf8(buf) {
        Ok(_) => buf.len(),
        // `error_len() == None` oznacza znak przecięty na granicy porcji
        Err(e) if e.error_len().is_none() => e.valid_up_to(),
        Err(_) => buf.len(),
    };
    let rest = buf.split_off(cut);
    let text = String::from_utf8_lossy(buf).into_owned();
    *buf = rest;
    text
}

/// Wiersz logiczny z kursorem (razem z zawiniętymi) i informacja, czy kursor stoi na jego końcu.
fn logical_line(screen: &vt100::Screen) -> (String, bool) {
    let (row, col) = screen.cursor_position();
    let (_, cols) = screen.size();
    let (mut first, mut last) = (row, row);
    while first > 0 && screen.row_wrapped(first - 1) {
        first -= 1;
    }
    while screen.row_wrapped(last) {
        last += 1;
    }
    let read = |r: u16, from: u16, width: u16| {
        let mut s = String::new();
        for c in from..from + width {
            match screen.cell(r, c) {
                Some(cell) if cell.is_wide_continuation() => {}
                Some(cell) if cell.has_contents() => s.push_str(cell.contents()),
                _ => s.push(' '),
            }
        }
        s
    };
    let text: String = (first..=last).map(|r| read(r, 0, cols)).collect();
    let after = read(row, col.min(cols), cols - col.min(cols));
    let at_end = row == last && after.trim().is_empty();
    (text.trim_end().to_owned(), at_end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_split_across_chunks() {
        let bytes = "zażółć".as_bytes();
        let mut buf = bytes[..3].to_vec(); // „za” + pierwszy bajt „ż”
        assert_eq!(take_utf8(&mut buf), "za");
        buf.extend(&bytes[3..]);
        assert_eq!(take_utf8(&mut buf), "żółć");
        assert!(buf.is_empty());
    }

    #[test]
    fn marks_and_wrapped_lines() {
        let mut vt = vt100::Parser::new_with_callbacks(5, 20, 0, Marks::default());
        vt.process(b"\x1b]133;D\x1b\\\x1b]9;9;C:\\a;b\x1b\\C:\\a;b>\x1b]133;B\x1b\\");
        assert!(matches!(&vt.callbacks().seen[..], [Mark::Cwd(p), Mark::PromptEnd] if p.to_str() == Some("C:\\a;b")));
        // Przerysowany wiersz ma sam znacznik końca i nie może udawać nowego promptu.
        vt.process(b"\x1b]133;B\x1b\\");
        assert_eq!(vt.callbacks().seen.len(), 2);
        vt.process(b"echo 0123456789 0123456789");
        assert_eq!(logical_line(vt.screen()), ("C:\\a;b>echo 0123456789 0123456789".into(), true));
    }
}
