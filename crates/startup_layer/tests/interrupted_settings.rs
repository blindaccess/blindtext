//! An interruption gives the accessibility settings back.
#![cfg(target_os = "linux")]
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Keeps each key in a file of its own instead of in the session.
const GSETTINGS: &str = r#"#!/bin/sh
file=$KEPT/$3
case $1 in
  get) cat "$file" 2>/dev/null || echo false ;;
  set) echo "$4" >"$file"; echo "$3=$4" >>"$KEPT/written" ;;
esac
"#;

// Ask for a change of a minute, send the signal once it is made, and give what was written.
fn interrupt(folder: &Path, signal: &str) -> String {
    let program = folder.join("gsettings");
    fs::write(&program, GSETTINGS).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", folder.display(), std::env::var("PATH").unwrap());
    let mut child = Command::new(env!("CARGO_BIN_EXE_blindtext"))
        .args(["diagnostics", "settings", "--toolkit", "--seconds", "60"])
        .env("PATH", path)
        .env("KEPT", folder)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let is_changed = lines.any(|line| line.unwrap().contains("etapa=durante"));
    assert!(is_changed, "the setting was not changed");
    let id = child.id().to_string();
    let sent = Command::new("kill").args([signal, &id]).status();
    assert!(sent.unwrap().success());
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{signal} did not end the rest");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    fs::read_to_string(folder.join("written")).unwrap()
}

#[test]
fn an_interruption_gives_the_settings_back() {
    for signal in ["-INT", "-TERM"] {
        let folder = tempfile::tempdir().unwrap();
        let written = interrupt(folder.path(), signal);
        let expected = "toolkit-accessibility=true\ntoolkit-accessibility=false\n";
        assert_eq!(written, expected, "{signal}");
    }
}
