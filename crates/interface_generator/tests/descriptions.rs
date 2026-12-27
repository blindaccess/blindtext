//! Tests of the comments with the reference description.

#![allow(clippy::unwrap_used)]

use interface_generator::folder::read_folder;
use interface_generator::properties::generate_properties;
use std::path::Path;

#[test]
fn real_property_description_reaches_generated_code() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../interfaces");
    let interfaces = read_folder(&root).unwrap();
    let property = interfaces
        .iter()
        .flat_map(|i| &i.properties)
        .find(|p| p.object_name == "ChildCount")
        .unwrap();
    assert!(
        property
            .details
            .as_deref()
            .unwrap()
            .starts_with("ChildCount: number of")
    );
    let spoken_text = generate_properties(&interfaces);
    assert!(
        spoken_text.contains(
            "/// description of the reference: ChildCount: number of accessible children"
        )
    );
}
