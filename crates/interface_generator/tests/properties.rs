//! tests of the access to properties.

#![allow(clippy::unwrap_used)]

use interface_generator::folder::read_folder;
use interface_generator::properties::generate_properties;
use std::path::Path;

mod common;

use common::{body_of, has_in_order};

fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../interfaces")
}

#[test]
fn generates_request_and_reads_real_property() {
    let code = generate_properties(&read_folder(&root()).unwrap());
    let request = body_of(
        &code,
        "write_request_get_org_a11y_atspi_accessible_name",
        "(output_writer: &mut Writer<'_>) -> Result<(), ErrorCable> {",
    );
    let written = [
        "output_writer.write_string(\"org.a11y.atspi.Accessible\")?;",
        "output_writer.write_string(\"Name\")?;",
        "Ok(())",
    ];
    assert!(has_in_order(request, &written), "{request}");
    let reading = body_of(
        &code,
        "read_property_org_a11y_atspi_accessible_name",
        "<'a>(reader: &mut Reader<'a>) -> Result<Option<&'a str>, ErrorCable> {",
    );
    let read = [
        "let variant = reader.read_variant()?;",
        "if variant.value_type().bytes() != b\"s\" {",
        "return Ok(None);",
        "}",
        "match variant.value()? {",
        "Amount::StringValue(value) => Ok(Some(value.text()?)),",
        "_ => Ok(None),",
    ];
    assert!(has_in_order(reading, &read), "{reading}");
}
