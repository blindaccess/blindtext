//! Tests of request generation.

#![allow(clippy::unwrap_used)]

use interface_generator::folder::read_folder;
use interface_generator::methods::generate_requests;
use std::path::Path;

#[test]
fn generates_one_function_per_method_across_all_xml() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../interfaces");
    let interfaces = read_folder(&root).unwrap();
    let spoken_text = generate_requests(&interfaces);
    let methods: usize = interfaces.iter().map(|i| i.methods.len()).sum();
    let functions = spoken_text
        .lines()
        .filter(|l| l.starts_with("pub fn write_request_"))
        .count();
    assert_eq!(functions, methods);
}

#[test]
fn includes_expected_signature_of_real_method() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../interfaces");
    let spoken_text = generate_requests(&read_folder(&root).unwrap());
    assert!(spoken_text.contains(
        "pub fn write_request_org_a11y_atspi_text_get_string_at_offset(output_writer: &mut Writer<'_>, argument_0: i32, argument_1: u32) -> Result<(), ErrorCable> {"
    ));
    assert!(spoken_text.contains("    output_writer.write_i32(argument_0)?;"));
}
