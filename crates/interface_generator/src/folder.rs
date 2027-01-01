//! Reads all the XML files of a folder.

use crate::error::ErrorReader;
use crate::model::Interface;
use crate::screen_reader::read_interfaces;
use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Failures walking an XML folder.
#[derive(Debug)]
pub enum ErrorFolder {
    Input {
        file_path: PathBuf,
        cause: std::io::Error,
    },
    Reader {
        file_path: PathBuf,
        cause: ErrorReader,
    },
}

impl fmt::Display for ErrorFolder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input { file_path, cause } => {
                write!(f, "no se pudo leer {}: {cause}", file_path.display())
            }
            Self::Reader { file_path, cause } => write!(f, "{}: {cause}", file_path.display()),
        }
    }
}

impl std::error::Error for ErrorFolder {}

fn files_xml(folder: &Path, destination: &mut Vec<PathBuf>) -> Result<(), ErrorFolder> {
    let error = |cause| ErrorFolder::Input {
        file_path: folder.to_path_buf(),
        cause,
    };
    for input_entry in fs::read_dir(folder).map_err(error)? {
        let file_path = input_entry.map_err(error)?.path();
        if file_path.is_dir() {
            files_xml(&file_path, destination)?;
        } else if file_path.extension().is_some_and(|e| e == "xml") {
            // a pipe would hold the generator for ever
            if !file_path.is_file() {
                let cause = std::io::ErrorKind::InvalidInput.into();
                return Err(ErrorFolder::Input { file_path, cause });
            }
            destination.push(file_path);
        }
    }
    Ok(())
}

/// The XML files under the folder, in path order.
///
/// # Errors
/// Returns `ErrorFolder` if a folder cannot be walked or an XML is not a plain file.
pub fn list_xml(folder: &Path) -> Result<Vec<PathBuf>, ErrorFolder> {
    let mut routes = Vec::new();
    files_xml(folder, &mut routes)?;
    routes.sort();
    Ok(routes)
}

// O_NONBLOCK, which the standard library does not name.
#[cfg(any(target_os = "linux", target_os = "android"))]
const WITHOUT_WAITING: i32 = 0o4000;
#[cfg(all(unix, not(any(target_os = "linux", target_os = "android"))))]
const WITHOUT_WAITING: i32 = 0x4;

/// Reads a file without waiting for it. The path may have changed since it was listed, so the open file is
/// the one that is checked.
///
/// # Errors
/// `InvalidInput` for a pipe, a device or a directory, and the errors of the system.
pub fn read_plain(path: &Path) -> std::io::Result<String> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, WITHOUT_WAITING);
    let mut file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    Ok(text)
}

/// Reads the interfaces of the listed XML files, in the given order.
///
/// # Errors
/// Returns `ErrorFolder` if reading fails or any XML is invalid.
pub fn read_files(routes: Vec<PathBuf>) -> Result<Vec<Interface>, ErrorFolder> {
    let mut interfaces = Vec::new();
    for path in routes {
        let xml = read_plain(&path).map_err(|cause| ErrorFolder::Input {
            file_path: path.clone(),
            cause,
        })?;
        interfaces.extend(read_interfaces(&xml).map_err(|cause| ErrorFolder::Reader {
            file_path: path,
            cause,
        })?);
    }
    Ok(interfaces)
}

/// Reads the interfaces of all XML files under the folder, in path order.
///
/// # Errors
/// Returns `ErrorFolder` if reading fails or any XML is invalid.
pub fn read_folder(folder: &Path) -> Result<Vec<Interface>, ErrorFolder> {
    read_files(list_xml(folder)?)
}

/// Reads the interfaces of several folders, one after another in the given order.
///
/// # Errors
/// Returns `ErrorFolder` at the first folder that fails.
pub fn read_folders(folders: &[PathBuf]) -> Result<Vec<Interface>, ErrorFolder> {
    let mut interfaces = Vec::new();
    for folder in folders {
        interfaces.extend(read_folder(folder)?);
    }
    Ok(interfaces)
}
