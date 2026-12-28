//! Files that somebody may have replaced with something that never ends.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
const WITHOUT_WAITING: i32 = libc::O_NONBLOCK | libc::O_NOCTTY;
#[cfg(target_os = "linux")]
const WITHOUT_LINKS: i32 = libc::O_NOFOLLOW;
// Only the tests run in the Mac, where the flags have other values.
#[cfg(not(target_os = "linux"))]
const WITHOUT_WAITING: i32 = 0x0004;
#[cfg(not(target_os = "linux"))]
const WITHOUT_LINKS: i32 = 0x0100;

/// Opens a regular file without waiting. What is checked is the open file and not its path, so
/// nobody can change it in between.
///
/// # Errors
/// `InvalidInput` for a pipe, a device or a directory, and the errors of the system.
pub fn open_regular(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    only_regular(
        options
            .read(true)
            .custom_flags(WITHOUT_WAITING)
            .open(path)?,
    )
}

/// Opens a file to write it, or creates one that only this user can read. It never waits nor
/// follows a link, and what the file had stays until somebody empties it.
///
/// # Errors
/// `InvalidInput` for a device, and the errors of the system for a link, a pipe or a directory.
pub fn open_private(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    only_regular(
        options
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(WITHOUT_WAITING | WITHOUT_LINKS)
            .open(path)?,
    )
}

/// Opens a file to add to it, as [`open_private`], and only if no other name leads to it. What is
/// written here would also be written in the document of that name.
///
/// # Errors
/// `InvalidInput` for a file with other names, and the errors of [`open_private`].
pub fn open_only_name(path: &Path) -> io::Result<File> {
    let file = open_private(path)?;
    if file.metadata()?.nlink() != 1 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

/// Puts a new file with these bytes, that only this user can read, in the place of a path. What
/// another name of the old file had stays as it was.
///
/// # Errors
/// `InvalidInput` if the path is of something that is not a regular file, and the errors of the
/// system. The old file stays then.
pub fn replace_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    check_replaceable(path)?;
    let (new_path, mut file) = create_beside(path)?;
    let written = file
        .write_all(bytes)
        .and_then(|()| std::fs::rename(&new_path, path));
    if written.is_err() {
        // What failed before is what the caller has to know.
        let _ = std::fs::remove_file(&new_path);
    }
    written
}

/// Checks that a path is free or has a regular file, which is what [`replace_private`] replaces.
///
/// # Errors
/// Fails if there is something else, or if it cannot be looked at.
pub fn check_replaceable(path: &Path) -> io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(found) if !found.is_file() => Err(io::ErrorKind::InvalidInput.into()),
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

// Create a private file with a name that nobody uses, in the folder of another one.
fn create_beside(path: &Path) -> io::Result<(PathBuf, File)> {
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let mut attempt = 0_u32;
    loop {
        let mut new_name = OsString::from(".");
        new_name.push(name);
        new_name.push(format!(".{}-{attempt}", std::process::id()));
        let new_path = path.with_file_name(new_name);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).mode(0o600);
        match options.open(&new_path) {
            Ok(file) => return Ok((new_path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && attempt < 100 => {
                attempt += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

// Check the open file and not its path.
fn only_regular(file: File) -> io::Result<File> {
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

/// Reads a whole regular file, and never more than the limit.
///
/// # Errors
/// `FileTooLarge` if it has more bytes than the limit, and the errors of [`open_regular`].
pub fn read_regular(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open_regular(path)?
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::time::Duration;

    use super::*;

    // An opening that waits would hold its thread, so the time is counted from another one.
    #[test]
    fn a_pipe_holds_nobody() {
        let folder = std::env::temp_dir().join(format!("held-pipe-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let pipe = folder.join("pipe");
        let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
        assert!(made.success());
        let refusals: [fn(&Path) -> bool; 2] = [
            |path| read_regular(path, 5).is_err(),
            |path| open_private(path).is_err(),
        ];
        for is_refused in refusals {
            let (answer, answered) = std::sync::mpsc::channel();
            let path = pipe.clone();
            std::thread::spawn(move || answer.send(is_refused(&path)));
            assert_eq!(answered.recv_timeout(Duration::from_secs(2)), Ok(true));
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    // A pipe that nobody writes is refused, and a long file is never read whole.
    #[test]
    fn only_a_regular_file_within_the_limit_is_read() {
        let folder = std::env::temp_dir().join(format!("regular-file-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let (file, pipe) = (folder.join("file"), folder.join("pipe"));
        std::fs::write(&file, b"12345").unwrap();
        assert!(
            Command::new("mkfifo")
                .arg(&pipe)
                .status()
                .unwrap()
                .success()
        );
        let kind = |path: &Path, limit| read_regular(path, limit).map_err(|error| error.kind());
        assert_eq!(kind(&file, 5), Ok(b"12345".to_vec()));
        assert_eq!(kind(&file, 4), Err(io::ErrorKind::FileTooLarge));
        assert_eq!(kind(&pipe, 5), Err(io::ErrorKind::InvalidInput));
        assert_eq!(kind(&folder, 5), Err(io::ErrorKind::InvalidInput));
        // nor is a pipe that nobody reads written, or the file that a link hides
        let link = folder.join("link");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        for refused in [&pipe, &link, &folder] {
            assert!(open_private(refused).is_err());
        }
        assert!(open_private(&file).is_ok() && open_private(&folder.join("new")).is_ok());
        assert_eq!(std::fs::read(&file).unwrap(), b"12345");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    // Another name of the old file keeps its bytes and its permissions, and what is not a file stays.
    #[test]
    fn a_new_file_takes_only_the_place_of_a_name() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = std::env::temp_dir().join(format!("replaced-file-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let (journal, document) = (folder.join("journal"), folder.join("document"));
        std::fs::write(&document, b"document").unwrap();
        std::fs::set_permissions(&document, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::hard_link(&document, &journal).unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        for bytes in [&b"first"[..], b"second"] {
            replace_private(&journal, bytes).unwrap();
            assert_eq!(std::fs::read(&journal).unwrap(), bytes);
            assert_eq!(mode(&journal), 0o600);
        }
        assert_eq!(std::fs::read(&document).unwrap(), b"document");
        assert_eq!(mode(&document), 0o644);
        let link = folder.join("link");
        std::os::unix::fs::symlink(&document, &link).unwrap();
        for refused in [&link, &folder] {
            let error = replace_private(refused, b"lost").unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        }
        assert!(replace_private(&folder.join("missing/journal"), b"lost").is_err());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 3);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
