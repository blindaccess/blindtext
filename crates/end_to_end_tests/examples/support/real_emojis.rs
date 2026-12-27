//! Emits one protocol line per record of the fixed Unicode corpus.

use messages::{NormalizationOptions, name_emoji, normalize};
use std::error::Error;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

type Outcome<T> = Result<T, Box<dyn Error>>;

const LIMIT_FILE: u64 = 2 * 1024 * 1024;
const VERSION_REQUIRED: &str = "18.0";

struct RecordEmoji {
    codes: String,
    sequence_chain: String,
    current_status: &'static str,
}

pub fn execute() -> Outcome<()> {
    let file_path = argument_unique()?;
    let contents_value = read_file(&file_path)?;
    require_release_version(&contents_value)?;
    emit_records(&contents_value)
}

fn argument_unique() -> Outcome<PathBuf> {
    let mut call_arguments = std::env::args_os().skip(1);
    let Some(file_path) = call_arguments.next() else {
        return Err(io::Error::other("se requiere la ruta de emoji-test.txt").into());
    };
    if call_arguments.next().is_some() {
        return Err(io::Error::other("se esperaba un solo argumento").into());
    }
    Ok(PathBuf::from(file_path))
}

fn read_file(file_path: &PathBuf) -> Outcome<String> {
    let auxiliary_data = fs::metadata(file_path)?;
    if !auxiliary_data.is_file() || auxiliary_data.len() > LIMIT_FILE {
        return Err(io::Error::other("emoji-test.txt supera el límite permitido").into());
    }
    Ok(fs::read_to_string(file_path)?)
}

fn require_release_version(contents_value: &str) -> Outcome<()> {
    let versions = contents_value
        .lines()
        .filter_map(|text_line| text_line.trim().strip_prefix("# Version:"))
        .map(str::trim)
        .collect::<Vec<_>>();
    if versions.as_slice() != [VERSION_REQUIRED] {
        return Err(io::Error::other("emoji-test.txt no declara Emoji 18.0").into());
    }
    Ok(())
}

fn emit_records(contents_value: &str) -> Outcome<()> {
    let stdout = io::stdout();
    let mut output_result = stdout.lock();
    let mut records = 0_usize;
    for text_line in contents_value.lines() {
        let Some(registration) = analyze_line(text_line)? else {
            continue;
        };
        emit_record(&mut output_result, &registration)?;
        records += 1;
    }
    writeln!(output_result, "BT_EMOJI_DONE registros={records}")?;
    output_result.flush()?;
    Ok(())
}

fn analyze_line(text_line: &str) -> Outcome<Option<RecordEmoji>> {
    let data_fields = text_line
        .split_once('#')
        .map_or(text_line, |(data_fields, _)| data_fields);
    let Some((points, current_status)) = data_fields.split_once(';') else {
        if data_fields.trim().is_empty() {
            return Ok(None);
        }
        return Err(io::Error::other("registro emoji-test.txt mal formado").into());
    };
    let current_status = match current_status.trim() {
        "fully-qualified" => "fully-qualified",
        "minimally-qualified" => "minimally-qualified",
        "unqualified" => "unqualified",
        "component" => "component",
        _ => return Err(io::Error::other("estado emoji desconocido").into()),
    };
    let sequence_chain = decode_sequence(points)?;
    let codes = codes_hex(points)?;
    Ok(Some(RecordEmoji {
        codes,
        sequence_chain,
        current_status,
    }))
}

fn emit_record(output_result: &mut impl Write, registration: &RecordEmoji) -> Outcome<()> {
    let object_name = name_emoji(&registration.sequence_chain)
        .ok_or_else(|| io::Error::other("falta el nombre del emoji"))?;
    let mut normalized = String::new();
    normalize(
        &registration.sequence_chain,
        NormalizationOptions::default(),
        &mut normalized,
    )?;
    if normalized.is_empty() {
        return Err(io::Error::other("la normalización produjo texto vacío").into());
    }
    if object_name.contains(['\t', '\n', '\r']) || normalized.contains(['\t', '\n', '\r']) {
        return Err(io::Error::other("el resultado contiene un separador de protocolo").into());
    }
    writeln!(
        output_result,
        "BT_EMOJI\t{}\t{}\t{object_name}\t{normalized}",
        registration.codes, registration.current_status
    )?;
    Ok(())
}

fn decode_sequence(points: &str) -> Outcome<String> {
    let mut sequence_chain = String::new();
    for point in points.split_whitespace() {
        let input_value = u32::from_str_radix(point, 16)?;
        let character = char::from_u32(input_value)
            .ok_or_else(|| io::Error::other("punto de código Unicode inválido"))?;
        sequence_chain.push(character);
    }
    if sequence_chain.is_empty() {
        return Err(io::Error::other("secuencia emoji vacía").into());
    }
    Ok(sequence_chain)
}

fn codes_hex(points: &str) -> Outcome<String> {
    let input_values = points
        .split_whitespace()
        .map(|point| u32::from_str_radix(point, 16))
        .collect::<Result<Vec<_>, _>>()?;
    if input_values.is_empty() {
        return Err(io::Error::other("secuencia emoji vacía").into());
    }
    Ok(input_values
        .iter()
        .map(|input_value| format!("{input_value:04X}"))
        .collect::<Vec<_>>()
        .join(" "))
}
