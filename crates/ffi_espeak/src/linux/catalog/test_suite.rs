#![allow(clippy::unwrap_used)]

use std::cell::Cell;

use super::*;

fn voice(identifier: &str) -> SpeechEspeak {
    SpeechEspeak {
        object_name: String::from("voz de prueba"),
        identifier: String::from(identifier),
        languages: languages(b"\x05es-419\0\0".iter().copied()).unwrap(),
        gender: GenderSpeechEspeak::Masculine,
        age: AgeSpeechEspeak::NoSpecified,
    }
}

#[test]
fn query_reuses_snapshot_without_calling_provider() {
    let calls = Cell::new(0);
    let mut cache = StateCatalog::Pending;
    let provider = || {
        calls.set(calls.get() + 1);
        complete(vec![voice("es")])
    };
    let first_entry = query_state(&mut cache, provider).unwrap();
    let second_entry = query_state(&mut cache, provider).unwrap();
    assert_eq!(calls.get(), 1);
    assert_eq!(first_entry, second_entry);
    drop(cache);
    assert_eq!(first_entry.voices()[0].identifier(), "es");
}

#[test]
fn failed_query_does_not_repeat_call_that_invalidates_c_data() {
    let mut cache = StateCatalog::Pending;
    let failure = query_state(&mut cache, || complete(Vec::new())).unwrap_err();
    assert_eq!(failure.source_code(), CodeErrorCatalogVoices::Blank);
    let following = query_state(&mut cache, || panic!("no debe volver a C")).unwrap_err();
    assert_eq!(
        following.source_code(),
        CodeErrorCatalogVoices::QueryPreviousFailed
    );
}

#[test]
fn null_metadata_is_not_hidden() {
    for data_field in [
        FieldCatalogVoices::Name,
        FieldCatalogVoices::Identifier,
        FieldCatalogVoices::Languages,
    ] {
        assert_eq!(
            check_pointer(ptr::null(), data_field)
                .unwrap_err()
                .source_code(),
            CodeErrorCatalogVoices::NullValue
        );
    }
}

#[test]
fn gender_and_age_preserve_every_c_byte() {
    assert_eq!(
        GenderSpeechEspeak::from(0),
        GenderSpeechEspeak::NothingSelected
    );
    assert_eq!(GenderSpeechEspeak::from(1), GenderSpeechEspeak::Masculine);
    assert_eq!(GenderSpeechEspeak::from(2), GenderSpeechEspeak::Feminine);
    assert_eq!(
        GenderSpeechEspeak::from(255),
        GenderSpeechEspeak::Unknown(255)
    );
    assert_eq!(AgeSpeechEspeak::from(0), AgeSpeechEspeak::NoSpecified);
    assert!(
        matches!(AgeSpeechEspeak::from(255), AgeSpeechEspeak::Years(input_value) if input_value.get() == 255)
    );
}

#[test]
fn catalog_preserves_duplicate_identifiers_and_order() {
    let first_entry = voice("repetido");
    let mut second_entry = voice("repetido");
    second_entry.object_name = String::from("segunda voz");
    let value_copy = complete(vec![first_entry.clone(), second_entry.clone()]).unwrap();
    assert_eq!(value_copy.voices(), &[first_entry, second_entry]);
}

#[test]
fn language_query_preserves_each_pair_and_its_metadata() {
    let mut first_entry = voice("repetido");
    first_entry.languages =
        languages(b"\x05es-419\0\x01en\0\x02es-419\0\0".iter().copied()).unwrap();
    let mut second_entry = voice("repetido");
    second_entry.languages = languages(b"\x07es-419\0\x03es\0\0".iter().copied()).unwrap();
    let mut third_item = voice("otra");
    third_item.languages = languages(
        b"\x04ES-419\0\x02es-419-x\0\x03espa\xc3\xb1ol\0\0"
            .iter()
            .copied(),
    )
    .unwrap();
    let catalog = complete(vec![first_entry, second_entry, third_item]).unwrap();

    let located_entries: Vec<_> = catalog.per_language("es-419").collect();
    assert_eq!(located_entries.len(), 3);
    for (matched_item, index_speech, index_language, precedence) in [
        (&located_entries[0], 0, 0, 5),
        (&located_entries[1], 0, 2, 2),
        (&located_entries[2], 1, 0, 7),
    ] {
        let speech_expected = &catalog.voices()[index_speech];
        let language_expected = &speech_expected.languages()[index_language];
        assert!(std::ptr::eq(matched_item.voice(), speech_expected));
        assert!(std::ptr::eq(matched_item.language(), language_expected));
        assert_eq!(matched_item.voice().identifier(), "repetido");
        assert_eq!(matched_item.language().accessible_label(), "es-419");
        assert_eq!(
            matched_item.language().precedence().input_value(),
            precedence
        );
    }
    for accessible_label in ["", "ausente", "es-419 ", " es-419", "espaÑol"] {
        assert_eq!(catalog.per_language(accessible_label).count(), 0);
    }
    for accessible_label in ["es", "ES-419", "es-419-x", "español"] {
        assert_eq!(catalog.per_language(accessible_label).count(), 1);
    }
}

#[test]
fn selection_rejects_duplicate_name_format_or_language() {
    use super::super::selection::{ErrorSelectionSpeechEspeak, validate_candidate};
    let good = voice("roa/es-419");
    assert!(validate_candidate(&good, std::slice::from_ref(&good)).is_ok());
    let mut another_item = good.clone();
    another_item.object_name = good.object_name.to_ascii_uppercase();
    assert!(matches!(
        validate_candidate(&good, &[good.clone(), another_item]),
        Err(ErrorSelectionSpeechEspeak::NameAmbiguous)
    ));
    for object_name in [
        "",
        "mal+variante",
        "mal/ruta",
        "mal\\ruta",
        "invalido\n",
        "nombre que tiene mas de treinta y nueve caracteres",
    ] {
        let mut poor = good.clone();
        poor.object_name = object_name.into();
        assert!(matches!(
            validate_candidate(&poor, std::slice::from_ref(&poor)),
            Err(ErrorSelectionSpeechEspeak::CandidateNoAdmitted)
        ));
    }
    let mut poor = good.clone();
    poor.languages = languages(b"\x05en-US\0\0".iter().copied()).unwrap();
    assert!(validate_candidate(&poor, std::slice::from_ref(&poor)).is_err());
    poor.languages = languages(b"\x05en-us\0\x06en-us\0\0".iter().copied()).unwrap();
    assert!(validate_candidate(&poor, std::slice::from_ref(&poor)).is_ok());
    poor.identifier = "x".repeat(40);
    assert!(validate_candidate(&poor, std::slice::from_ref(&poor)).is_err());
}
