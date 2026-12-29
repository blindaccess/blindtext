//! tests of the access to properties.

#![allow(clippy::unwrap_used)]

use interface_generator::folder::read_folder;
use interface_generator::properties::generate_properties;
use std::path::Path;

fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../interfaces")
}

#[test]
fn generates_request_and_reads_real_property() {
    let spoken_text = generate_properties(&read_folder(&root()).unwrap());
    assert!(spoken_text.contains("pub fn write_request_get_org_a11y_atspi_accessible_name("));
    assert!(spoken_text.contains("output_writer.write_string(\"org.a11y.atspi.Accessible\")?;"));
    assert!(spoken_text.contains("output_writer.write_string(\"Name\")?;"));
    assert!(spoken_text.contains(
        "pub fn read_property_org_a11y_atspi_accessible_name<'a>(reader: &mut Reader<'a>) -> Result<Option<&'a str>, ErrorCable> {"
    ));
}
