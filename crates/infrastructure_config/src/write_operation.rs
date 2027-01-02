//! `blindtext config set`: changes a key and keeps the rest of the file as it is.
//!
//! The document is edited with `toml_edit`, which keeps comments, order, spaces and the keys the
//! reader does not know. A file with a syntax error is not touched: the user is asked to fix it.
//! The write goes to a new file in the same folder and is then renamed, so that an interruption
//! midway does not leave a half-written file.

use std::fs::{File, TryLockError};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use domain::PreferenceValue;
use toml_edit::{DocumentMut, Item, Value};

use crate::preference_names::{key_name, legacy_key_name};
use crate::reading::{LONGEST_FILE, read_bounded};
use crate::value_format::{line_of_error, value_to_toml};

/// Links that are followed before taking them for a circle.
const MAXIMUM_LINKS: usize = 40;
/// Time that another writer has to finish.
const LOCK_PATIENCE: Duration = Duration::from_secs(2);
const LOCK_PAUSE: Duration = Duration::from_millis(20);

/// Why the key could not be set. In all cases the file stays as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ErrorWriting {
    /// The file exists but could not be read.
    #[error("configuracion.lectura")]
    Reading(io::ErrorKind),
    /// The file has a syntax error.
    #[error("configuracion.sintaxis")]
    Syntax { text_line: Option<usize> },
    /// The folder could not be created or the file could not be written.
    #[error("configuracion.escritura")]
    Writing(io::ErrorKind),
    /// The key has a group of values of its own, which would be lost.
    #[error("configuracion.grupo")]
    Group { key: &'static str },
}

/// The new content of the file, with the key's value set and everything else the same. If the key
/// already existed, it keeps its same-line comment.
///
/// # Errors
///
/// [`ErrorWriting::Syntax`] if `toml` is not valid TOML.
pub fn put_in_text(toml: &str, preference: PreferenceValue) -> Result<String, ErrorWriting> {
    update_text(toml, &[preference])
}

// Apply all values to one parsed document.
fn update_text(toml: &str, values: &[PreferenceValue]) -> Result<String, ErrorWriting> {
    let mut document_value = toml
        .parse::<DocumentMut>()
        .map_err(|error| ErrorWriting::Syntax {
            text_line: line_of_error(toml, &error),
        })?;
    for &preference in values {
        update_value(&mut document_value, preference)?;
    }
    Ok(document_value.to_string())
}

// Preserve the spelling and decoration of an existing key, and refuse to erase a whole table.
fn update_value(
    document_value: &mut DocumentMut,
    preference: PreferenceValue,
) -> Result<(), ErrorWriting> {
    let canonical = key_name(preference.keycode());
    let key = legacy_key_name(preference.keycode())
        .filter(|legacy| {
            !document_value.contains_key(canonical) && document_value.contains_key(legacy)
        })
        .unwrap_or(canonical);
    let new_item = value_to_toml(preference);
    match document_value.get_mut(key) {
        Some(Item::Value(group)) if has_table(group) => return Err(ErrorWriting::Group { key }),
        Some(Item::Value(old_value)) => {
            let decoration = old_value.decor().clone();
            *old_value = new_item;
            *old_value.decor_mut() = decoration;
        }
        Some(Item::Table(_) | Item::ArrayOfTables(_)) => return Err(ErrorWriting::Group { key }),
        Some(Item::None) | None => {
            document_value.insert(key, Item::Value(new_item));
        }
    }
    Ok(())
}

// Tell whether a value on one line is a group, or a list that has one.
fn has_table(value: &Value) -> bool {
    match value {
        Value::InlineTable(_) => true,
        Value::Array(items) => items.iter().any(has_table),
        _ => false,
    }
}

/// Sets the key in the file at `file_path`; creates it, with its folder, if it does not exist. If `file_path`
/// is a symbolic link, it is written to its target.
///
/// # Errors
///
/// [`ErrorWriting`] if it could not be read, has a syntax error, or could not be written.
pub fn put_in_file(file_path: &Path, preference: PreferenceValue) -> Result<(), ErrorWriting> {
    put_values_in_file(file_path, &[preference])
}

/// Save a group of preferences in a single file update.
///
/// # Errors
/// Fails if the file cannot be read, parsed, locked or replaced.
pub fn put_values_in_file(
    file_path: &Path,
    values: &[PreferenceValue],
) -> Result<(), ErrorWriting> {
    let destination = target_of(file_path).map_err(|error| ErrorWriting::Writing(error.kind()))?;
    let folder = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder).map_err(|error| ErrorWriting::Writing(error.kind()))?;
    let mut lock_name = destination.file_name().unwrap_or_default().to_os_string();
    lock_name.push(".lock");
    let _lock = hold_lock(&folder.join(lock_name), LOCK_PATIENCE)
        .map_err(|error| ErrorWriting::Writing(error.kind()))?;
    let toml = match read_bounded(&destination) {
        Ok(toml) => toml,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(ErrorWriting::Reading(error.kind())),
    };
    let new_item = update_text(&toml, values)?;
    if u64::try_from(new_item.len()).unwrap_or(u64::MAX) > LONGEST_FILE {
        return Err(ErrorWriting::Writing(io::ErrorKind::FileTooLarge));
    }
    swap_values(&destination, folder, &new_item)
        .map_err(|error| ErrorWriting::Writing(error.kind()))
}

// Follow the links to the file, also when it does not exist yet.
fn target_of(path: &Path) -> io::Result<PathBuf> {
    if let Ok(target) = std::fs::canonicalize(path) {
        return Ok(target);
    }
    let mut target = path.to_path_buf();
    for _ in 0..MAXIMUM_LINKS {
        let Ok(link) = std::fs::read_link(&target) else {
            return Ok(target);
        };
        target = target.parent().unwrap_or(Path::new("")).join(link);
    }
    Err(io::ErrorKind::InvalidInput.into())
}

// Wait for another writer to finish, but not for one that never does.
fn hold_lock(path: &Path, patience: Duration) -> io::Result<File> {
    hold_lock_with(path, patience, || thread::sleep(LOCK_PAUSE))
}

fn hold_lock_with(path: &Path, patience: Duration, mut pause: impl FnMut()) -> io::Result<File> {
    let lock = ffi_linux::open_private(path)?;
    let limit = Instant::now() + patience;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(TryLockError::WouldBlock) if Instant::now() < limit => pause(),
            Err(error) => return Err(error.into()),
        }
    }
}

// Flush the new contents before replacing the destination.
fn swap_values(destination: &Path, folder: &Path, contents_value: &str) -> io::Result<()> {
    let mut temporary = tempfile::NamedTempFile::new_in(folder)?;
    temporary.write_all(contents_value.as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary.persist(destination)?;
    Ok(())
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use domain::{EchoMode, PauseMaximum};

    use super::*;

    // A file at its limit stays as it was: a longer one could not be read any more.
    #[test]
    fn a_change_that_makes_the_file_too_long_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("config.toml");
        let longest = usize::try_from(LONGEST_FILE).unwrap();
        let full = format!("#{}", "a".repeat(longest - 1));
        std::fs::write(&path, &full).unwrap();
        assert_eq!(
            put_in_file(&path, PreferenceValue::Echo(EchoMode::No)),
            Err(ErrorWriting::Writing(io::ErrorKind::FileTooLarge))
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), full);
    }

    // A link to a file that does not exist yet stays, and the file is made in its place.
    #[test]
    fn a_link_without_its_file_stays_a_link() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("mine/config.toml");
        for (name, link) in [("one", Path::new("mine/config.toml")), ("two", &target)] {
            let path = folder.path().join(name);
            std::os::unix::fs::symlink(link, &path).unwrap();
            put_in_file(&path, PreferenceValue::Echo(EchoMode::No)).unwrap();
            assert_eq!(std::fs::read_link(&path).unwrap(), link);
            assert!(std::fs::metadata(&target).unwrap().is_file());
            std::fs::remove_file(&target).unwrap();
        }
        let circle = folder.path().join("circle");
        std::os::unix::fs::symlink("circle", &circle).unwrap();
        assert!(put_in_file(&circle, PreferenceValue::Echo(EchoMode::No)).is_err());
    }

    // Whoever wrote a group under the name of a preference keeps it, and the rest of the file too.
    #[test]
    fn a_group_is_not_replaced_by_a_value() {
        let values = [
            PreferenceValue::Echo(EchoMode::No),
            PreferenceValue::PauseMaximum(PauseMaximum::new(80).unwrap()),
        ];
        let key = key_name(values[1].keycode());
        let legacy = legacy_key_name(values[1].keycode()).unwrap();
        for text in [
            format!("[{key}]\nmine = 1\n"),
            format!("[[{key}]]\nmine = 1\n"),
            format!("[{legacy}]\nmine = 1\n"),
            format!("{key} = {{ mine = 1 }}\n"),
            format!("{legacy} = {{ mine = 1 }}\n"),
            format!("{key} = [[1], [{{ mine = 1 }}]]\n"),
        ] {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("config.toml");
            std::fs::write(&path, &text).unwrap();
            let refused = put_values_in_file(&path, &values);
            assert!(matches!(refused, Err(ErrorWriting::Group { .. })), "{text}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        }
    }

    // The second writer finds the first one at work, and writes as soon as it ends.
    #[test]
    fn a_writer_waits_for_the_one_before() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("lock");
        let held = hold_lock(&path, Duration::ZERO).unwrap();
        let (found, at_work) = std::sync::mpsc::channel();
        let (left, answer) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let taken = hold_lock_with(&path, Duration::from_secs(20), || {
                let _ = found.send(());
                thread::sleep(LOCK_PAUSE);
            });
            left.send(taken.is_ok())
        });
        let wait = Duration::from_secs(10);
        assert_eq!(at_work.recv_timeout(wait), Ok(()));
        drop(held);
        assert_eq!(answer.recv_timeout(wait), Ok(true));
    }

    // A writer that never ends, or a pipe in the place of its lock, stops nobody for ever.
    #[test]
    fn a_lock_that_never_ends_is_not_waited_for() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("lock");
        let held = hold_lock(&path, Duration::ZERO).unwrap();
        // the first writer stays until the second one leaves, which another thread does in case it does not
        let (left, answer) = std::sync::mpsc::channel();
        let second = path.clone();
        thread::spawn(move || {
            let refused = hold_lock(&second, Duration::from_millis(50));
            left.send(refused.map(drop).map_err(|error| error.kind()))
        });
        let refused = answer.recv_timeout(Duration::from_secs(5));
        assert_eq!(refused, Ok(Err(io::ErrorKind::WouldBlock)));
        drop(held);
        assert!(hold_lock(&path, Duration::ZERO).is_ok());
        std::fs::remove_file(&path).unwrap();
        let pipe = std::process::Command::new("mkfifo").arg(&path).status();
        assert!(pipe.unwrap().success());
        // opening it is what could wait for ever, so another thread does it
        let (told, answer) = std::sync::mpsc::channel();
        let pipe = path.clone();
        thread::spawn(move || told.send(hold_lock(&pipe, Duration::ZERO).is_err()));
        let is_refused = answer.recv_timeout(Duration::from_secs(5));
        assert_eq!(is_refused, Ok(true), "the pipe held the writer");
    }

    use crate::reading::{extract_text, read_file};

    fn pause(ms: u64) -> PreferenceValue {
        PreferenceValue::PauseMaximum(PauseMaximum::new(ms).unwrap())
    }

    #[test]
    fn replaces_value_and_preserves_everything_else() {
        let original = "# mis preferencias\n\
                        eco = \"no\"  # sin eco\n\
                        pausa-maxima-ms = 60 # la elegí de oído\n\
                        clave_futura = true\n\
                        \n\
                        [perfil]\n\
                        nombre = \"casa\"\n";
        let new_item = put_in_text(original, pause(80)).unwrap();
        assert_eq!(
            new_item,
            original.replace("pausa-maxima-ms = 60 #", "pausa-maxima-ms = 80 #")
        );
    }

    #[test]
    fn adds_missing_key_without_changing_tables() {
        let original = "# arriba\neco = \"no\"\n\n[perfil]\nnombre = \"casa\"\n";
        let new_item = put_in_text(original, pause(90)).unwrap();
        assert!(new_item.contains("maximum-pause-ms = 90"));
        assert!(new_item.starts_with("# arriba\neco = \"no\"\n"));
        assert!(new_item.ends_with("[perfil]\nnombre = \"casa\"\n"));
        let read_items = extract_text(&new_item);
        assert_eq!(read_items.preferences().pause_maximum.ms(), 90);
        assert_eq!(read_items.preferences().reverberation, EchoMode::No);
    }

    #[test]
    fn empty_file_contains_one_line() {
        let new_item = put_in_text("", PreferenceValue::Echo(EchoMode::Immediate)).unwrap();
        assert_eq!(new_item, "echo = \"inmediato\"\n");
    }

    #[test]
    fn invalid_file_is_left_untouched() {
        assert_eq!(
            put_in_text("eco = \n", pause(80)),
            Err(ErrorWriting::Syntax { text_line: Some(1) })
        );
    }

    #[test]
    fn writes_file_and_parent_directory() {
        let folder = tempfile::tempdir().unwrap();
        let file_path = folder.path().join("blindtext").join("config.toml");
        put_in_file(&file_path, pause(70)).unwrap();
        std::fs::write(&file_path, "# nota\npausa-maxima-ms = 70\notra = 1\n").unwrap();
        put_in_file(&file_path, pause(120)).unwrap();
        let toml = std::fs::read_to_string(&file_path).unwrap();
        assert_eq!(toml, "# nota\npausa-maxima-ms = 120\notra = 1\n");
        assert_eq!(read_file(&file_path).preferences().pause_maximum.ms(), 120);
        assert_eq!(
            std::fs::read_dir(file_path.parent().unwrap())
                .unwrap()
                .count(),
            2
        );
    }
}
