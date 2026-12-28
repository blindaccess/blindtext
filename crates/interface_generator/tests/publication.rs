//! The generator refuses destinations that are not plain files, and touches nothing.

#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::time::{Duration, Instant};

// Runs the tool under a limit: one that waits for a pipe would never end.
fn generate(output: &Path) -> ExitStatus {
    let interfaces = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../interfaces/atspi");
    let mut tool = Command::new(env!("CARGO_BIN_EXE_interface_generator"))
        .arg(output)
        .arg(interfaces)
        .spawn()
        .unwrap();
    let limit = Instant::now() + Duration::from_secs(30);
    while Instant::now() < limit {
        if tool.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let ended = tool.try_wait().unwrap().is_some();
    if !ended {
        tool.kill().unwrap();
    }
    let status = tool.wait().unwrap();
    assert!(ended, "the generator did not end");
    status
}

#[test]
fn a_link_or_a_pipe_leaves_every_output_as_it_was() {
    let name = format!("publication-{}", std::process::id());
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::create_dir(&root).unwrap();
    let witness = root.join("witness");
    fs::write(&witness, "kept").unwrap();
    for pipe in [false, true] {
        let output = root.join(if pipe { "pipe" } else { "link" });
        fs::create_dir(&output).unwrap();
        assert!(generate(&output).success());
        let names: Vec<_> = fs::read_dir(&output)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        for file in &names {
            fs::write(file, "previous").unwrap();
        }
        let special = output.join("signals.rs");
        fs::remove_file(&special).unwrap();
        if pipe {
            let made = Command::new("mkfifo").arg(&special).status();
            assert!(made.unwrap().success());
        } else {
            symlink(&witness, &special).unwrap();
        }
        assert!(!generate(&output).success());
        assert_eq!(fs::read_to_string(&witness).unwrap(), "kept");
        for file in names.iter().filter(|file| **file != special) {
            assert_eq!(fs::read_to_string(file).unwrap(), "previous");
        }
        assert_eq!(fs::read_dir(&output).unwrap().count(), names.len());
    }
    fs::remove_dir_all(root).unwrap();
}
