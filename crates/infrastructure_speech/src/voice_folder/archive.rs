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

use application_layer::voice_choice::Lack;

/// The largest file that is unpacked, more than any voice.
const LARGEST_ZIP: u64 = 1 << 29;
/// Names that are tried for the hidden folder of one `.zip`.
const MOST_ATTEMPTS: u32 = 100;
/// The most that all the files of one `.zip` may take together.
const LARGEST_CONTENTS: u64 = 1 << 29;

/// Unpacks every `.zip` whose folder is not there yet. Returns the names of the ones that could not
/// be unpacked, with the reason.
pub(super) fn unpack_new(folder: &Path) -> Vec<(String, Lack)> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut refused = Vec::new();
    for path in entries.flatten().map(|entry| entry.path()) {
        let is_zip = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"));
        let Some(name) = path.file_stem().filter(|_| is_zip && !super::hidden(&path)) else {
            continue;
        };
        if let Err(lack) = unpack_once(&path, folder, Path::new(name)) {
            refused.push((name.to_string_lossy().into_owned(), lack));
        }
    }
    refused.sort_by(|(one, _), (other, _)| one.cmp(other));
    refused
}

// Unpack a `.zip` unless its folder is there. A file in that place is of the user and stays.
fn unpack_once(zip: &Path, folder: &Path, name: &Path) -> Result<(), Lack> {
    let place = folder.join(name);
    if place.is_dir() {
        return Ok(());
    }
    if fs::symlink_metadata(&place).is_ok() {
        return Err(Lack::Place);
    }
    unpack(zip, folder, name).map_err(|error| lack_of(&error))
}

// Why a `.zip` could not be unpacked. Only one with a wrong format has to be downloaded again.
fn lack_of(error: &io::Error) -> Lack {
    match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Lack::Room,
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => Lack::Permission,
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof | io::ErrorKind::FileTooLarge => {
            Lack::Damaged
        }
        _ => Lack::Unpacked,
    }
}

// Unpack in a hidden folder of its own that takes its name only when it is whole. What was in the
// folder stays, whatever its name is.
fn unpack(zip: &Path, folder: &Path, name: &Path) -> io::Result<()> {
    let bytes = ffi_linux::read_regular(zip, LARGEST_ZIP)?;
    let partial = create_partial(folder, name)?;
    let whole = folder.join(name);
    let written = write_contents(&bytes, &partial).map_err(wrong_names);
    let outcome = written.and_then(|()| fs::rename(&partial, &whole));
    if outcome.is_ok() {
        return Ok(());
    }
    let _ = fs::remove_dir_all(&partial);
    // another search may have unpacked it meanwhile
    if whole.is_dir() { Ok(()) } else { outcome }
}

// Two names of the zip that fight for a place are a wrong file: nobody else writes in that folder.
fn wrong_names(error: io::Error) -> io::Error {
    match error.kind() {
        io::ErrorKind::AlreadyExists
        | io::ErrorKind::NotADirectory
        | io::ErrorKind::IsADirectory => zip_reader::damaged(),
        _ => error,
    }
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    // A whole file is not asked for again because there was no room or no permission.
    #[test]
    fn only_a_wrong_file_is_damaged() {
        for (kind, expected) in [
            (io::ErrorKind::StorageFull, Lack::Room),
            (io::ErrorKind::QuotaExceeded, Lack::Room),
            (io::ErrorKind::PermissionDenied, Lack::Permission),
            (io::ErrorKind::ReadOnlyFilesystem, Lack::Permission),
            (io::ErrorKind::Interrupted, Lack::Unpacked),
        ] {
            assert_eq!(lack_of(&kind.into()), expected);
        }
        assert_eq!(lack_of(&zip_reader::damaged()), Lack::Damaged);
    }

    // The folder of the voices lets nobody write in it.
    #[test]
    fn a_folder_without_permission_is_told() {
        let temporary = tempfile::tempdir().unwrap();
        let folder = temporary.path();
        fs::write(folder.join("Ana.zip"), "").unwrap();
        fs::set_permissions(folder, fs::Permissions::from_mode(0o500)).unwrap();
        // who can do everything writes there all the same
        let is_bound = fs::write(folder.join("probe"), "").is_err();
        let refused = unpack_new(folder);
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).unwrap();
        if is_bound {
            assert_eq!(refused, [("Ana".to_owned(), Lack::Permission)]);
        }
        assert_eq!(unpack_new(folder), [("Ana".to_owned(), Lack::Damaged)]);
    }
}
