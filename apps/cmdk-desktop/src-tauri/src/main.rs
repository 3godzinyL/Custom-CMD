//! Okno CMDK. Cała logika jest w `cmdk-core`; tu zostają trzy sprawy: most IPC,
//! cykl życia okna i podniesienie interfejsu po awarii WebView2 bez utraty sesji.
#![windows_subsystem = "windows"]
mod webview;

use cmdk_core::{Config, Engine};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

/// Jedyna komenda dostępna dla interfejsu. Metody i ich walidacja: `cmdk-core/src/api.rs`.
#[tauri::command]
async fn rpc(engine: State<'_, Arc<Engine>>, method: String, params: Value) -> Result<Value, String> {
    let engine = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || engine.call(&method, params).map_err(|e| format!("{e:#}")))
        .await
        .map_err(|_| "Błąd wewnętrzny silnika. Szczegóły są w katalogu crashes.".to_owned())?
}

/// `CMDK.exe <katalog>` otwiera sesję w tym katalogu, także gdy CMDK już działa.
fn open_folder(engine: &Engine, args: &[String], cwd: &Path) {
    let Some(arg) = args.get(1) else { return };
    let dir = cwd.join(arg);
    if dir.is_dir() {
        if let Err(e) = engine.call("session.create", json!({ "cwd": dir })) {
            engine.log().write("ERROR", &format!("Otwarcie katalogu z wiersza poleceń: {e:#}"));
        }
    }
}

fn focus(app: &AppHandle) {
    if let Some(w) = app.webview_windows().values().next() {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            if let Some(engine) = app.try_state::<Arc<Engine>>() {
                open_folder(&engine, &args, Path::new(&cwd));
            }
            focus(app);
        }))
        .invoke_handler(tauri::generate_handler![rpc])
        // Błąd zwrócony z `setup` Tauri zamienia w panikę, czyli zniknięcie bez słowa. Stąd własna obsługa.
        .setup(|app| {
            if let Err(e) = start(app) {
                // Dziennik najpierw: okno komunikatu czeka na użytkownika.
                if let Some(engine) = app.try_state::<Arc<Engine>>() {
                    engine.log().write("ERROR", &format!("Start nieudany: {e}"));
                    engine.shutdown();
                }
                fatal(&explain(&e.to_string()));
                std::process::exit(1);
            }
            Ok(())
        })
        .build(tauri::generate_context!());

    match app {
        Ok(app) => app.run(|app, event| {
            // `ExitRequested` przychodzi po zamknięciu ostatniego okna. Kończymy tu sami, bo pętla zdarzeń
            // potrafi potem czekać na komunikat, który nie nadejdzie, i niewidoczny proces zostaje w tle.
            if let RunEvent::ExitRequested { .. } | RunEvent::Exit = event {
                if let Some(engine) = app.try_state::<Arc<Engine>>() {
                    engine.shutdown();
                }
                app.cleanup_before_exit();
                std::process::exit(0);
            }
        }),
        Err(e) => fatal(&explain(&e.to_string())),
    }
}

fn fatal(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(message), wide("CMDK"));
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_ICONERROR) };
}

fn start(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();
    let emit = Arc::new(move |event: Value| drop(handle.emit("cmdk", event)));
    let engine = Engine::start(Config::from_env()?, emit)?;
    let args: Vec<String> = std::env::args().collect();
    open_folder(&engine, &args, &std::env::current_dir().unwrap_or_default());
    // Okno powstaje po silniku, więc pierwsze wywołanie `rpc` zawsze go zastanie.
    app.manage(engine);
    webview::open(app.handle(), "main")?;
    Ok(())
}

fn explain(error: &str) -> String {
    if error.contains("WebView2") || error.contains("webview") {
        format!("CMDK nie wystartował. Nie udało się uruchomić Microsoft Edge WebView2, którego CMDK używa do interfejsu. \
                 Zainstaluj lub napraw „Microsoft Edge WebView2 Runtime” i uruchom CMDK ponownie.\n\n{error}")
    } else {
        format!("CMDK nie wystartował.\n\n{error}")
    }
}
