//! Podgląd: `cmdk-devserver [--dist katalog] [--port 1421] [--expose]`.
//! Każde połączenie uruchamia osobny `cmdk.exe --vt` i łączy jego wejście i wyjście z xterm.js.
//!
//! UWAGA: kto otworzy tę stronę, dostaje powłokę z uprawnieniami serwera. Dlatego domyślnie
//! nasłuchujemy tylko na 127.0.0.1, a WebSocket przyjmujemy wyłącznie z tej samej domeny.
use anyhow::{Context, Result};
use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Semaphore;

/// Ile konsol naraz; każda to osobny proces z powłoką.
const LIMIT: usize = 4;

#[derive(Clone)]
struct App {
    dist: Arc<PathBuf>,
    slots: Arc<Semaphore>,
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opt = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let dist = PathBuf::from(opt("--dist").unwrap_or_else(|| "apps/cmdk-devserver/dist".into()));
    let port: u16 = opt("--port").map_or(Ok(1421), |p| p.parse()).context("nieprawidłowy port")?;
    let host = if args.iter().any(|a| a == "--expose") { "0.0.0.0" } else { "127.0.0.1" };
    let app = App { dist: Arc::new(dist), slots: Arc::new(Semaphore::new(LIMIT)) };
    let router = Router::new().route("/ws", get(ws)).fallback(files).with_state(app);
    let listener = tokio::net::TcpListener::bind((host, port)).await?;
    println!("Podgląd CMDK: http://{host}:{port}");
    axum::serve(listener, router).await?;
    Ok(())
}

async fn files(State(app): State<App>, uri: Uri) -> Response {
    let rel = Path::new(uri.path().trim_start_matches('/'));
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let rel = if rel.as_os_str().is_empty() { Path::new("index.html") } else { rel };
    let mime = match rel.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    };
    match std::fs::read(app.dist.join(rel)) {
        Ok(b) => ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "no-cache")], Body::from(b)).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Obca strona nie może połączyć się z lokalną powłoką w imieniu użytkownika.
fn same_origin(h: &HeaderMap) -> bool {
    let get = |n: header::HeaderName| h.get(n).and_then(|v| v.to_str().ok());
    let Some(origin) = get(header::ORIGIN).and_then(|o| o.split_once("://")).map(|(_, h)| h) else { return false };
    let forwarded = h.get("x-forwarded-host").and_then(|v| v.to_str().ok());
    get(header::HOST) == Some(origin) || forwarded == Some(origin)
}

async fn ws(State(app): State<App>, headers: HeaderMap, uri: Uri, up: WebSocketUpgrade) -> Response {
    if !same_origin(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    // Parametr trafia do wiersza poleceń, więc przepuszczamy tylko „liczba x liczba”.
    let size = uri.query().unwrap_or("").to_owned();
    let ok = size.split_once('x').is_some_and(|(w, h)| w.parse::<u16>().is_ok() && h.parse::<u16>().is_ok());
    up.on_upgrade(move |s| async move {
        if let Err(e) = serve(s, app, if ok { size } else { "120x30".into() }).await {
            eprintln!("{e:#}");
        }
    })
}

async fn serve(mut socket: WebSocket, app: App, size: String) -> Result<()> {
    let Ok(_slot) = app.slots.try_acquire() else {
        socket.send(Message::Binary("Podgląd jest zajęty: zamknij inną kartę i odśwież.".into())).await?;
        return Ok(());
    };
    let exe = std::env::current_exe()?.with_file_name("cmdk.exe");
    let mut child = tokio::process::Command::new(&exe)
        .arg(format!("--vt={size}"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("Nie udało się uruchomić {}", exe.display()))?;
    let (mut stdin, mut stdout) = (child.stdin.take().context("stdin")?, child.stdout.take().context("stdout")?);
    let mut buf = vec![0u8; 64 << 10];
    loop {
        tokio::select! {
            n = stdout.read(&mut buf) => match n {
                Ok(n) if n > 0 => socket.send(Message::Binary(buf[..n].to_vec().into())).await?,
                _ => break,
            },
            m = socket.recv() => match m {
                Some(Ok(Message::Text(t))) => stdin.write_all(t.as_bytes()).await?,
                Some(Ok(Message::Binary(b))) => stdin.write_all(&b).await?,
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                _ => {}
            },
        }
    }
    // Koniec wejścia to dla CMDK sygnał do zwykłego zamknięcia, z zakończeniem sesji.
    drop(stdin);
    let _ = tokio::time::timeout(std::time::Duration::from_secs(4), child.wait()).await;
    Ok(())
}
