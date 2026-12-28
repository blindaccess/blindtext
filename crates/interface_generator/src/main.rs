//! Tool that produces code from the interface XML files.
//!
//! Usage: `generador_interfaces <carpeta_de_salida> <carpeta_de_xml>...`. Writes each generated
//! file inside the output folder, which must exist.

#![forbid(unsafe_code)]

use interface_generator::files::generate_files;
use interface_generator::folder::read_folders;
use interface_generator::publish::publish_files;
use std::path::PathBuf;
use std::process::ExitCode;

const USE: &str = "uso: generador_interfaces <carpeta_de_salida> <carpeta_de_xml>...";

fn execute() -> Result<(), String> {
    let mut call_arguments = std::env::args_os().skip(1);
    let output_result = call_arguments.next().map(PathBuf::from).ok_or(USE)?;
    let entries: Vec<PathBuf> = call_arguments.map(PathBuf::from).collect();
    if entries.is_empty() {
        return Err(USE.to_string());
    }
    let interfaces = read_folders(&entries).map_err(|e| e.to_string())?;
    publish_files(&output_result, &generate_files(&interfaces))
        .map_err(|(path, e)| format!("no se pudo escribir {}: {e}", path.display()))
}

fn main() -> ExitCode {
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(correspondence) => {
            eprintln!("error: {correspondence}");
            ExitCode::FAILURE
        }
    }
}
