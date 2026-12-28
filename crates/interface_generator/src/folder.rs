//! Reads all the XML files of a folder.

use crate::error::ErrorReader;
use crate::model::Interface;
use crate::screen_reader::read_interfaces;
use std::fmt;
use std::fs;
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

/// Reads the interfaces of all XML files under the folder, in path order.
///
/// # Errors
/// Returns `ErrorCarpeta` if reading fails or any XML is invalid.
pub fn read_folder(folder: &Path) -> Result<Vec<Interface>, ErrorFolder> {
    let mut routes = Vec::new();
    files_xml(folder, &mut routes)?;
    routes.sort();
    let mut interfaces = Vec::new();
    for file_path in routes {
        let spoken_text = fs::read_to_string(&file_path).map_err(|cause| ErrorFolder::Input {
            file_path: file_path.clone(),
            cause,
        })?;
        interfaces.extend(
            read_interfaces(&spoken_text)
                .map_err(|cause| ErrorFolder::Reader { file_path, cause })?,
        );
    }
    Ok(interfaces)
}

/// Reads the interfaces of several folders, one after another in the given order.
///
/// # Errors
/// Returns `ErrorCarpeta` at the first folder that fails.
pub fn read_folders(folders: &[PathBuf]) -> Result<Vec<Interface>, ErrorFolder> {
    let mut interfaces = Vec::new();
    for folder in folders {
        interfaces.extend(read_folder(folder)?);
    }
    Ok(interfaces)
}
