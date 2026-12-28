//! Unpacks the `.zip` files of the folder of voices, each one in a folder with its name.

mod zip_reader;

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Component, Path, PathBuf};

#[cfg(test)]
pub(super) use zip_reader::checksum;
use zip_reader::{Entry, ZipReader};

/// The largest file that is unpacked, more than any voice.
const LARGEST_ZIP: u64 = 1 << 29;
/// The most that all the files of one `.zip` may take together.
const LARGEST_CONTENTS: u64 = 1 << 29;

/// Unpacks every `.zip` whose folder is not there yet. Returns the names of the damaged ones.
pub(super) fn unpack_new(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut damaged = Vec::new();
    for path in entries.flatten().map(|entry| entry.path()) {
        let is_zip = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"));
        let Some(name) = path.file_stem().filter(|_| is_zip && !super::hidden(&path)) else {
            continue;
        };
        if !folder.join(name).exists() && unpack(&path, folder, Path::new(name)).is_err() {
            damaged.push(name.to_string_lossy().into_owned());
        }
    }
    damaged.sort();
    damaged
}

// Unpack in a hidden folder that takes its name only when it is whole.
fn unpack(zip: &Path, folder: &Path, name: &Path) -> io::Result<()> {
    let bytes = ffi_linux::read_regular(zip, LARGEST_ZIP).map_err(io::Error::other)?;
    let mut hidden = std::ffi::OsString::from(".unpacking-");
    hidden.push(name);
    let partial = folder.join(hidden);
    if partial.symlink_metadata().is_ok() {
        fs::remove_dir_all(&partial)?;
    }
    let outcome =
        write_contents(&bytes, &partial).and_then(|()| fs::rename(&partial, folder.join(name)));
    if outcome.is_err() {
        let _ = fs::remove_dir_all(&partial);
    }
    outcome
}

fn write_contents(bytes: &[u8], folder: &Path) -> io::Result<()> {
    create_folder(folder)?;
    let mut room = LARGEST_CONTENTS;
    for entry in ZipReader::new(bytes)? {
        let entry = entry?;
        room = room
            .checked_sub(entry.size())
            .ok_or_else(zip_reader::damaged)?;
        write_entry(&entry, folder)?;
    }
    Ok(())
}

// Write a file of the zip, or make its folder. A name that is there twice is an error.
fn write_entry(entry: &Entry<'_>, folder: &Path) -> io::Result<()> {
    let path = folder.join(inner_path(entry)?);
    if entry.is_folder() {
        return create_folder(&path);
    }
    if let Some(parent) = path.parent() {
        create_folder(parent)?;
    }
    let contents = entry.contents()?;
    let mut options = OpenOptions::new();
    let mut file = options
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(&contents)
}

fn create_folder(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

// The path of a file inside the folder. One that would leave it makes the whole zip damaged.
fn inner_path(entry: &Entry<'_>) -> io::Result<PathBuf> {
    let path = Path::new(entry.name()?);
    let inside = path
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    if !inside || path.as_os_str().is_empty() || entry.name()?.contains(['\\', '\0']) {
        return Err(zip_reader::damaged());
    }
    Ok(path.to_owned())
}
