//! Tool that produces code from the interface XML files.
//!
//! Usage: `generador_interfaces <carpeta_de_salida> <carpeta_de_xml>...`. Writes each generated
//! file inside the output folder, which must exist.

#![forbid(unsafe_code)]

use interface_generator::files::generate_files;
use interface_generator::folder::read_folders;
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
    for file_item in generate_files(&interfaces) {
        let file_path = output_result.join(file_item.object_name);
        std::fs::write(&file_path, file_item.spoken_text)
            .map_err(|e| format!("no se pudo escribir {}: {e}", file_path.display()))?;
    }
    Ok(())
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
