//! Generation of one function per method, which writes the request into a buffer.

use crate::constants::name_constant;
use crate::model::{Argument, Direction, Interface, Method};
use crate::types::{Mapping, map_values};
use std::fmt::Write;

fn type_parameter(signature: &str) -> String {
    match map_values(signature) {
        Mapping::ScaleUp { rust, .. } => rust.to_string(),
        Mapping::StringValue => "&str".to_string(),
        Mapping::DirectoryPath => "DirectoryPath<'_>".to_string(),
        Mapping::MethodSignature => "MethodSignature<'_>".to_string(),
        // The caller writes the direct value into the writer, without intermediate copies.
        Mapping::Raw => "impl FnOnce(&mut Writer<'_>) -> Result<(), ErrorCable>".to_string(),
    }
}

fn write_operation(signature: &str, item_index: usize) -> String {
    let parameter = format!("argument_{item_index}");
    match map_values(signature) {
        Mapping::ScaleUp { author, .. } => format!("output_writer.{author}({parameter})?;"),
        Mapping::StringValue => format!("output_writer.write_string({parameter})?;"),
        Mapping::DirectoryPath => format!("output_writer.write_path({parameter})?;"),
        Mapping::MethodSignature => format!("output_writer.write_signature({parameter})?;"),
        Mapping::Raw => format!("{parameter}(output_writer)?;"),
    }
}

fn request(output_result: &mut String, interface: &Interface, method: &Method) {
    let entries: Vec<_> = method
        .call_arguments
        .iter()
        .filter(|a| a.direction_value == Direction::Input)
        .collect();
    let identifier = format!(
        "{}_{}",
        name_constant(&interface.object_name),
        name_constant(&method.object_name)
    )
    .to_ascii_lowercase();
    let mut parameters = String::new();
    for (item_index, argument) in entries.iter().enumerate() {
        let _ = write!(
            parameters,
            ", argument_{item_index}: {}",
            type_parameter(&argument.signature)
        );
    }
    document(output_result, interface, method, &entries);
    // With no input arguments, the writer is not used.
    let output_writer = if entries.is_empty() {
        "_writer"
    } else {
        "output_writer"
    };
    let _ = writeln!(
        output_result,
        "pub fn write_request_{identifier}({output_writer}: &mut Writer<'_>{parameters}) -> Result<(), ErrorCable> {{"
    );
    for (item_index, argument) in entries.iter().enumerate() {
        let _ = writeln!(
            output_result,
            "    {}",
            write_operation(&argument.signature, item_index)
        );
    }
    output_result.push_str("    Ok(())\n}\n");
}

/// Writes the comment of a request, with one line per argument.
fn document(
    output_result: &mut String,
    interface: &Interface,
    method: &Method,
    entries: &[&Argument],
) {
    // Writing to a String never fails.
    let _ = writeln!(
        output_result,
        "\n/// writes the body of the request of `{}.{}`.",
        interface.object_name, method.object_name
    );
    if let Some(spoken_text) = &method.details {
        let _ = writeln!(
            output_result,
            "/// description of the reference: {spoken_text}"
        );
    }
    for (item_index, argument) in entries.iter().enumerate() {
        let object_name = argument.object_name.as_deref().unwrap_or("without a name");
        let _ = writeln!(
            output_result,
            "/// argument_{item_index}: {object_name}, signature `{}`.",
            argument.signature
        );
    }
}

/// Generates the Rust text with one write function per method.
#[must_use]
pub fn generate_requests(interfaces: &[Interface]) -> String {
    let mut output_result = String::new();
    for interface in interfaces {
        for method in &interface.methods {
            request(&mut output_result, interface, method);
        }
    }
    output_result
}
