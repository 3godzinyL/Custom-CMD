//! Progi wydajności. Luźne, bo mają łapać regresje rzędu wielkości, a nie szum maszyny.
#![cfg(windows)]
#[path = "../common/mod.rs"]
mod common;
use cmdk_database::Database;
use cmdk_history::{Filter, History};
use common::{wait, Rig};
use std::time::{Duration, Instant};

#[test]
fn searching_50k_history_entries() {
    let t = tempfile::tempdir().unwrap();
    let (db, _) = Database::open(&t.path().join("h.db")).unwrap();
    db.with(|c| {
        c.execute_batch(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<50000)
             INSERT INTO history(command,cwd,shell,session_id,started_at)
             SELECT 'npm run skrypt-' || (i % 9000), 'D:\\Projects\\p' || (i % 40), 'cmd.exe', 's1', i FROM n;",
        )
    })
    .unwrap();
    let h = History::new(db);
    let start = Instant::now();
    let r = h.query(&Filter { text: "run 777".into(), ..Default::default() }).unwrap();
    let took = start.elapsed();
    println!("wyszukiwanie w 50 000 wpisów: {took:?}");
    assert!(!r.is_empty());
    assert!(took < Duration::from_millis(600), "{took:?}");
}

#[test]
fn session_start_and_throughput() {
    let r = Rig::new();
    let start = Instant::now();
    let id = r.open(&r.mkdir("x"));
    println!("start sesji do promptu: {:?}", start.elapsed());
    assert!(start.elapsed() < Duration::from_secs(5));
    let dir = r.mkdir("x");
    std::fs::write(dir.join("duzy.txt"), "0123456789 abcdefghij ąęśćżź\r\n".repeat(40_000)).unwrap();
    let start = Instant::now();
    r.write(&id, "type duzy.txt & echo KONIEC-PLIKU\r");
    // Bez potwierdzeń z interfejsu odczyt musi się w końcu sam odblokować.
    wait("koniec pliku", 90, || r.plain(&id).contains("\nKONIEC-PLIKU"));
    println!("1,4 MB przez ConPTY: {:?}", start.elapsed());
}
