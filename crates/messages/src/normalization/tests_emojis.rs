use super::*;
use crate::{DictionaryEntry, PronunciationDictionary};

fn spoken_text(input_entry: &str, options: NormalizationOptions<'_>) -> String {
    let mut output_result = String::new();
    normalize(input_entry, options, &mut output_result).unwrap();
    output_result
}

#[test]
fn names_complete_sequences_and_preserves_boundaries() {
    let options = NormalizationOptions::default();
    for (input_entry, anticipated) in [
        ("hola😀mundo", "hola cara sonriendo mundo"),
        ("👩‍🚀🚀", "astronauta mujer cohete"),
        ("1️⃣🇦🇷", "tecla: 1 Bandera: Argentina"),
        ("👍🏽", "pulgar hacia arriba: tono de piel medio"),
    ] {
        assert_eq!(spoken_text(input_entry, options), anticipated);
    }
}

#[test]
fn preserves_unknown_joins_and_splits_independent_emoji() {
    let options = NormalizationOptions::default();
    for input_entry in ["👩‍🇦🇷", "x‍😀", "😀‍\u{301}🇦🇷", "😀\u{fe0e}"] {
        assert_eq!(spoken_text(input_entry, options), input_entry);
    }
    assert_eq!(spoken_text("👩‍🇦🇷🚀", options), "👩‍🇦🇷 cohete");
    assert_eq!(
        spoken_text("👩‍👩‍👦🚀", options),
        "familia: mujer, mujer, niño cohete"
    );
}

#[test]
fn prioritizes_dictionary_and_isolates_context_per_segment() {
    let entries = [DictionaryEntry {
        original: "hola😀",
        pronunciation: "",
    }];
    let dictionary = PronunciationDictionary::new_item(&entries);
    let options = NormalizationOptions {
        dictionary_application: &dictionary,
        ..NormalizationOptions::default()
    };
    assert_eq!(spoken_text("hola😀 casa", options), " casa");
    assert_eq!(spoken_text("1😀 casa", options), "uno cara sonriendo casa");
    assert_eq!(spoken_text("1 casa", options), "una casa");
}

#[test]
fn repetition_uses_only_threshold_and_full_sequences() {
    let options = NormalizationOptions {
        threshold_repetition: 3,
        ..NormalizationOptions::default()
    };
    assert_eq!(
        spoken_text("😀😀😀", options),
        "cara sonriendo repetido tres veces"
    );
    assert_eq!(
        spoken_text("👩‍🚀👩‍🚀👩‍🚀", options),
        "astronauta mujer repetido tres veces"
    );
    assert_eq!(
        spoken_text("😀😀", options),
        "cara sonriendo cara sonriendo"
    );
    assert_eq!(spoken_text("👩‍🇦🇷👩‍🇦🇷", options), "👩‍🇦🇷👩‍🇦🇷");
}

#[test]
fn special_contexts_preserve_previous_output() {
    for contents_value in [
        ContentKind::DirectoryPath,
        ContentKind::Mail,
        ContentKind::Url,
    ] {
        let options = NormalizationOptions {
            contents_value,
            ..NormalizationOptions::default()
        };
        let mut anticipated = String::new();
        match contents_value {
            ContentKind::DirectoryPath => write_path("a😀b", &mut anticipated),
            ContentKind::Mail => write_mail("a😀b", &mut anticipated),
            ContentKind::Url => write_url("a😀b", &mut anticipated),
            ContentKind::TextContent => unreachable!(),
        }
        .unwrap();
        assert_eq!(spoken_text("a😀b", options), anticipated);
    }
}

#[test]
fn emoji_naming_propagates_destination_error() {
    struct Filled;
    impl Write for Filled {
        fn write_str(&mut self, _text: &str) -> fmt::Result {
            Err(fmt::Error)
        }
    }
    assert!(normalize("😀", NormalizationOptions::default(), &mut Filled).is_err());
}

#[test]
fn addresses_in_text_keep_previous_handling() {
    let options = NormalizationOptions::default();
    for input_entry in [
        "https://ejemplo/😀",
        "usuario😀@dominio",
        "/ruta/😀",
        "c:\\ruta\\😀",
    ] {
        assert_eq!(spoken_text(input_entry, options), input_entry);
    }
    assert_eq!(spoken_text("1️⃣", options), "tecla: 1");
    assert_eq!(spoken_text("1😀 casa", options), "uno cara sonriendo casa");
}

#[test]
fn unknown_components_are_not_summarized_or_hide_next_emoji() {
    let options = NormalizationOptions {
        threshold_repetition: 3,
        ..NormalizationOptions::default()
    };
    for input_entry in ["😀🏻🏻🏻", "🇦🇦🇦🇦", "\u{600}\u{301}😀"] {
        assert_eq!(spoken_text(input_entry, options), input_entry);
        assert_eq!(
            spoken_text(&format!("{input_entry}🙂"), options),
            format!("{input_entry} cara sonriendo ligeramente")
        );
    }
}
