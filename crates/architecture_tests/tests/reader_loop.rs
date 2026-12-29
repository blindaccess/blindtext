//! The reader loop asks its parts and does what they say, and knows no adapter. Only one file chooses which
//! applications it talks with ([0137](../../../docs/decisiones/0137-where-each-part-of-the-reader-goes.md)).
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};

/// The file that names the adapter of the applications, so that every other one asks through the ports.
const CHOICE_OF_APPLICATIONS: &str = "applications.rs";

// Add the Rust files of a folder and of those inside it.
fn collect(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

#[test]
fn the_loop_names_no_adapter() {
    let reader = Path::new(env!("CARGO_MANIFEST_DIR")).join("../reader_loop/src");
    let mut files = Vec::new();
    collect(&reader, &mut files);
    assert!(files.len() > 100, "the files of the loop were not found");
    let naming: Vec<_> = files
        .iter()
        .filter(|path| {
            fs::read_to_string(path)
                .unwrap()
                .contains("infrastructure_")
        })
        .map(|path| path.strip_prefix(&reader).unwrap())
        .collect();
    assert_eq!(
        naming,
        [Path::new(CHOICE_OF_APPLICATIONS)],
        "ask a part or a port"
    );
}
