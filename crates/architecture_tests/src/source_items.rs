//! reading the `.rs` files of each own crate: `src/`, `tests/`, `benches/`, `examples/` and
//! `build.rs`.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::cleaner::clean_up;
use crate::lexicon::{Element, tokenize};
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

fn error_of(path: &Path, cause: &std::io::Error) -> ErrorSources {
    ErrorSources {
        file_path: path.to_path_buf(),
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
        .map_err(|cause| error_of(&file_path, &cause))?;
    if kind.is_symlink() && (is_rust(&file_path) || file_path.is_dir()) {
        let cause = std::io::Error::other("a link is not covered by these tests");
        return Err(error_of(&file_path, &cause));
    }
    Ok(kind)
}

/// the entries of a folder; none if it does not exist.
fn entries_of(folder: &Path) -> Result<Vec<fs::DirEntry>, ErrorSources> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(cause) => return Err(error_of(folder, &cause)),
    };
    entries
        .collect::<Result<_, _>>()
        .map_err(|cause| error_of(folder, &cause))
}

/// collects all the `.rs` files under `folder`, recursively. A folder that does not exist is not
/// an error.
fn traverse(folder: &Path, located_state: &mut Vec<PathBuf>) -> Result<(), ErrorSources> {
    for input_entry in entries_of(folder)? {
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

/// cargo allows declaring targets outside the conventional folders, and their modules go along.
fn traverse_targets(
    directory: &Path,
    node: &NodeCrate,
    routes: &mut Vec<PathBuf>,
) -> Result<(), ErrorSources> {
    let mut beside_manifest = false;
    for goal in node.roots.iter().chain(&node.sources_additional) {
        routes.push(goal.clone());
        let Some(folder) = goal.parent() else {
            continue;
        };
        // the build script declares modules like any other root
        if folder == directory {
            beside_manifest = true;
        } else if !FOLDERS_SOURCES
            .iter()
            .any(|object_name| folder.starts_with(directory.join(object_name)))
        {
            traverse(folder, routes)?;
        }
    }
    if beside_manifest || directory.join(SCRIPT_OF_COMPILATION).is_file() {
        traverse_beside_manifest(directory, routes)?;
    }
    Ok(())
}

/// Adds the modules that a file declares with a path of their own, wherever they are, and the ones that
/// those declare. A path that names no file is of a text or of a comment: cargo compiles no other.
fn follow_paths(routes: &mut Vec<PathBuf>) -> Result<(), ErrorSources> {
    let real = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let mut known: BTreeSet<PathBuf> = routes.iter().map(|route| real(route)).collect();
    let mut next = 0;
    while let Some(route) = routes.get(next).cloned() {
        next += 1;
        let text = fs::read_to_string(&route).map_err(|cause| error_of(&route, &cause))?;
        let Some(folder) = route.parent() else {
            continue;
        };
        for declared in declared_paths(&text) {
            let module = without_steps_back(&folder.join(declared));
            if module.is_file() && known.insert(real(&module)) {
                routes.push(module);
            }
        }
    }
    Ok(())
}

/// The same path without `..`, to tell it from the root of the workspace.
fn without_steps_back(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        if part == Component::ParentDir {
            plain.pop();
        } else {
            plain.push(part);
        }
    }
    plain
}

/// The texts of the attributes of the form `path = "..."`.
fn declared_paths(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices("path").filter_map(|(place, word)| {
        let value = text[place + word.len()..].trim_start().strip_prefix('=')?;
        value
            .trim_start()
            .strip_prefix('"')?
            .split_once('"')
            .map(|(path, _)| path)
    })
}

/// the files next to the manifest, and the folders that hold modules of theirs.
fn traverse_beside_manifest(
    directory: &Path,
    located_state: &mut Vec<PathBuf>,
) -> Result<(), ErrorSources> {
    let entries = entries_of(directory)?;
    let declared = read_files_beside(&entries, located_state)?;
    for entry in &entries {
        if holds_modules(entry, &declared) && kind_of(entry)?.is_dir() {
            traverse(&entry.path(), located_state)?;
        }
    }
    Ok(())
}

/// adds the files next to the manifest, and gives the names of the modules that they declare.
fn read_files_beside(
    entries: &[fs::DirEntry],
    found: &mut Vec<PathBuf>,
) -> Result<BTreeSet<String>, ErrorSources> {
    let mut declared = BTreeSet::new();
    for entry in entries {
        let file_path = entry.path();
        if is_rust(&file_path) && kind_of(entry)?.is_file() {
            declared.extend(declared_modules(&file_path)?);
            found.push(file_path);
        }
    }
    Ok(declared)
}

/// whether the modules of a file next to the manifest may be in this entry, if it is a folder.
fn holds_modules(entry: &fs::DirEntry, declared: &BTreeSet<String>) -> bool {
    let path = entry.path();
    let is_declared = declared.contains(entry.file_name().to_string_lossy().as_ref());
    !is_rust(&path) && (is_declared || path.with_extension("rs").is_file())
}

/// the names of the modules that a file declares, with their body in it or in another file.
fn declared_modules(file_path: &Path) -> Result<Vec<String>, ErrorSources> {
    let text = fs::read_to_string(file_path).map_err(|cause| error_of(file_path, &cause))?;
    let tokens = tokenize(&clean_up(&text));
    let names = tokens.windows(2).filter_map(|pair| match &pair[1].element {
        Element::Word(name) if pair[0].is_keyword("mod") => Some(name.clone()),
        _ => None,
    });
    Ok(names.collect())
}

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
    traverse_targets(directory, node, &mut routes)?;
    follow_paths(&mut routes)?;
    routes.sort();
    routes.dedup();
    routes
        .into_iter()
        .map(|file_path| {
            let contents_value =
                fs::read_to_string(&file_path).map_err(|cause| error_of(&file_path, &cause))?;
            Ok(FileSource {
                file_path: relative_value(base, &file_path),
                contents_value,
                is_root: node.roots.contains(&file_path),
            })
        })
        .collect()
}
