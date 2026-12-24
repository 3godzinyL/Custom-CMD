//! Cały program od strony użytkownika: klawisze i mysz wchodzą, ekran wychodzi.
//! `Console::pipes` steruje nim przez potoki, `Console::window` uruchamia go w prawdziwej konsoli Windows (ConPTY).
use cmdk_security::job::{Job, JobOptions};
use cmdk_terminal::conpty;
use std::cell::RefCell;
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const EXE: &str = env!("CARGO_BIN_EXE_cmdk");

type Screen = Arc<Mutex<vt100::Parser>>;

struct Console {
    input: RefCell<Box<dyn Write>>,
    screen: Screen,
    bytes: Arc<AtomicUsize>,
    /// Wstrzymuje czytanie, jak konsola, w której użytkownik zaznacza tekst.
    paused: Arc<AtomicBool>,
    child: Option<Child>,
    /// Test zabija program w dowolnej chwili; grupa sprząta to, co ten właśnie uruchamiał.
    tree: Option<Job>,
    _pty: Option<(conpty::ConPty, Job)>,
}

fn follow(mut from: impl Read + Send + 'static) -> (Screen, Arc<AtomicUsize>, Arc<AtomicBool>) {
    let screen = Arc::new(Mutex::new(vt100::Parser::new(30, 120, 0)));
    let (bytes, paused) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
    let (to, count, hold) = (screen.clone(), bytes.clone(), paused.clone());
    std::thread::spawn(move || {
        let mut buf = [0u8; 65536];
        while let Ok(n @ 1..) = from.read(&mut buf) {
            to.lock().unwrap().process(&buf[..n]);
            count.fetch_add(n, Relaxed);
            while hold.load(Relaxed) { std::thread::sleep(Duration::from_millis(10)) }
        }
    });
    (screen, bytes, paused)
}

impl Console {
    fn pipes(data: &Path, cwd: &Path, args: &[&str]) -> Self {
        Self::sized("120x30", data, cwd, args)
    }

    fn sized(size: &str, data: &Path, cwd: &Path, args: &[&str]) -> Self {
        Self::with(size, data, cwd, args, &[])
    }

    fn with(size: &str, data: &Path, cwd: &Path, args: &[&str], env: &[(&str, String)]) -> Self {
        let mut child = Command::new(EXE).envs(env.iter().map(|(k, v)| (k, v))).arg(format!("--vt={size}")).args(args).arg(cwd).env("CMDK_DATA_DIR", data)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let tree = Job::new(JobOptions { kill_on_close: true, ..Default::default() }).unwrap();
        tree.assign(child.as_raw_handle()).unwrap();
        let (screen, bytes, paused) = follow(child.stdout.take().unwrap());
        Self { input: RefCell::new(Box::new(child.stdin.take().unwrap())), screen, bytes, paused, child: Some(child), tree: Some(tree), _pty: None }
    }

    fn window(data: &Path, cwd: &Path) -> Self {
        let job = Job::new(JobOptions::default()).unwrap();
        let env = [("CMDK_DATA_DIR".to_owned(), data.into())];
        let s = conpty::spawn(&format!("\"{EXE}\" --no-intro \"{}\"", cwd.display()), cwd, &env, (120, 30), &job).unwrap();
        let (screen, bytes, paused) = follow(s.output);
        Self { input: RefCell::new(Box::new(s.input)), screen, bytes, paused, child: None, tree: None, _pty: Some((s.pty, job)) }
    }

    fn send(&self, s: &str) {
        let mut i = self.input.borrow_mut();
        i.write_all(s.as_bytes()).and_then(|_| i.flush()).unwrap();
        // Program odróżnia samotny Esc od początku sekwencji po końcu porcji danych.
        std::thread::sleep(Duration::from_millis(40));
    }

    fn click(&self, x: i32, y: i32) {
        self.send(&format!("\x1b[<0;{};{}M", x + 1, y + 1));
        self.send(&format!("\x1b[<0;{};{}m", x + 1, y + 1));
    }

    fn text(&self) -> String {
        // Prawa kolumna to pasek przewijania, a nie treść.
        let t = self.screen.lock().unwrap().screen().contents();
        t.lines().map(|l| l.trim_end_matches(['▀', '▲', '▼']).trim_end().to_owned() + "\n").collect()
    }

    fn wait(&self, what: &str, ok: impl Fn(&str) -> bool) {
        let start = Instant::now();
        while !ok(&self.text()) {
            if start.elapsed() > Duration::from_secs(20) {
                // Rozróżnia zamarznięty program od takiego, który działa, ale zrobił co innego.
                let n = self.bytes.load(Relaxed);
                std::thread::sleep(Duration::from_secs(1));
                let more = self.bytes.load(Relaxed) - n;
                panic!("nie doczekano się: {what}. Program wypisał {more} bajtów w ostatniej sekundzie. Ekran:\n{}", self.text());
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn sees(&self, s: &str) {
        self.wait(s, |t| t.contains(s));
    }

    /// Położenie napisu, gdy przestanie się przesuwać.
    fn still(&self, s: &str) -> (i32, i32) {
        self.sees(s);
        let mut at = self.find(s);
        loop {
            std::thread::sleep(Duration::from_millis(150));
            let now = self.find(s);
            if now == at { return at }
            at = now;
        }
    }

    /// Położenie napisu na ekranie (kolumna, wiersz).
    fn find(&self, s: &str) -> (i32, i32) {
        let t = self.text();
        let (y, line) = t.lines().enumerate().find(|(_, l)| l.contains(s)).unwrap_or_else(|| panic!("brak „{s}” na ekranie:\n{t}"));
        (line[..line.find(s).unwrap()].chars().count() as i32, y as i32)
    }

    /// Zakładka z wyróżnioną nazwą (pogrubienie ma tylko wybrana).
    fn selected(&self) -> String {
        const TABS: [&str; 7] = ["Terminal", "Polecenia", "Projekty", "Agenci AI", "Środowiska", "Akcje", "Ustawienia"];
        let (_, y) = self.find("Środowiska");
        let p = self.screen.lock().unwrap();
        let bold: String = (0..120).filter_map(|x| p.screen().cell(y as u16, x)).filter(|c| c.bold()).map(|c| c.contents().to_owned()).collect();
        TABS.iter().find(|t| bold.contains(&t.replace(' ', "")) || bold.contains(**t)).map(|t| t.to_string()).unwrap_or(bold)
    }

    fn selects(&self, name: &str) {
        self.wait(&format!("wybrane {name}"), |t| t.contains("Środowiska") && self.selected() == name);
    }

    fn ends(&mut self) -> i32 {
        let start = Instant::now();
        loop {
            if let Some(s) = self.child.as_mut().unwrap().try_wait().unwrap() {
                return s.code().unwrap_or(-1);
            }
            assert!(start.elapsed() < Duration::from_secs(15), "program się nie zamknął. Ekran:\n{}", self.text());
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        if let Some(c) = &mut self.child {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

struct Place { _dir: tempfile::TempDir, data: std::path::PathBuf, work: std::path::PathBuf }

fn place() -> Place {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("praca");
    std::fs::create_dir_all(work.join("środek")).unwrap();
    Place { data: dir.path().join("dane"), work, _dir: dir }
}

#[test]
fn carousel_turns_by_itself_and_with_arrows() {
    let p = place();
    let c = Console::pipes(&p.data, &p.work, &[]);
    c.selects("Terminal");
    // Bez dotykania: po kilku sekundach kolejny wybór.
    c.selects("Polecenia");
    c.selects("Projekty");
    c.send("\x1b[C");
    c.selects("Agenci AI");
    c.send("\x1b[D");
    c.send("\x1b[D");
    c.selects("Polecenia");
    c.send("\r");
    c.sees("Enter uruchamia polecenie");
    c.send("\x1b");
    c.selects("Polecenia");
}

#[test]
fn typing_goes_to_cmd_and_lands_in_history() {
    let p = place();
    let c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.sees("praca>");
    c.send("cd środek\r");
    c.sees("środek>");
    c.send("echo zażółć %CD%\r");
    c.wait("wynik echo", |t| t.lines().any(|l| l.starts_with("zażółć") && l.trim_end().ends_with("środek")));
    // Dopóki polecenie trwa, ukośnik należy do niego. Paletę otwiera dopiero przy prompcie.
    c.wait("prompt po echo", |t| t.lines().rfind(|l| !l.trim().is_empty()).is_some_and(|l| l.trim_end().ends_with("środek>")));
    std::thread::sleep(Duration::from_millis(250));
    c.send("/history\r");
    c.sees("ostatnie polecenie, w");
    assert!(c.text().contains("echo zażółć %CD%"), "{}", c.text());
    // Szukanie zawęża listę, Enter uruchamia jeszcze raz.
    c.send("zażół");
    c.wait("zawężona lista", |t| !t.contains("cd środek"));
    c.send("\r");
    c.wait("drugi wynik", |t| t.lines().filter(|l| l.starts_with("zażółć")).count() == 2);
}

#[test]
fn mouse_picks_sections_rows_and_sessions() {
    let p = place();
    let c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.sees("praca>");
    let (x, y) = c.find("Akcje");
    c.click(x, y);
    c.selects("Akcje");
    c.click(x, y);
    let (x, y) = c.still("Diagnostyka");
    c.click(x, y);
    c.sees("Baza danych");
    let (x, y) = c.find(" + ");
    c.click(x + 1, y);
    c.wait("druga sesja", |t| t.lines().next().is_some_and(|l| l.contains("2 praca")));
}

#[test]
fn sections_show_their_content_without_opening() {
    let p = place();
    let c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.sees("praca>");
    c.send("cd środek\r");
    c.sees("środek>");
    c.send("\x1b[24~");
    c.send("\x1b[C");
    c.selects("Polecenia");
    c.sees("> cd środek");
    // Kafelek ustawienia przełącza się od razu, bez wchodzenia na listę.
    let (x, y) = c.still("Ustawienia");
    c.click(x, y);
    c.selects("Ustawienia");
    let (x, y) = c.still("Mniej animacji");
    c.send(&format!("\x1b[<35;{};{}M", x + 1, y + 1));
    c.sees("Ogranicz animacje. ");
    c.click(x, y);
    std::thread::sleep(Duration::from_millis(600));
    // Strzałka w dół wchodzi na kafelki, w górę wraca na karuzelę.
    c.send("\x1b[B");
    c.send("\x1b[A");
    c.send("\x1b[D");
    c.selects("Akcje");
    // CMD jest pod ręką na każdej pozycji: Tab rozwija go w dół, Esc zwija.
    c.send("\t");
    c.wait("rozwinięty CMD", |t| t.contains("zwiń: Esc") && !t.contains("Ustawienia"));
    std::thread::sleep(Duration::from_millis(300));
    c.send("\x1b");
    c.selects("Akcje");
    drop(c);
    let c = Console::pipes(&p.data, &p.work, &[]);
    // Zapisane ograniczenie animacji pomija też wstęp.
    c.sees("praca>");
}

#[test]
fn polish_words_open_screens_instead_of_failing() {
    let p = place();
    let c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.sees("praca>");
    std::thread::sleep(Duration::from_millis(400));
    c.send("paleta\r");
    c.sees("/history");
    c.send("\x1b");
    c.wait("pusty prompt", |t| t.lines().any(|l| l.trim_end().ends_with("praca>")) && !t.contains("/history"));
    c.send("/paleta");
    c.sees("Pokaż wszystkie polecenia");
    c.send("\x1b");
    c.send("ustawienia\r");
    c.sees("Domyślna powłoka");
    assert!(!c.text().contains("recognize"), "{}", c.text());
}

#[test]
fn folders_are_found_opened_and_added_from_the_tree() {
    // Wyniki przeglądu dysków mogą przyjść w dowolnej chwili, także w środku klikania.
    for delay in [0, 400, 800, 1200, 1800, 2600, 60_000] {
        println!("przegląd dysków po {delay} ms");
        folders_with_survey_after(delay);
    }
}

fn folders_with_survey_after(delay: u32) {
    let p = place();
    std::fs::create_dir_all(p.work.join("sklep/.git")).unwrap();
    std::fs::create_dir_all(p.work.join("skład/żaby")).unwrap();
    let c = Console::with("120x30", &p.data, &p.work, &["--no-intro"], &[("CMDK_SLOW_SURVEY", delay.to_string())]);
    c.sees("praca>");
    std::thread::sleep(Duration::from_millis(400));
    c.send("dodaj\r");
    c.sees("Dyski");
    c.wait("dysk C z wolnym miejscem", |t| t.lines().any(|l| l.contains("C:") && l.contains("wolne")));
    // Bieżący katalog rozwija się strzałką, a jego podkatalogi pokazują się niżej.
    c.sees("Bieżący katalog w CMD");
    // Klik dokładnie w chwili przesunięcia listy słusznie przepada, wtedy człowiek klika jeszcze raz.
    for _ in 0..2 {
        let (x, y) = c.still("Bieżący katalog w CMD");
        c.click(x, y);
        std::thread::sleep(Duration::from_millis(1200));
        if c.text().contains("─ ► sklep") { break }
    }
    c.sees("─ ► sklep");
    c.sees("─ ► skład");
    // Przycisk po prawej dodaje, a ponowne kliknięcie cofa.
    let y = c.still("─ ► sklep").1;
    let line = |c: &Console| c.text().lines().nth(y as usize).unwrap_or("").to_owned();
    let x = line(&c).chars().collect::<String>().find("+ dodaj").map(|i| line(&c)[..i].chars().count() as i32).unwrap();
    c.click(x + 1, y);
    c.wait("√ przy sklepie", |t| t.lines().any(|l| l.contains("► sklep") && l.contains("√ dodano")));
    c.click(x + 1, y);
    c.wait("cofnięte", |t| t.lines().any(|l| l.contains("► sklep") && l.contains("+ dodaj")));
    // Wpisana ścieżka prowadzi do katalogu bez szukania w drzewie.
    c.send(&format!("{}\\skł", p.work.display()));
    c.wait("tylko skład", |t| t.contains("► skład") && !t.contains("► sklep") && !t.contains("Dyski"));
    c.send("\r");
    c.sees("√ dodano");
    c.send("\x1b[C");
    c.sees("żaby");
    // Katalog, który znika w trakcie, i ścieżka donikąd kończą się komunikatem.
    c.send("\x1b");
    c.sees("Dyski");
    c.send("Q:\\nie\\ma\\");
    c.sees("już nie istnieje");
    c.send("\x1b");
    c.sees("Dyski");
    c.send("\x1b");
    // Podczas powrotu „Projekty” widać jeszcze na znikającej liście, więc czekamy na zakładki karuzeli.
    c.still("Środowiska");
    let (x, y) = c.still("Projekty");
    c.click(x, y);
    c.sees("skład");
    assert!(c.text().contains("Dodaj katalog"));
}

#[test]
fn festive_look_works_in_every_size_and_survives_a_restart() {
    let p = place();
    let c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.sees("praca>");
    std::thread::sleep(Duration::from_millis(400));
    c.send("święta\r");
    let night = |c: &Console| {
        let p = c.screen.lock().unwrap();
        (0..30 * 120).filter(|i| p.screen().cell(i / 120, i % 120).is_some_and(|c| c.bgcolor() == vt100::Color::Rgb(9, 15, 34))).count() > 300
    };
    c.wait("granatowe tło", |_| night(&c));
    c.send("echo jest\r");
    c.wait("czytelny wynik", |t| t.lines().any(|l| l.starts_with("jest")));
    drop(c);
    for size in ["41x12", "60x20", "89x26", "120x30", "134x39", "220x60", "400x20", "50x90"] {
        let mut c = Console::sized(size, &p.data, &p.work, &[]);
        std::thread::sleep(Duration::from_millis(4500));
        for keys in ["\x1b[C", "\x1b[C", "\r", "\x1b[24~", "\x1b[24~", "\x1b", "/", "\x1b", "\x1b[C", "\x1b[B"] { c.send(keys); std::thread::sleep(Duration::from_millis(120)) }
        assert!(c.child.as_mut().unwrap().try_wait().unwrap().is_none(), "program zakończył się przy {size}");
    }
    assert!(!p.data.join("logs").read_dir().unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("crash-")), "powstał raport awarii");
    let c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.wait("tło po ponownym starcie", |_| night(&c));
    std::thread::sleep(Duration::from_millis(400));
    c.send("święta\r");
    c.wait("zwykłe tło", |_| !night(&c));
}

/// Słowo `awaria-testowa` istnieje tylko w wersji do testów.
#[test]
fn broken_screen_returns_to_the_carousel_and_keeps_the_session() {
    let p = place();
    let c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.sees("praca>");
    c.send("cd środek\r");
    c.sees("środek>");
    std::thread::sleep(Duration::from_millis(400));
    c.send("awaria-testowa\r");
    c.sees("Ten ekran się wywrócił");
    c.send("echo dalej działa\r");
    c.wait("ta sama sesja", |t| t.lines().any(|l| l.starts_with("dalej działa")) && t.contains("środek>"));
}

#[test]
fn scrollbar_and_wheel_move_through_the_output_and_back_to_the_carousel() {
    let p = place();
    let c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.sees("praca>");
    c.send("for /L %i in (1,1,200) do @echo nr %i\r");
    c.wait("koniec", |t| t.contains("nr 200") && t.lines().rfind(|l| !l.trim().is_empty()).is_some_and(|l| l.contains("praca>")));
    // Suwak stoi na dole; przeciągnięty na górę pokazuje początek.
    let mouse = |b: u8, x: i32, y: i32, end: char| c.send(&format!("\x1b[<{b};{};{}{end}", x + 1, y + 1));
    mouse(0, 119, 27, 'M');
    mouse(32, 119, 10, 'M');
    c.sees("wierszy wyżej");
    mouse(32, 119, 0, 'M');
    mouse(0, 119, 0, 'm');
    c.wait("początek", |t| t.lines().any(|l| l.trim_start().starts_with("nr 1 ") || l.trim() == "nr 1" || l.contains("for /L")));
    // Pierwszy ruch po przerwie na samej górze wraca do karuzeli.
    std::thread::sleep(Duration::from_millis(500));
    mouse(64, 40, 15, 'M');
    c.selects("Terminal");
    // A kółko w dół nad paskiem CMD znowu go rozwija.
    std::thread::sleep(Duration::from_millis(900));
    mouse(65, 40, 28, 'M');
    c.sees("zwiń: Esc");
}

#[test]
fn closing_from_the_corner_plays_the_animation_and_ends() {
    let p = place();
    let mut c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.sees("praca>");
    let start = Instant::now();
    c.click(118, 0);
    assert_eq!(c.ends(), 0);
    assert!(start.elapsed() > Duration::from_millis(1200), "zamknął się bez animacji");
}

#[test]
fn blocked_output_does_not_slow_the_program_down_afterwards() {
    let p = place();
    let c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.sees("praca>");
    c.paused.store(true, Relaxed);
    std::thread::sleep(Duration::from_secs(6));
    c.paused.store(false, Relaxed);
    std::thread::sleep(Duration::from_millis(500));
    let start = Instant::now();
    c.send("\x1b[C");
    c.selects("Polecenia");
    assert!(start.elapsed() < Duration::from_millis(1500), "reakcja dopiero po {:?}", start.elapsed());
}

#[test]
fn closed_tab_disappears_without_a_warning_and_the_last_one_is_replaced() {
    let p = place();
    let c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.sees("praca>");
    let bar = |t: &str| t.lines().next().unwrap_or("").to_owned();
    let calm = |secs: f32| {
        let start = Instant::now();
        while start.elapsed().as_secs_f32() < secs {
            assert!(!c.text().contains("zakończyła się"), "{}", c.text());
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let (x, y) = c.find("+ nowa");
    c.click(x, y);
    c.wait("druga karta", |t| bar(t).contains("2 praca"));
    c.sees("praca>");
    let (x, y) = c.find("×");
    c.click(x, y);
    c.wait("jedna karta", |t| bar(t).contains("1 praca") && !bar(t).contains("2 praca"));
    calm(1.5);
    assert!(!bar(&c.text()).contains("2 praca"), "{}", c.text());
    // Krzyżyk na ostatniej karcie daje świeżą sesję, a nie koniec programu.
    c.send("echo stara\r");
    c.wait("wynik", |t| t.lines().any(|l| l.trim() == "stara"));
    c.wait("prompt", |t| t.lines().rfind(|l| !l.trim().is_empty()).is_some_and(|l| l.contains("praca>")));
    std::thread::sleep(Duration::from_millis(300));
    c.click(x, y);
    c.wait("świeża karta", |t| bar(t).contains("1 praca") && t.contains("praca>") && !t.contains("stara"));
    calm(1.5);
}

/// Zamknięcie w trakcie sprawdzania wersji narzędzi nie może zostawić w pamięci uruchamianych programów.
#[test]
fn closing_during_a_scan_leaves_no_processes() {
    let count = || {
        let out = Command::new("tasklist").output().unwrap();
        String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.starts_with("node.exe") || l.starts_with("git.exe")).count()
    };
    let before = count();
    for i in 0..8 {
        let p = place();
        let mut c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
        std::mem::forget(c.tree.take()); // po programie ma tu posprzątać on sam, nie grupa
        c.sees("CMDK");
        // Skan rusza 1,2 s po starcie, a animacja zamykania trwa 1,35 s.
        std::thread::sleep(Duration::from_millis(i * 75));
        c.click(118, 0);
        assert_eq!(c.ends(), 0);
    }
    std::thread::sleep(Duration::from_secs(3));
    assert!(count() <= before, "zostały procesy: {} zamiast {before}", count());
}

#[test]
fn resize_keeps_the_screen_whole() {
    let p = place();
    let mut c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.sees("praca>");
    for (w, h) in [(80, 25), (200, 50), (40, 12), (120, 30)] {
        c.screen.lock().unwrap().screen_mut().set_size(h, w);
        c.send(&format!("\x1b[8;{h};{w}t"));
        std::thread::sleep(Duration::from_millis(400));
        assert!(c.child.as_mut().unwrap().try_wait().unwrap().is_none(), "program zakończył się przy {w}×{h}");
        c.sees("CMDK");
    }
    c.sees("Środowiska");
}

#[test]
fn exit_closes_and_the_next_start_is_clean() {
    let p = place();
    let mut c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.sees("praca>");
    c.send("/exit\r");
    assert_eq!(c.ends(), 0);
    let c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.sees("praca>");
    std::thread::sleep(Duration::from_millis(300));
    assert!(!c.text().contains("nie zamknął się poprawnie"), "{}", c.text());
}

#[test]
fn sessions_come_back_after_a_crash() {
    let p = place();
    let mut c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.sees("praca>");
    c.send("cd środek\r");
    c.sees("środek>");
    std::thread::sleep(Duration::from_millis(500));
    c.child.as_mut().unwrap().kill().unwrap();
    let _ = c.child.as_mut().unwrap().wait();

    let c = Console::pipes(&p.data, &p.work, &["--no-intro"]);
    c.sees("nie zamknął się poprawnie");
    let (x, y) = c.find("Terminal");
    c.click(x, y);
    let (x, y) = c.still("Przywróć sesje");
    c.click(x, y);
    let (x, y) = c.still(" Przywróć  ");
    c.click(x + 2, y);
    c.wait("przywrócona sesja", |t| t.lines().next().is_some_and(|l| l.contains("praca") && l.contains("środek")));
}

#[test]
fn output_to_a_file_is_refused_with_an_explanation() {
    let p = place();
    let out = Command::new(EXE).env("CMDK_DATA_DIR", &p.data).stdin(Stdio::null()).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("oknie konsoli"), "{out:?}");
}

fn wine() -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    unsafe { GetProcAddress(GetModuleHandleA(c"ntdll.dll".as_ptr().cast()), c"wine_get_version".as_ptr().cast()).is_some() }
}

/// Ta sama droga co po wpisaniu `cmdk` w oknie CMD: `ReadConsoleInputW`, tryby konsoli i `WriteConsoleW`.
/// Konsola Wine nie wykonuje sekwencji sterujących, więc obraz oceniamy tylko na Windows, a wszędzie skutki.
#[test]
fn works_in_a_real_windows_console() {
    let p = place();
    let mut c = Console::window(&p.data, &p.work);
    let result = p.work.join("wynik.txt");
    let lines = |n: usize| {
        let start = Instant::now();
        while std::fs::read_to_string(&result).unwrap_or_default().lines().count() != n {
            assert!(start.elapsed() < Duration::from_secs(15), "oczekiwano {n} wierszy w pliku. Ekran:\n{}", c.text());
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    std::thread::sleep(Duration::from_secs(3));
    if !wine() {
        c.sees("Środowiska");
        c.sees("praca>");
    }
    c.send("echo raz>> wynik.txt\r");
    lines(1);
    // F12: karuzela. Strzałka w prawo: Polecenia. Enter otwiera listę, drugi powtarza ostatnie polecenie.
    c.send("\x1b[24~");
    std::thread::sleep(Duration::from_millis(800));
    c.send("\x1b[C");
    std::thread::sleep(Duration::from_millis(1000));
    c.send("\r");
    std::thread::sleep(Duration::from_millis(1200));
    c.send("\r");
    lines(2);
    let (pty, job) = c._pty.take().unwrap();
    c.send("/exit\r");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(pty.wait());
        drop(job);
    });
    assert_eq!(rx.recv_timeout(Duration::from_secs(10)), Ok(0));
}
