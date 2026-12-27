#![allow(clippy::unwrap_used)]

use std::error::Error;

use super::super::CodeErrorCatalogVoices;
use super::*;

#[test]
fn languages_preserve_backend_priorities_and_labels() {
    let project_data = b"\x05es-419\0\x01es\0\xffbackend_legacy\0\0";
    let value_copy = languages(project_data.iter().copied()).unwrap();
    assert_eq!(value_copy.len(), 3);
    assert_eq!(value_copy[0].accessible_label(), "es-419");
    assert_eq!(value_copy[0].precedence().input_value(), 5);
    assert_eq!(value_copy[1].accessible_label(), "es");
    assert_eq!(value_copy[1].precedence().input_value(), 1);
    assert_eq!(value_copy[2].accessible_label(), "backend_legacy");
    assert_eq!(value_copy[2].precedence().input_value(), 255);
}

#[test]
fn languages_reject_empty_invalid_utf8_and_truncation() {
    let cases: &[(&[u8], CodeErrorCatalogVoices)] = &[
        (b"\0", CodeErrorCatalogVoices::Blank),
        (b"\x05\0\0", CodeErrorCatalogVoices::Blank),
        (b"\x05\xff\0\0", CodeErrorCatalogVoices::Utf8),
        (b"\x05es", CodeErrorCatalogVoices::WithoutTermination),
        (b"\x05es\0", CodeErrorCatalogVoices::WithoutTermination),
    ];
    for (project_data, source_code) in cases {
        let failure = languages(project_data.iter().copied()).unwrap_err();
        assert_eq!(failure.source_code(), *source_code);
    }
}

#[test]
fn languages_enforce_count_and_byte_limits() {
    let mut project_data = Vec::new();
    for number in 0..=MAXIMUM_LANGUAGES {
        project_data.push(1);
        project_data.extend_from_slice(format!("i{number}\0").as_bytes());
    }
    project_data.push(0);
    assert_eq!(
        languages(project_data.into_iter())
            .unwrap_err()
            .source_code(),
        CodeErrorCatalogVoices::Limit
    );
    let mut exact_values = vec![b'a'; MAXIMUM_BYTES_LANGUAGES];
    exact_values[0] = 1;
    exact_values[MAXIMUM_BYTES_LANGUAGES - 2] = 0;
    exact_values[MAXIMUM_BYTES_LANGUAGES - 1] = 0;
    assert_eq!(languages(exact_values.iter().copied()).unwrap().len(), 1);
    exact_values[MAXIMUM_BYTES_LANGUAGES - 2] = b'a';
    exact_values.push(0);
    assert_eq!(
        languages(exact_values.into_iter())
            .unwrap_err()
            .source_code(),
        CodeErrorCatalogVoices::WithoutTermination
    );
}

#[test]
fn text_requires_utf8_content_and_nul_within_limit() {
    for project_data in [b"\0".as_slice(), b" \0"] {
        assert_eq!(
            spoken_text(
                &mut project_data.iter().copied(),
                FieldCatalogVoices::Name,
                4
            )
            .unwrap_err()
            .source_code(),
            CodeErrorCatalogVoices::Blank
        );
    }
    let exact_values = [b'a', b'b', b'c', 0];
    assert_eq!(
        spoken_text(&mut exact_values.into_iter(), FieldCatalogVoices::Name, 4).unwrap(),
        "abc"
    );
    assert_eq!(
        spoken_text(&mut exact_values.into_iter(), FieldCatalogVoices::Name, 3)
            .unwrap_err()
            .source_code(),
        CodeErrorCatalogVoices::WithoutTermination
    );
    let failure = spoken_text(&mut [255, 0].into_iter(), FieldCatalogVoices::Name, 4).unwrap_err();
    assert_eq!(failure.source_code(), CodeErrorCatalogVoices::Utf8);
    assert!(failure.source().is_some());
}

#[test]
fn failed_reservation_preserves_source_without_content() {
    let failure = book::<u8>(&mut Vec::new(), usize::MAX, FieldCatalogVoices::Name).unwrap_err();
    assert_eq!(failure.source_code(), CodeErrorCatalogVoices::Reserve);
    assert!(failure.source().is_some());
    assert_eq!(failure.to_string(), "espeak.catalogo.reserva: Name");
}

#[test]
fn duplicate_languages_preserve_order_and_priority() {
    let project_data = b"\x05es\0\x01es\0\x09es-419\0\0";
    let value_copy = languages(project_data.iter().copied()).unwrap();
    assert_eq!(value_copy.len(), 3);
    assert_eq!(value_copy[0].accessible_label(), "es");
    assert_eq!(value_copy[0].precedence().input_value(), 5);
    assert_eq!(value_copy[1].accessible_label(), "es");
    assert_eq!(value_copy[1].precedence().input_value(), 1);
    assert_eq!(value_copy[2].accessible_label(), "es-419");
    assert_eq!(value_copy[2].precedence().input_value(), 9);
}
