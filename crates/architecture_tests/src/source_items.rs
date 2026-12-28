//! reading the `.rs` files of each own crate: `src/`, `tests/`, `benches/`, `examples/` and
//! `build.rs`.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::NodeCrate;

/// a source code file read from disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSource {
    /// path relative to the workspace root, using `/`.
    pub file_path: String,
    pub contents_value: String,
    /// `true` if it is the root of a library or binary target (`lib.rs`, `main.rs`).
    pub is_root: bool,
}

/// a folder or a file could not be read.
#[derive(Debug)]
pub struct ErrorSources {
    pub file_path: PathBuf,
    pub cause: String,
}

impl fmt::Display for ErrorSources {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "no se pudo leer {}: {}",
            self.file_path.display(),
            self.cause
        )
    }
}

impl std::error::Error for ErrorSources {}

fn error_de(file_path: &Path, cause: &std::io::Error) -> ErrorSources {
    ErrorSources {
        file_path: file_path.to_path_buf(),
        cause: cause.to_string(),
    }
}

fn is_rust(file_path: &Path) -> bool {
    file_path.extension().is_some_and(|ext| ext == "rs")
}

/// the kind of an entry. cargo compiles what a link names, and nothing here would read it.
fn kind_of(entry: &fs::DirEntry) -> Result<fs::FileType, ErrorSources> {
    let file_path = entry.path();
    let kind = entry
        .file_type()
        .map_err(|cause| error_de(&file_path, &cause))?;
    if kind.is_symlink() && (is_rust(&file_path) || file_path.is_dir()) {
        let cause = std::io::Error::other("a link is not covered by these tests");
        return Err(error_de(&file_path, &cause));
    }
    Ok(kind)
}

/// collects all the `.rs` files under `carpeta`, recursively. A folder that does not exist is not
/// an error.
fn traverse(folder: &Path, located_state: &mut Vec<PathBuf>) -> Result<(), ErrorSources> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(cause) => return Err(error_de(folder, &cause)),
    };
    for input_entry in entries {
        let input_entry = input_entry.map_err(|cause| error_de(folder, &cause))?;
        let file_path = input_entry.path();
        let value_type = kind_of(&input_entry)?;
        if value_type.is_dir() {
            traverse(&file_path, located_state)?;
        } else if value_type.is_file() && is_rust(&file_path) {
            located_state.push(file_path);
        }
    }
    Ok(())
}

fn relative_value(base: &Path, file_path: &Path) -> String {
    file_path
        .strip_prefix(base)
        .unwrap_or(file_path)
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// folders of a crate with source code that cargo compiles.
pub const FOLDERS_SOURCES: [&str; 4] = ["src", "tests", "benches", "examples"];

/// the build script runs code on the machine of whoever compiles: it is also read.
pub const SCRIPT_OF_COMPILATION: &str = "build.rs";

/// reads the `.rs` files of `src/`, `tests/`, `benches/`, `examples/` and the `build.rs` of a
/// crate, sorted by path. A crate without a known folder (for example, from a fake graph) has no
/// files.
///
/// # Errors
///
/// if a folder or a file exists but cannot be read.
pub fn read_sources(base: &Path, node: &NodeCrate) -> Result<Vec<FileSource>, ErrorSources> {
    let Some(directory) = &node.directory else {
        return Ok(Vec::new());
    };
    let mut routes = Vec::new();
    for subfolder in FOLDERS_SOURCES {
        traverse(&directory.join(subfolder), &mut routes)?;
    }
    let script = directory.join(SCRIPT_OF_COMPILATION);
    if script.is_file() {
        routes.push(script);
    }
    // cargo allows declaring targets outside the conventional folders.
    for goal in node.roots.iter().chain(&node.sources_additional) {
        routes.push(goal.clone());
        if let Some(folder) = goal.parent()
            && folder != directory
            && !FOLDERS_SOURCES
                .iter()
                .any(|object_name| folder.starts_with(directory.join(object_name)))
        {
            traverse(folder, &mut routes)?;
        }
    }
    routes.sort();
    routes.dedup();
    routes
        .into_iter()
        .map(|file_path| {
            let contents_value =
                fs::read_to_string(&file_path).map_err(|cause| error_de(&file_path, &cause))?;
            Ok(FileSource {
                file_path: relative_value(base, &file_path),
                contents_value,
                is_root: node.roots.contains(&file_path),
            })
        })
        .collect()
}
