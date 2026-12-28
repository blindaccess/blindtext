//! Tests of request generation.

#![allow(clippy::unwrap_used)]

mod common;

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
    let written = [
        "output_writer.write_i32(argument_0)?;",
        "output_writer.write_u32(argument_1)?;",
    ];
    let function = "write_request_org_a11y_atspi_text_get_string_at_offset";
    let signature = "(output_writer: &mut Writer<'_>, argument_0: i32, argument_1: u32) -> Result<(), ErrorCable> {";
    let body = common::body_of(&spoken_text, function, signature);
    assert!(common::has_in_order(body, &written), "{body}");
    // the same lines in other functions do not stand for the one that is missing
    let damaged = spoken_text.replacen(
        &format!("{signature}\n    {}\n", written[0]),
        &format!("{signature}\n"),
        1,
    );
    assert_ne!(damaged, spoken_text);
    let body = common::body_of(&damaged, function, signature);
    assert!(!common::has_in_order(body, &written), "{body}");
}
