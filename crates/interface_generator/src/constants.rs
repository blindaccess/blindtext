//! Generation of Rust constants from the model.

use crate::model::Interface;
use std::fmt::Write;

/// Turns `org.a11y.GetXml` into `ORG_A11Y_GET_XML`.
#[must_use]
pub fn name_constant(spoken_text: &str) -> String {
    let mut output_result = String::with_capacity(spoken_text.len() + 8);
    let mut previous_lowercase = false;
    for character in spoken_text.chars() {
        if character.is_ascii_alphanumeric() {
            if character.is_ascii_uppercase() && previous_lowercase {
                output_result.push('_');
            }
            output_result.push(character.to_ascii_uppercase());
            previous_lowercase = character.is_ascii_lowercase() || character.is_ascii_digit();
        } else {
            if !output_result.ends_with('_') {
                output_result.push('_');
            }
            previous_lowercase = false;
        }
    }
    output_result
}

fn constant(
    output_result: &mut String,
    value_type: &str,
    name_prefix: &str,
    object_name: &str,
    input_value: &str,
) {
    let identifier = name_constant(object_name);
    // Writing to a String never fails.
    let _ = writeln!(
        output_result,
        "pub const {value_type}_{name_prefix}{identifier}: &str = \"{input_value}\";"
    );
}

/// Generates the Rust text with one constant per interface, method, signal and property.
#[must_use]
pub fn generate_constants(interfaces: &[Interface]) -> String {
    let mut output_result = String::new();
    for interface in interfaces {
        let name_prefix = format!("{}_", name_constant(&interface.object_name));
        output_result.push('\n');
        constant(
            &mut output_result,
            "INTERFACE",
            "",
            &interface.object_name,
            &interface.object_name,
        );
        for method in &interface.methods {
            constant(
                &mut output_result,
                "METHOD",
                &name_prefix,
                &method.object_name,
                &method.object_name,
            );
        }
        for event_signal in &interface.signals {
            constant(
                &mut output_result,
                "SIGNAL",
                &name_prefix,
                &event_signal.object_name,
                &event_signal.object_name,
            );
        }
        for property in &interface.properties {
            constant(
                &mut output_result,
                "PROPERTY",
                &name_prefix,
                &property.object_name,
                &property.object_name,
            );
        }
    }
    output_result
}
