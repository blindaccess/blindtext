//! Tests of the generated decoders.

#![allow(clippy::unwrap_used)]

use interface_generator::decoders::{generate_responses, generate_signals};
use interface_generator::folder::read_folder;
use std::path::Path;

fn interfaces() -> Vec<interface_generator::model::Interface> {
    read_folder(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../interfaces")).unwrap()
}

#[test]
fn generates_one_decoder_per_method_across_all_xml() {
    let interfaces = interfaces();
    let spoken_text = generate_responses(&interfaces);
    let methods: usize = interfaces.iter().map(|i| i.methods.len()).sum();
    let functions = spoken_text
        .lines()
        .filter(|l| l.starts_with("pub fn read_response_"))
        .count();
    assert_eq!(functions, methods);
}

#[test]
fn includes_expected_signature_for_real_reply() {
    let spoken_text = generate_responses(&interfaces());
    assert!(spoken_text.contains(
        "pub fn read_response_org_a11y_atspi_text_get_string_at_offset<'a>(reader: &mut Reader<'a>) -> Result<(&'a str, i32, i32), ErrorCable> {"
    ));
    assert!(spoken_text.contains("    let value_0 = reader.read_string()?.spoken_text()?;"));
}

#[test]
fn generates_one_decoder_per_signal_across_all_xml() {
    let interfaces = interfaces();
    let spoken_text = generate_signals(&interfaces);
    let signals: usize = interfaces.iter().map(|i| i.signals.len()).sum();
    let functions = spoken_text
        .lines()
        .filter(|l| l.starts_with("pub fn read_signal_"))
        .count();
    assert!(signals > 0);
    assert_eq!(functions, signals);
}

#[test]
fn includes_real_model_signal_signature() {
    let interfaces = interfaces();
    let interface = interfaces.iter().find(|i| !i.signals.is_empty()).unwrap();
    let event_signal = &interface.signals[0];
    let anticipated = format!(
        "/// decodes the signal `{}.{}`.",
        interface.object_name, event_signal.object_name
    );
    let spoken_text = generate_signals(&interfaces);
    assert!(spoken_text.contains(&anticipated));
    assert!(spoken_text.contains("(reader: &mut Reader<'a>) -> Result<"));
}
