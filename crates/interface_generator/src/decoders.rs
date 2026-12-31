//! Generation of typed decoders for replies and signals.

use crate::constants::name_constant;
use crate::model::{Direction, Interface};
use crate::types::{Mapping, map_values};
use std::fmt::Write;

fn tuple_value(elements: &[String]) -> String {
    match elements {
        [] => "()".to_string(),
        [one] => format!("({one},)"),
        various => format!("({})", various.join(", ")),
    }
}

/// Type and reading of a simple value; `None` for a compound one.
fn simple_reading(signature: &str) -> Option<(&'static str, String)> {
    Some(match map_values(signature) {
        Mapping::ScaleUp {
            rust, read_from, ..
        } => (rust, format!("reader.{read_from}()?")),
        Mapping::StringValue => (
            "&'a str",
            "reader.read_string()?.spoken_text()?".to_string(),
        ),
        Mapping::DirectoryPath => ("DirectoryPath<'a>", "reader.read_path()?".to_string()),
        Mapping::MethodSignature => (
            "MethodSignature<'a>",
            "reader.read_signature()?".to_string(),
        ),
        Mapping::Raw => return None,
    })
}

/// The parameter and lifetime exist only if there is something to read or borrow.
fn header(object_name: &str, types: &[String]) -> String {
    let parameter = if types.is_empty() {
        "_reader"
    } else {
        "reader"
    };
    let (life, life_reader) = if types.iter().any(|t| t.contains("'a")) {
        ("<'a>", "'a")
    } else {
        ("", "'_")
    };
    format!(
        "pub fn {object_name}{life}({parameter}: &mut Reader<{life_reader}>) -> Result<{}, ErrorCable> {{",
        tuple_value(types)
    )
}

/// Generates a decoder that reads, in order, the simple values of `signatures`.
///
/// Stops at the first compound type: the reader stays there so the caller can walk it, without
/// copying or inventing a type.
fn message_decoder(
    output_result: &mut String,
    documentation: &str,
    object_name: &str,
    signatures: &[&str],
) {
    let mut types = Vec::new();
    let mut input_values = Vec::new();
    let mut readings = String::new();
    let mut raw_bytes = None;
    for signature in signatures {
        let Some((value_type, reading)) = simple_reading(signature) else {
            raw_bytes = Some(*signature);
            break;
        };
        let name = format!("value_{}", types.len());
        // Writing to a String never fails.
        let _ = writeln!(readings, "    let {name} = {reading};");
        types.push(value_type.to_string());
        input_values.push(name);
    }
    let _ = writeln!(output_result, "\n/// {documentation}");
    if let Some(signature) = raw_bytes {
        let _ = writeln!(
            output_result,
            "/// the reader stays at the first compound value, with signature `{signature}`."
        );
    }
    let _ = writeln!(output_result, "{}", header(object_name, &types));
    output_result.push_str(&readings);
    let _ = writeln!(output_result, "    Ok({})\n}}", tuple_value(&input_values));
}

fn identifier(interface: &Interface, member: &str) -> String {
    format!(
        "{}_{}",
        name_constant(&interface.object_name),
        name_constant(member)
    )
    .to_ascii_lowercase()
}

/// Generates the Rust text with one decoder per method reply.
#[must_use]
pub fn generate_responses(interfaces: &[Interface]) -> String {
    let mut output_result = String::new();
    for interface in interfaces {
        for method in &interface.methods {
            let signatures: Vec<&str> = method
                .call_arguments
                .iter()
                .filter(|a| a.direction_value == Direction::Output)
                .map(|a| a.signature.as_str())
                .collect();
            message_decoder(
                &mut output_result,
                &format!(
                    "decodes the reply of `{}.{}`.",
                    interface.object_name, method.object_name
                ),
                &format!(
                    "read_response_{}",
                    identifier(interface, &method.object_name)
                ),
                &signatures,
            );
        }
    }
    output_result
}

/// Generates the Rust text with one decoder per signal.
#[must_use]
pub fn generate_signals(interfaces: &[Interface]) -> String {
    let mut output_result = String::new();
    for interface in interfaces {
        for event_signal in &interface.signals {
            let signatures: Vec<&str> = event_signal
                .call_arguments
                .iter()
                .map(|a| a.signature.as_str())
                .collect();
            message_decoder(
                &mut output_result,
                &format!(
                    "decodes the signal `{}.{}`.",
                    interface.object_name, event_signal.object_name
                ),
                &format!(
                    "read_signal_{}",
                    identifier(interface, &event_signal.object_name)
                ),
                &signatures,
            );
        }
    }
    output_result
}
