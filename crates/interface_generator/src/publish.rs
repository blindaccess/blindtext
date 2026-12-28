//! Replaces the generated files without writing through what is not a plain file.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::files::FileGenerated;

// A destination that exists must be a plain file, and a link is not one.
fn check_destination(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(found) if !found.is_file() => Err(io::ErrorKind::InvalidInput.into()),
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

// Writes a new file beside its destination; whatever has that name is left alone.
fn prepare(path: &Path, text: &str, ready: &mut Vec<(PathBuf, PathBuf)>) -> io::Result<()> {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    ready.push((temporary, path.to_path_buf()));
    file.write_all(text.as_bytes())
}

fn replace_all(
    folder: &Path,
    files: &[FileGenerated],
    ready: &mut Vec<(PathBuf, PathBuf)>,
) -> Result<(), (PathBuf, io::Error)> {
    for file in files {
        let path = folder.join(file.object_name);
        check_destination(&path).map_err(|cause| (path, cause))?;
    }
    for file in files {
        let path = folder.join(file.object_name);
        prepare(&path, &file.spoken_text, ready).map_err(|cause| (path, cause))?;
    }
    for (temporary, path) in ready.iter() {
        fs::rename(temporary, path).map_err(|cause| (path.clone(), cause))?;
    }
    Ok(())
}

/// Writes every file, or none when a destination or a temporary file is refused.
///
/// # Errors
/// Returns the path that failed and why.
pub fn publish_files(folder: &Path, files: &[FileGenerated]) -> Result<(), (PathBuf, io::Error)> {
    let mut ready = Vec::new();
    let outcome = replace_all(folder, files, &mut ready);
    if outcome.is_err() {
        for (temporary, _) in &ready {
            // the ones that were already renamed are not there any more
            let _ = fs::remove_file(temporary);
        }
    }
    outcome
}
