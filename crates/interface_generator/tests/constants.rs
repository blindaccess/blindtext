//! Tests of constant generation.

#![allow(clippy::unwrap_used)]

use interface_generator::constants::{generate_constants, name_constant};
use interface_generator::folder::read_folder;
use std::collections::HashSet;
use std::path::Path;

#[test]
fn converts_names() {
    assert_eq!(name_constant("GetStringAtOffset"), "GET_STRING_AT_OFFSET");
    assert_eq!(name_constant("org.a11y.atspi.Text"), "ORG_A11Y_ATSPI_TEXT");
}

#[test]
fn generates_one_constant_per_member_without_duplicates() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../interfaces");
    let interfaces = read_folder(&root).unwrap();
    let spoken_text = generate_constants(&interfaces);
    let expected_items: usize = interfaces.iter().map(|i| 1 + i.amount_members()).sum();
    let names: Vec<&str> = spoken_text
        .lines()
        .filter_map(|l| l.strip_prefix("pub const "))
        .filter_map(|l| l.split(':').next())
        .collect();
    assert_eq!(names.len(), expected_items);
    assert_eq!(names.iter().collect::<HashSet<_>>().len(), expected_items);
    assert!(spoken_text.contains(
        "pub const METHOD_ORG_A11Y_ATSPI_TEXT_GET_STRING_AT_OFFSET: &str = \"GetStringAtOffset\";"
    ));
}
