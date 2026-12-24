//! Wykrywanie na spreparowanym PATH: konflikty, uszkodzone pliki, przestarzałe wersje.
#![cfg(windows)]
use cmdk_discovery::{detect, registry, Context, Probe, Source, Spec, Status};
use std::path::{Path, PathBuf};

const TOOL: Spec = Spec::new("tool", "Tool", "Test", &["cmdktool"], Probe::Run(&["--version"])).min(&[2, 0], "za stara");

fn fake(dir: &Path, name: &str, body: &str) -> PathBuf {
    let d = dir.join(name);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("cmdktool.cmd"), format!("@echo off\r\n{body}\r\n")).unwrap();
    d
}

fn ctx(dirs: &[&PathBuf]) -> Context {
    Context { path_dirs: dirs.iter().map(|d| d.to_path_buf()).collect(), apps: vec![] }
}

#[test]
fn statuses_from_real_processes() {
    let t = tempfile::tempdir().unwrap();
    let good = fake(t.path(), "good", "echo tool 2.5.1");
    let same = fake(t.path(), "same", "echo tool 2.5.1");
    let newer = fake(t.path(), "newer", "echo tool 3.0.0");
    let old = fake(t.path(), "old", "echo tool 1.9.0");
    let broken = fake(t.path(), "broken", "echo brak biblioteki 1>&2\r\nexit /b 9");
    let empty = t.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();

    let r = detect(&TOOL, &ctx(&[&empty, &good]));
    assert_eq!((r.status, r.version.as_deref(), r.in_path), (Status::Verified, Some("2.5.1"), true));
    assert_eq!(detect(&TOOL, &ctx(&[&good, &same])).status, Status::Verified, "ta sama wersja to nie konflikt");
    let r = detect(&TOOL, &ctx(&[&good, &newer]));
    assert_eq!((r.status, r.installs.len(), r.version.as_deref()), (Status::Conflict, 2, Some("2.5.1")));
    assert_eq!(detect(&TOOL, &ctx(&[&old])).status, Status::Outdated);
    let r = detect(&TOOL, &ctx(&[&broken]));
    assert_eq!(r.status, Status::Broken);
    assert!(r.note.unwrap().contains("brak biblioteki"));
    assert_eq!(detect(&TOOL, &ctx(&[&broken, &good])).status, Status::Conflict);
    assert_eq!(detect(&TOOL, &ctx(&[&empty])).status, Status::NotAvailable);
}

#[test]
fn installer_entry_finds_tool_outside_path() {
    let t = tempfile::tempdir().unwrap();
    let dir = fake(t.path(), "app", "echo 2.2.0");
    let spec = TOOL.uninstall("Tool");
    let c = Context { path_dirs: vec![], apps: vec![registry::InstalledApp { name: "Tool x64".into(), location: dir }] };
    let r = detect(&spec, &c);
    assert_eq!((r.status, r.in_path, r.installs[0].source), (Status::Verified, false, Source::Registry));
}

#[test]
fn hanging_tool_is_stopped() {
    let t = tempfile::tempdir().unwrap();
    let dir = fake(t.path(), "hang", "ping -n 60 127.0.0.1 >nul");
    let start = std::time::Instant::now();
    let r = detect(&TOOL, &ctx(&[&dir]));
    assert_eq!(r.status, Status::Broken);
    assert!(start.elapsed().as_secs() < 20);
}
