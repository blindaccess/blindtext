//! Replaces the generated files without writing through what is not a plain file.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::files::FileGenerated;
use crate::folder::read_plain;

/// How a file takes the place of another one.
type Rename = fn(&Path, &Path) -> io::Result<()>;

/// A new file that waits beside its destination, and what that one had.
struct Ready {
    temporary: PathBuf,
    path: PathBuf,
    before: Option<String>,
}

// What a destination has now. One that exists must be a plain file, and a link is not one.
fn contents_before(path: &Path) -> io::Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Ok(found) if !found.is_file() => Err(io::ErrorKind::InvalidInput.into()),
        Ok(_) => read_plain(path).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

// The name of the new file of a destination, until it takes its place.
fn temporary_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    PathBuf::from(name)
}

// Writes a new file; whatever has that name is left alone.
fn write_new(path: &Path, text: &str) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let written = file.write_all(text.as_bytes());
    if written.is_err() {
        let _ = fs::remove_file(path);
    }
    written
}

fn prepare_all(
    folder: &Path,
    files: &[FileGenerated],
    ready: &mut Vec<Ready>,
) -> Result<(), (PathBuf, io::Error)> {
    let mut before = Vec::new();
    for file in files {
        let path = folder.join(file.object_name);
        before.push(contents_before(&path).map_err(|cause| (path, cause))?);
    }
    for (file, before) in files.iter().zip(before) {
        let path = folder.join(file.object_name);
        let temporary = temporary_of(&path);
        write_new(&temporary, &file.contents).map_err(|cause| (path.clone(), cause))?;
        ready.push(Ready {
            temporary,
            path,
            before,
        });
    }
    Ok(())
}

// Gives a destination what it had, or takes away the one that was not there.
fn put_back(file: &Ready, rename: Rename) -> io::Result<()> {
    let Some(before) = &file.before else {
        return fs::remove_file(&file.path);
    };
    write_new(&file.temporary, before)?;
    rename(&file.temporary, &file.path)
}

// Puts every file in its place. A failure puts back the ones that had already changed.
fn replace_all(ready: &[Ready], rename: Rename) -> Result<(), (PathBuf, io::Error)> {
    for (place, file) in ready.iter().enumerate() {
        let Err(cause) = rename(&file.temporary, &file.path) else {
            continue;
        };
        let lost: Vec<_> = ready[..place]
            .iter()
            .filter(|file| put_back(file, rename).is_err())
            .map(|file| file.path.display().to_string())
            .collect();
        let cause = if lost.is_empty() {
            cause
        } else {
            io::Error::other(format!(
                "{cause}; no volvieron a como estaban: {}",
                lost.join(", ")
            ))
        };
        return Err((file.path.clone(), cause));
    }
    Ok(())
}

/// Writes every file, or leaves all of them as they were.
///
/// # Errors
/// Returns the path that failed and why, with the files that could not be put back, if any.
pub fn publish_files(folder: &Path, files: &[FileGenerated]) -> Result<(), (PathBuf, io::Error)> {
    publish_with(folder, files, |from, to| fs::rename(from, to))
}

fn publish_with(
    folder: &Path,
    files: &[FileGenerated],
    rename: Rename,
) -> Result<(), (PathBuf, io::Error)> {
    let mut ready = Vec::new();
    let outcome = prepare_all(folder, files, &mut ready).and_then(|()| replace_all(&ready, rename));
    if outcome.is_err() {
        for file in &ready {
            // the ones that were already renamed are not there any more
            let _ = fs::remove_file(&file.temporary);
        }
    }
    outcome
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    // The second file cannot take its place, so the first one goes back, or away if it was not there.
    #[test]
    fn a_rename_that_fails_leaves_every_file_as_it_was() {
        fn fail_on_the_second(from: &Path, to: &Path) -> io::Result<()> {
            if to.ends_with("two.rs") {
                return Err(io::ErrorKind::StorageFull.into());
            }
            fs::rename(from, to)
        }
        let generated = |object_name| FileGenerated {
            object_name,
            contents: "new".to_owned(),
        };
        let files = ["one.rs", "two.rs", "three.rs"].map(generated);
        for had_first in [true, false] {
            let folder = std::env::temp_dir().join(format!(
                "interface-publish-{}-{had_first}",
                std::process::id()
            ));
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("two.rs"), "old").unwrap();
            if had_first {
                fs::write(folder.join("one.rs"), "old").unwrap();
            }
            let (path, _) = publish_with(&folder, &files, fail_on_the_second).unwrap_err();
            let mut left: Vec<_> = fs::read_dir(&folder)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .collect();
            left.sort();
            let texts: Vec<_> = left
                .iter()
                .map(|path| fs::read_to_string(path).unwrap())
                .collect();
            fs::remove_dir_all(&folder).unwrap();
            assert!(path.ends_with("two.rs"));
            assert_eq!(texts, vec!["old"; if had_first { 2 } else { 1 }]);
        }
    }
}
