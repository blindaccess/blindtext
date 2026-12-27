//! Contract of pairs spaced by the public normalizer.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use domain::{NumberStyle, PunctuationLevel};
use messages::{
    ContentKind, DictionaryEntry, NormalizationOptions, PronunciationDictionary, normalize,
};

fn spoken_text(input_entry: &str, options: NormalizationOptions<'_>) -> String {
    let mut output_result = String::new();
    normalize(input_entry, options, &mut output_result).unwrap();
    output_result
}

#[test]
fn celsius_degrees_reuse_unit_grammar() {
    for (input_entry, anticipated) in [
        ("1 °C", "un grado Celsius"),
        ("21 °C", "veintiún grados Celsius"),
        ("-1 °C", "menos un grado Celsius"),
        ("-1,5 °C", "menos uno coma cinco grados Celsius"),
        ("1°C", "un grado Celsius"),
        ("1 °Cx", "uno °Cx"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated,
            "{input_entry}"
        );
    }
}

#[test]
fn preserves_each_separator_between_six_symbols_and_three_spaces() {
    for (input_entry, anticipated) in [
        ("1 kg", "un kilogramo"),
        ("2\u{a0}g", "dos\u{a0}gramos"),
        ("21\u{202f}km", "veintiún\u{202f}kilómetros"),
        ("1  m", "un  metro"),
        ("2\u{a0}\u{202f}cm", "dos\u{a0}\u{202f}centímetros"),
        ("21 \u{a0}\u{202f} mm", "veintiún \u{a0}\u{202f} milímetros"),
        ("1000000\u{202f}kg", "un millón de\u{202f}kilogramos"),
        ("-2000000  g", "menos dos millones de  gramos"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated
        );
    }
}

#[test]
fn preserves_edge_spaces_and_chained_pairs() {
    assert_eq!(
        spoken_text("  21\u{a0}km  1 g\n", NormalizationOptions::default()),
        "  veintiún\u{a0}kilómetros  un gramo\n"
    );
}

#[test]
fn adjacent_symbols_and_external_punctuation_preserve_navigation() {
    for (input_entry, anticipated) in [
        ("+0 kg", "más cero kilogramos"),
        ("-0\u{a0}m", "menos cero\u{a0}metros"),
        ("+1\u{202f}cm", "más un\u{202f}centímetro"),
        ("-21 mm", "menos veintiún milímetros"),
        ("21 km,", "veintiún kilómetros,"),
        ("1 kg…", "un kilogramo…"),
        ("(21 km).", "(veintiún kilómetros)."),
        ("- 21 km", "- veintiún kilómetros"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated
        );
    }
    let options = NormalizationOptions {
        score: PunctuationLevel::Everyone,
        ..Default::default()
    };
    assert_eq!(
        spoken_text("(21 km).", options),
        "paréntesis de apertura veintiún kilómetros paréntesis de cierre punto"
    );
}

#[test]
fn rejections_follow_normalization_for_both_tokens() {
    for (input_entry, anticipated) in [
        ("01 kg", "cero uno kg"),
        ("+01 m", "más cero uno m"),
        ("9223372036854775808 kg", "9223372036854775808 kg"),
        ("1.5 kg", "1.5 kg"),
        ("1.000 kg", "1.000 kg"),
        ("1 kg/m", "uno kg/m"),
        ("1 KM", "uno KM"),
        ("1 kgx", "uno kgx"),
        ("peso21 kg", "peso21 kg"),
        ("1, kg", "uno, kg"),
        ("1\tkg", "uno\tkg"),
        ("1\nkg", "uno\nkg"),
        ("1\rkg", "uno\rkg"),
        ("1\u{2009}kg", "uno\u{2009}kg"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated
        );
    }
}

#[test]
fn accepts_signed_maximum_and_rejects_next_value() {
    for quantity in ["9223372036854775807", "-9223372036854775807"] {
        let continuous = spoken_text(&format!("{quantity}kg"), NormalizationOptions::default());
        let spacing_interval =
            spoken_text(&format!("{quantity} kg"), NormalizationOptions::default());
        assert_eq!(spacing_interval, continuous);
        assert!(spacing_interval.ends_with(" kilogramos"));
        assert!(spacing_interval.contains("nueve trillones"));
    }
    assert_eq!(
        spoken_text("9223372036854775808 kg", NormalizationOptions::default()),
        "9223372036854775808 kg"
    );
}

#[test]
fn nominal_unicode_context_and_dictionary_preserve_priorities() {
    assert_eq!(
        spoken_text("21\u{a0}casa", NormalizationOptions::default()),
        "veintiuna\u{a0}casa"
    );
    assert_eq!(
        spoken_text("21\u{202f}informe", NormalizationOptions::default()),
        "veintiún\u{202f}informe"
    );
    let dictionary = PronunciationDictionary::new_item(&[DictionaryEntry {
        original: "kg",
        pronunciation: "símbolo propio",
    }]);
    let options = NormalizationOptions {
        dictionary_application: &dictionary,
        ..Default::default()
    };
    assert_eq!(
        spoken_text("21\u{202f}kg", options),
        "veintiuno\u{202f}símbolo propio"
    );
}

#[test]
fn dictionary_on_either_token_blocks_pairing() {
    let global = PronunciationDictionary::new_item(&[
        DictionaryEntry {
            original: "kg",
            pronunciation: "símbolo global",
        },
        DictionaryEntry {
            original: "2",
            pronunciation: "cantidad global",
        },
    ]);
    let application_layer = PronunciationDictionary::new_item(&[
        DictionaryEntry {
            original: "21",
            pronunciation: "cantidad local",
        },
        DictionaryEntry {
            original: "m",
            pronunciation: "símbolo local",
        },
        DictionaryEntry {
            original: "km,",
            pronunciation: "símbolo completo",
        },
    ]);
    let options = NormalizationOptions {
        dictionary_global: &global,
        dictionary_application: &application_layer,
        ..Default::default()
    };
    assert_eq!(
        spoken_text("21 kg", options),
        "cantidad local símbolo global"
    );
    assert_eq!(spoken_text("2 m", options), "cantidad global símbolo local");
    assert_eq!(spoken_text("1 km,", options), "uno símbolo completo");
    assert_eq!(spoken_text("1 cm", options), "un centímetro");
}

#[test]
fn digit_style_and_explicit_contexts_do_not_combine() {
    let numerals = NormalizationOptions {
        numbers: NumberStyle::Digits,
        ..Default::default()
    };
    assert_eq!(spoken_text("21 kg", numerals), "dos uno kg");
    for contents_value in [
        ContentKind::DirectoryPath,
        ContentKind::Mail,
        ContentKind::Url,
    ] {
        let options = NormalizationOptions {
            contents_value,
            ..Default::default()
        };
        assert_eq!(spoken_text("21 kg", options), "21 kg");
    }
    assert_eq!(
        spoken_text("21kg 21 km", NormalizationOptions::default()),
        "veintiún kilogramos veintiún kilómetros"
    );
}

#[test]
fn minimum_i64_keeps_ordinary_cardinal_without_expanding_units() {
    let mut anticipated = String::new();
    messages::write_cardinal(i64::MIN, &mut anticipated).unwrap();
    anticipated.push_str(" kg");
    assert_eq!(
        spoken_text("-9223372036854775808 kg", NormalizationOptions::default()),
        anticipated
    );
}

#[test]
fn spaced_decimals_preserve_separator() {
    for (input_entry, anticipated) in [
        ("1,50 kg", "uno coma cinco cero kilogramos"),
        ("21,1\u{a0}g", "veintiuno coma uno\u{a0}gramos"),
        ("-1,00\u{202f}m", "menos uno coma cero cero\u{202f}metro"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated
        );
    }
}
