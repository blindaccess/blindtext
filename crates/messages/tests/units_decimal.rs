//! Public contract of decimal quantities with units; independent expected values.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use domain::{NumberStyle, PunctuationLevel};
use messages::{
    ContentKind, DictionaryEntry, NormalizationOptions, PronunciationDictionary, normalize,
};
use std::fmt::{self, Write};

fn spoken_text(input_entry: &str, options: NormalizationOptions<'_>) -> String {
    let mut output_result = String::new();
    normalize(input_entry, options, &mut output_result).unwrap();
    output_result
}

#[test]
fn six_symbols_allow_adjacent_and_spaced_decimals() {
    for (input_entry, anticipated) in [
        ("1,50kg", "uno coma cinco cero kilogramos"),
        ("1,50 kg", "uno coma cinco cero kilogramos"),
        ("0,25g", "cero coma dos cinco gramos"),
        ("0,25 g", "cero coma dos cinco gramos"),
        ("2,30km", "dos coma tres cero kilómetros"),
        ("2,30 km", "dos coma tres cero kilómetros"),
        ("3,04m", "tres coma cero cuatro metros"),
        ("3,04 m", "tres coma cero cuatro metros"),
        ("4,05cm", "cuatro coma cero cinco centímetros"),
        ("4,05 cm", "cuatro coma cero cinco centímetros"),
        ("5,06mm", "cinco coma cero seis milímetros"),
        ("5,06 mm", "cinco coma cero seis milímetros"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated,
            "{input_entry}"
        );
    }
}

#[test]
fn singular_depends_on_value_and_fractional_zeros_are_preserved() {
    for (input_entry, anticipated) in [
        ("1,0kg", "uno coma cero kilogramo"),
        ("+1,00 g", "más uno coma cero cero gramo"),
        ("-1,000m", "menos uno coma cero cero cero metro"),
        ("1,0001 km", "uno coma cero cero cero uno kilómetros"),
        ("0,0cm", "cero coma cero centímetros"),
        ("+0,00 mm", "más cero coma cero cero milímetros"),
        ("-0,000kg", "menos cero coma cero cero cero kilogramos"),
        ("-0,01 g", "menos cero coma cero uno gramos"),
        (
            "1,0123456789m",
            "uno coma cero uno dos tres cuatro cinco seis siete ocho nueve metros",
        ),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated,
            "{input_entry}"
        );
    }
}

#[test]
fn cardinal_before_comma_stays_separate_without_adding_de() {
    for (input_entry, anticipated) in [
        ("21,01kg", "veintiuno coma cero uno kilogramos"),
        ("31,20 g", "treinta y uno coma dos cero gramos"),
        ("101,0m", "ciento uno coma cero metros"),
        ("1000000,00 km", "un millón coma cero cero kilómetros"),
        ("-2000000,5cm", "menos dos millones coma cinco centímetros"),
        ("1000001,0 mm", "un millón uno coma cero milímetros"),
        ("21,1kg casas", "veintiuno coma uno kilogramos casas"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated,
            "{input_entry}"
        );
    }
}

#[test]
fn maximum_integer_is_valid_without_limiting_fractional_precision() {
    assert_eq!(
        spoken_text("9223372036854775807,05kg", NormalizationOptions::default()),
        "nueve trillones doscientos veintitrés mil trescientos setenta y dos billones treinta y seis mil ochocientos cincuenta y cuatro millones setecientos setenta y cinco mil ochocientos siete coma cero cinco kilogramos"
    );
    assert_eq!(
        spoken_text(
            "-1,999999999999999999999999 m",
            NormalizationOptions::default()
        ),
        "menos uno coma nueve nueve nueve nueve nueve nueve nueve nueve nueve nueve nueve nueve nueve nueve nueve nueve nueve nueve nueve nueve nueve nueve nueve nueve metros"
    );
}

#[test]
fn accepted_separators_and_chained_pairs_preserve_spacing() {
    assert_eq!(
        spoken_text(
            "  1,50\u{a0}kg  21,01\u{202f}km\n",
            NormalizationOptions::default()
        ),
        "  uno coma cinco cero\u{a0}kilogramos  veintiuno coma cero uno\u{202f}kilómetros\n"
    );
    assert_eq!(
        spoken_text(
            "1,0 \u{a0}\u{202f} m 2kg 3,5g 1 mm",
            NormalizationOptions::default()
        ),
        "uno coma cero \u{a0}\u{202f} metro dos kilogramos tres coma cinco gramos un milímetro"
    );
}

#[test]
fn malformed_decimals_do_not_expand_adjacent_prefixes() {
    for input_entry in [
        "1,,5kg",
        "1,5,0kg",
        "1,kg",
        ",5kg",
        "01,5kg",
        "00,0m",
        "+01,0g",
        "--1,5m",
        "+-1,5m",
        "1,5KG",
        "1,5Kg",
        "1,5Mg",
        "1,5kgx",
        "x1,5kg",
        "1,5kg2",
        "1,5kg/m",
        "1.5kg",
        "1.000,5kg",
        "1,5e3kg",
        "9223372036854775808,0kg",
        "-9223372036854775808,0kg",
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            input_entry,
            "{input_entry}"
        );
    }
}

#[test]
fn rejected_pairs_preserve_normal_navigation() {
    for (input_entry, anticipated) in [
        ("1,,5 kg", "1,,5 kg"),
        ("1,5,0 kg", "1,5,0 kg"),
        ("1, kg", "uno, kg"),
        (",5 kg", ",5 kg"),
        ("01,5 kg", "01,5 kg"),
        ("1.5 kg", "1.5 kg"),
        ("1,5 kg/m", "1,5 kg/m"),
        ("1,5 KG", "1,5 KG"),
        ("1,5\tkg", "1,5\tkg"),
        ("1,5\nkg", "1,5\nkg"),
        ("1,5\rkg", "1,5\rkg"),
        ("1,5\u{2009}kg", "1,5\u{2009}kg"),
        ("1,5\u{2003}kg", "1,5\u{2003}kg"),
        ("1,5\u{a0}\tkg", "1,5\u{a0}\tkg"),
        ("9223372036854775808,0 kg", "9223372036854775808,0 kg"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated,
            "{input_entry}"
        );
    }
}

#[test]
fn unicode_digits_and_similar_symbols_are_not_catalogued() {
    for input_entry in [
        "１,5kg", "1,５kg", "١,5m", "1,٥m", "1，5kg", "1٫5kg", "1,5㎏", "1,5kɡ", "１,5 kg",
        "1,５ kg", "١,5 m", "1,٥ m", "1,5 ｍ", "1,5 kɡ",
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            input_entry,
            "{input_entry}"
        );
    }
}

#[test]
fn external_punctuation_is_named_without_changing_decimal_comma() {
    for (tier, anticipated) in [
        (
            PunctuationLevel::NothingSelected,
            "(uno coma cinco cero kilogramos).",
        ),
        (
            PunctuationLevel::Several,
            "(uno coma cinco cero kilogramos) punto",
        ),
        (
            PunctuationLevel::TheMajority,
            "paréntesis de apertura uno coma cinco cero kilogramos paréntesis de cierre punto",
        ),
        (
            PunctuationLevel::Everyone,
            "paréntesis de apertura uno coma cinco cero kilogramos paréntesis de cierre punto",
        ),
    ] {
        let options = NormalizationOptions {
            score: tier,
            ..Default::default()
        };
        assert_eq!(spoken_text("(1,50kg).", options), anticipated);
        assert_eq!(spoken_text("(1,50 kg).", options), anticipated);
    }
}

#[test]
fn dictionaries_on_either_token_block_pairing() {
    let global = PronunciationDictionary::new_item(&[
        DictionaryEntry {
            original: "1,50",
            pronunciation: "cantidad global",
        },
        DictionaryEntry {
            original: "kg",
            pronunciation: "símbolo global",
        },
        DictionaryEntry {
            original: "(1,50",
            pronunciation: "cantidad completa global",
        },
    ]);
    let application_layer = PronunciationDictionary::new_item(&[
        DictionaryEntry {
            original: "1,50",
            pronunciation: "cantidad local",
        },
        DictionaryEntry {
            original: "m",
            pronunciation: "",
        },
        DictionaryEntry {
            original: "g,",
            pronunciation: "símbolo completo",
        },
    ]);
    let options = NormalizationOptions {
        dictionary_global: &global,
        dictionary_application: &application_layer,
        ..Default::default()
    };
    assert_eq!(
        spoken_text("1,50 kg", options),
        "cantidad local símbolo global"
    );
    assert_eq!(
        spoken_text("(1,50 kg)", options),
        "(cantidad local símbolo global)"
    );
    assert_eq!(spoken_text("2,5 m", options), "2,5 ");
    assert_eq!(spoken_text("2,5 g,", options), "2,5 símbolo completo");
    assert_eq!(spoken_text("2,5 cm", options), "dos coma cinco centímetros");
}

#[test]
fn adjacent_dictionaries_take_precedence_and_replacements_are_not_normalized() {
    let global = PronunciationDictionary::new_item(&[
        DictionaryEntry {
            original: "1,5kg",
            pronunciation: "global",
        },
        DictionaryEntry {
            original: "(1,5kg)",
            pronunciation: "global completo",
        },
    ]);
    let application_layer = PronunciationDictionary::new_item(&[
        DictionaryEntry {
            original: "1,5kg",
            pronunciation: "21kg",
        },
        DictionaryEntry {
            original: "(2,0m)",
            pronunciation: "",
        },
    ]);
    let options = NormalizationOptions {
        dictionary_global: &global,
        dictionary_application: &application_layer,
        ..Default::default()
    };
    assert_eq!(spoken_text("(1,5kg) (2,0m)", options), "(21kg) ");
}

#[test]
fn explicit_digit_and_content_styles_preserve_priorities() {
    let numerals = NormalizationOptions {
        numbers: NumberStyle::Digits,
        ..Default::default()
    };
    assert_eq!(
        spoken_text("21,50kg -1,0 m +0,00g", numerals),
        "21,50kg -1,0 m +0,00g"
    );
    let dictionary = PronunciationDictionary::new_item(&[DictionaryEntry {
        original: "1,5kg",
        pronunciation: "cantidad personalizada",
    }]);
    for contents_value in [
        ContentKind::DirectoryPath,
        ContentKind::Mail,
        ContentKind::Url,
    ] {
        let options = NormalizationOptions {
            contents_value,
            dictionary_application: &dictionary,
            ..Default::default()
        };
        assert_eq!(spoken_text("1,5kg 1,5 kg", options), "1,5kg 1,5 kg");
        assert_eq!(spoken_text("a/1,5kg", options), "a barra 1,5kg");
    }
    assert_eq!(
        spoken_text(
            "a/1,5kg 1,5kg@b.org https://x/1,5m",
            NormalizationOptions::default()
        ),
        "a/1,5kg 1,5kg@b.org https://x/1,5m"
    );
}

#[test]
fn adjacent_emojis_and_nominal_context_preserve_previous_navigation() {
    for (input_entry, anticipated) in [
        ("1,5kg😀", "uno coma cinco kilogramos cara sonriendo"),
        ("😀1,0m", "cara sonriendo uno coma cero metro"),
        ("1,5 kg😀", "1,5 kg cara sonriendo"),
        ("😀1,5 kg", "cara sonriendo 1,5 kg"),
        (
            "21\u{a0}casas 21,5 kg",
            "veintiuna\u{a0}casas veintiuno coma cinco kilogramos",
        ),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated,
            "{input_entry}"
        );
    }
}

#[derive(Default)]
struct DestinationControlled {
    calls: usize,
    fail_in: usize,
    written: String,
}

impl Write for DestinationControlled {
    fn write_str(&mut self, spoken_text: &str) -> fmt::Result {
        self.calls += 1;
        if self.calls == self.fail_in {
            return Err(fmt::Error);
        }
        self.written.push_str(spoken_text);
        Ok(())
    }
}

#[test]
fn writer_stops_at_first_decimal_or_rejection_error() {
    for input_entry in [
        "-0,00kg",
        "(1,50 kg).",
        "21,01\u{202f}km",
        "1000000,5m",
        "1,5kg😀",
        "1,,5kg",
    ] {
        let mut complete_item = DestinationControlled::default();
        normalize(
            input_entry,
            NormalizationOptions::default(),
            &mut complete_item,
        )
        .unwrap();
        assert!(complete_item.calls > 0);
        for fail_in in 1..=complete_item.calls {
            let mut destination = DestinationControlled {
                fail_in,
                ..Default::default()
            };
            assert_eq!(
                normalize(
                    input_entry,
                    NormalizationOptions::default(),
                    &mut destination
                ),
                Err(fmt::Error)
            );
            assert_eq!(destination.calls, fail_in);
            assert!(complete_item.written.starts_with(&destination.written));
        }
    }
}
