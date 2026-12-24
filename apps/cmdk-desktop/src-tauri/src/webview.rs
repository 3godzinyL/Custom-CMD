//! Interfejs działa w osobnych procesach WebView2. Gdy któryś padnie, sesje terminala żyją dalej
//! w silniku, a my przeładowujemy stronę albo stawiamy nowe okno. Strona odtwarza widok z silnika.
use cmdk_core::Engine;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, WebviewWindow, WebviewWindowBuilder};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Settings3, COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
};
use webview2_com::ProcessFailedEventHandler;
use windows_core::Interface;

static WINDOWS: AtomicU32 = AtomicU32::new(1);
static FAILURES: Mutex<Vec<Instant>> = Mutex::new(Vec::new());

pub fn open(app: &AppHandle, label: &str) -> tauri::Result<WebviewWindow> {
    let mut config = app.config().app.windows[0].clone();
    config.label = label.to_owned();
    let window = WebviewWindowBuilder::from_config(app, &config)?
        // Okno nie jest przeglądarką: linki otwiera silnik w domyślnej przeglądarce.
        .on_navigation(|url| url.scheme() == "tauri" || matches!(url.host_str(), Some("tauri.localhost" | "localhost")))
        .build()?;
    let app = app.clone();
    window.with_webview(move |view| {
        let result = unsafe { watch(&view.controller(), app.clone()) };
        if let Err(e) = result {
            note(&app, &format!("Nie można obserwować WebView2: {e}"));
        }
    })?;
    Ok(window)
}

unsafe fn watch(controller: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller, app: AppHandle) -> windows_core::Result<()> {
    let core = controller.CoreWebView2()?;
    // Ctrl+P, F5 czy Ctrl+F mają trafiać do terminala, a nie do funkcji przeglądarki.
    if let Ok(s) = core.Settings()?.cast::<ICoreWebView2Settings3>() {
        s.SetAreBrowserAcceleratorKeysEnabled(cfg!(debug_assertions))?;
    }
    let handler = ProcessFailedEventHandler::create(Box::new(move |view, args| {
        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
        if let Some(a) = args {
            a.ProcessFailedKind(&mut kind)?;
        }
        note(&app, &format!("Awaria procesu WebView2 (rodzaj {})", kind.0));
        // Zajęta strona (UNRESPONSIVE) zwykle wraca sama, a awarie GPU i procesów pomocniczych WebView2 naprawia samo.
        let page = kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED;
        let browser = kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED;
        if !page && !browser {
            return Ok(());
        }
        if !may_retry() {
            give_up();
        } else if browser {
            replace(app.clone());
        } else if let Some(v) = view {
            v.Reload()?;
        }
        Ok(())
    }));
    let mut token = 0;
    core.add_ProcessFailed(&handler, &mut token)
}

/// Bez głównego procesu przeglądarki kontrolka jest martwa, więc potrzebne jest nowe okno.
/// Osobny wątek, bo okna nie wolno niszczyć z wnętrza jego własnej obsługi zdarzenia.
fn replace(app: AppHandle) {
    std::thread::spawn(move || {
        let label = format!("main-{}", WINDOWS.fetch_add(1, Ordering::Relaxed));
        let old = app.webview_windows();
        match open(&app, &label) {
            // Najpierw nowe okno: zamknięcie ostatniego zakończyłoby aplikację.
            Ok(_) => old.values().for_each(|w| drop(w.destroy())),
            Err(e) => {
                note(&app, &format!("Nie udało się odtworzyć okna: {e}"));
                give_up();
            }
        }
    });
}

/// Kończymy bez `shutdown`, żeby następny start zaproponował odtworzenie sesji.
/// Procesy powłoki zamyka system razem z ich Job Object.
fn give_up() {
    std::thread::spawn(|| {
        crate::fatal(
            "Microsoft Edge WebView2, który rysuje interfejs CMDK, kończy się zaraz po starcie. \
             Napraw „Microsoft Edge WebView2 Runtime” w ustawieniach aplikacji Windows. \
             Historia jest zapisana, a otwarte sesje odtworzysz przy następnym uruchomieniu.",
        );
        std::process::exit(1);
    });
}

/// Najwyżej trzy próby na minutę: strona, która pada od razu po starcie, nie może kręcić się w kółko.
fn may_retry() -> bool {
    let mut f = FAILURES.lock().unwrap_or_else(|p| p.into_inner());
    f.retain(|t| t.elapsed() < Duration::from_secs(60));
    f.push(Instant::now());
    f.len() <= 3
}

fn note(app: &AppHandle, text: &str) {
    if let Some(e) = app.try_state::<Arc<Engine>>() {
        e.log().write("ERROR", text);
    }
}
