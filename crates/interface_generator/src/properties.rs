//! Generation of property access via `org.freedesktop.DBus.Properties.Get`.

use crate::constants::name_constant;
use crate::model::{Access, Interface, Property};
use crate::types::{Mapping, map_values, variant_value};
use std::fmt::Write;

fn identifier(interface: &Interface, property: &Property) -> String {
    format!(
        "{}_{}",
        name_constant(&interface.object_name),
        name_constant(&property.object_name)
    )
    .to_ascii_lowercase()
}

/// Return type, and the expression with which the data is extracted from a `Amount` of the variant.
fn extraction(property: &Property) -> Option<(String, String)> {
    let variant = variant_value(&property.signature)?;
    let (value_type, data_record) = match map_values(&property.signature) {
        Mapping::ScaleUp { rust, .. } => (rust, "input_value".to_string()),
        Mapping::StringValue => ("&'a str", "input_value.spoken_text()?".to_string()),
        Mapping::DirectoryPath => ("DirectoryPath<'a>", "input_value".to_string()),
        Mapping::MethodSignature => ("MethodSignature<'a>", "input_value".to_string()),
        Mapping::Raw => return None,
    };
    Some((
        value_type.to_string(),
        format!("Amount::{variant}(input_value) => Ok(Some({data_record})),"),
    ))
}

fn property_readable(output_result: &mut String, interface: &Interface, property: &Property) {
    let id = identifier(interface, property);
    let _ = writeln!(
        output_result,
        "\n/// writes the body of `Properties.Get` for `{}.{}`.",
        interface.object_name, property.object_name
    );
    let _ = writeln!(
        output_result,
        "pub fn write_request_get_{id}(output_writer: &mut Writer<'_>) -> Result<(), ErrorCable> {{"
    );
    let _ = writeln!(
        output_result,
        "    output_writer.write_string(\"{}\")?;\n    output_writer.write_string(\"{}\")?;\n    Ok(())\n}}",
        interface.object_name, property.object_name
    );
    let _ = writeln!(
        output_result,
        "\n/// reads the reply of `Properties.Get` for `{}.{}`: a variant with signature `{}`.",
        interface.object_name, property.object_name, property.signature
    );
    if let Some(spoken_text) = &property.details {
        let _ = writeln!(
            output_result,
            "/// description of the reference: {spoken_text}"
        );
    }
    read_property(output_result, &id, property);
}

/// Writes the function that reads the reply: the simple value, or the variant if it is compound.
fn read_property(output_result: &mut String, id: &str, property: &Property) {
    if let Some((value_type, branch)) = extraction(property) {
        let life = if value_type.contains("'a") {
            ("<'a>", "'a")
        } else {
            ("", "'_")
        };
        output_result.push_str("/// a variant of another type is discarded and gives `None`.\n");
        let _ = writeln!(
            output_result,
            "pub fn read_property_{id}{}(reader: &mut Reader<{}>) -> Result<Option<{value_type}>, ErrorCable> {{",
            life.0, life.1
        );
        let _ = writeln!(
            output_result,
            "    let variant = reader.read_variant()?;\n    if variant.value_type().bytes() != b\"{}\" {{\n        return Ok(None);\n    }}\n    match variant.input_value()? {{\n        {branch}\n        _ => Ok(None),\n    }}\n}}",
            property.signature
        );
    } else {
        // The compound value is delivered as a variant so the caller can walk it.
        output_result.push_str("/// the compound value stays in the variant that is given back.\n");
        let _ = writeln!(
            output_result,
            "pub fn read_property_{id}<'a>(reader: &mut Reader<'a>) -> Result<Alternative<'a>, ErrorCable> {{\n    reader.read_variant()\n}}"
        );
    }
}

/// Generates the Rust text with the request and the reading of each readable property.
#[must_use]
pub fn generate_properties(interfaces: &[Interface]) -> String {
    let mut output_result = String::new();
    for interface in interfaces {
        for property in &interface.properties {
            if property.access_path != Access::Writing {
                property_readable(&mut output_result, interface, property);
            }
        }
    }
    output_result
}
