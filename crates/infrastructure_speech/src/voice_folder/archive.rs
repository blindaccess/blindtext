//! Unpacks the `.zip` files of the folder of voices, each one in a folder with its name.

mod zip_reader;

use std::collections::BTreeSet;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Component, Path, PathBuf};

#[cfg(test)]
pub(super) use zip_reader::checksum;
use zip_reader::{Entry, ZipReader};

/// The largest file that is unpacked, more than any voice.
const LARGEST_ZIP: u64 = 1 << 29;
/// Names that are tried for the hidden folder of one `.zip`.
const MOST_ATTEMPTS: u32 = 100;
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

// Unpack in a hidden folder of its own that takes its name only when it is whole. What was in the
// folder stays, whatever its name is.
fn unpack(zip: &Path, folder: &Path, name: &Path) -> io::Result<()> {
    let bytes = ffi_linux::read_regular(zip, LARGEST_ZIP).map_err(io::Error::other)?;
    let partial = create_partial(folder, name)?;
    let whole = folder.join(name);
    let outcome = write_contents(&bytes, &partial).and_then(|()| fs::rename(&partial, &whole));
    if outcome.is_ok() {
        return Ok(());
    }
    let _ = fs::remove_dir_all(&partial);
    // another search may have unpacked it meanwhile
    if whole.is_dir() { Ok(()) } else { outcome }
}

// Create a hidden folder with a name that nobody had.
fn create_partial(folder: &Path, name: &Path) -> io::Result<PathBuf> {
    let mut attempt = 0;
    loop {
        let mut hidden = std::ffi::OsString::from(".unpacking-");
        hidden.push(name);
        hidden.push(format!(".{}-{attempt}", std::process::id()));
        let partial = folder.join(hidden);
        match DirBuilder::new().mode(0o700).create(&partial) {
            Ok(()) => return Ok(partial),
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists && attempt < MOST_ATTEMPTS =>
            {
                attempt += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

fn write_contents(bytes: &[u8], folder: &Path) -> io::Result<()> {
    let mut room = LARGEST_CONTENTS;
    let mut names = BTreeSet::new();
    for entry in ZipReader::new(bytes)? {
        let entry = entry?;
        room = room
            .checked_sub(entry.size())
            .ok_or_else(zip_reader::damaged)?;
        let name = inner_path(&entry)?;
        write_entry(&entry, &folder.join(&name))?;
        if !names.insert(name) {
            return Err(zip_reader::damaged());
        }
    }
    Ok(())
}

// Write a file of the zip where nothing was, or make its folder, which has no bytes of its own.
fn write_entry(entry: &Entry<'_>, path: &Path) -> io::Result<()> {
    let contents = entry.contents()?;
    if entry.is_folder() {
        return if contents.is_empty() {
            create_folder(path)
        } else {
            Err(zip_reader::damaged())
        };
    }
    if let Some(parent) = path.parent() {
        create_folder(parent)?;
    }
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
    // the same place has one name, with a slash at the end or without it
    let parts = path.components();
    Ok(parts
        .filter(|part| matches!(part, Component::Normal(_)))
        .collect())
}
