//! Independent public contract for four units with power or quotient.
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

fn inspect_state(cases: &[(&str, &str)]) {
    for (input_entry, anticipated) in cases {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            *anticipated,
            "{input_entry}"
        );
    }
}

#[test]
fn ten_symbols_per_integer_decimal_and_separator() {
    inspect_state(&[
        ("1m²", "un metro cuadrado"),
        ("1 m²", "un metro cuadrado"),
        ("1,50m²", "uno coma cinco cero metros cuadrados"),
        ("1,50 m²", "uno coma cinco cero metros cuadrados"),
        ("21m³", "veintiún metros cúbicos"),
        ("21 m³", "veintiún metros cúbicos"),
        ("1,50m³", "uno coma cinco cero metros cúbicos"),
        ("1,50 m³", "uno coma cinco cero metros cúbicos"),
        ("1m/s", "un metro por segundo"),
        ("1 m/s", "un metro por segundo"),
        ("1,50m/s", "uno coma cinco cero metros por segundo"),
        ("1,50 m/s", "uno coma cinco cero metros por segundo"),
        ("21km/h", "veintiún kilómetros por hora"),
        ("21 km/h", "veintiún kilómetros por hora"),
        ("1,00km/h", "uno coma cero cero kilómetro por hora"),
        ("1,00 km/h", "uno coma cero cero kilómetro por hora"),
        ("1mm²", "un milímetro cuadrado"),
        ("21 mm²", "veintiún milímetros cuadrados"),
        ("1,50mm²", "uno coma cinco cero milímetros cuadrados"),
        ("1cm²", "un centímetro cuadrado"),
        ("21 cm²", "veintiún centímetros cuadrados"),
        ("1,50cm²", "uno coma cinco cero centímetros cuadrados"),
        ("1km²", "un kilómetro cuadrado"),
        ("21 km²", "veintiún kilómetros cuadrados"),
        ("1,50km²", "uno coma cinco cero kilómetros cuadrados"),
        ("1mm³", "un milímetro cúbico"),
        ("21 mm³", "veintiún milímetros cúbicos"),
        ("1,50mm³", "uno coma cinco cero milímetros cúbicos"),
        ("1cm³", "un centímetro cúbico"),
        ("21 cm³", "veintiún centímetros cúbicos"),
        ("1,50cm³", "uno coma cinco cero centímetros cúbicos"),
        ("1km³", "un kilómetro cúbico"),
        ("21 km³", "veintiún kilómetros cúbicos"),
        ("1,50km³", "uno coma cinco cero kilómetros cúbicos"),
    ]);
}

#[test]
fn signs_and_zeros_match_only_in_numerator() {
    inspect_state(&[
        ("+1m³", "más un metro cúbico"),
        ("-1 m²", "menos un metro cuadrado"),
        ("0m/s", "cero metros por segundo"),
        ("-0 km/h", "menos cero kilómetros por hora"),
        ("+1,00m²", "más uno coma cero cero metro cuadrado"),
        ("-1,000 m³", "menos uno coma cero cero cero metro cúbico"),
        (
            "1,0001m/s",
            "uno coma cero cero cero uno metros por segundo",
        ),
        ("0,00 km/h", "cero coma cero cero kilómetros por hora"),
        ("101m/s", "ciento un metros por segundo"),
        (
            "31,01 km/h",
            "treinta y uno coma cero uno kilómetros por hora",
        ),
        ("1000000m²", "un millón de metros cuadrados"),
        ("-2000000 m³", "menos dos millones de metros cúbicos"),
        (
            "1000000,00m/s",
            "un millón coma cero cero metros por segundo",
        ),
        ("1000001 km/h", "un millón un kilómetros por hora"),
    ]);
}

#[test]
fn unicode_separators_are_preserved_in_all_four_forms() {
    inspect_state(&[
        ("1\u{a0}m²", "un\u{a0}metro cuadrado"),
        ("21\u{202f}m²", "veintiún\u{202f}metros cuadrados"),
        ("1,00\u{202f}m³", "uno coma cero cero\u{202f}metro cúbico"),
        ("2,50\u{a0}m³", "dos coma cinco cero\u{a0}metros cúbicos"),
        ("21\u{a0}m/s", "veintiún\u{a0}metros por segundo"),
        (
            "1,00\u{202f}m/s",
            "uno coma cero cero\u{202f}metro por segundo",
        ),
        ("1\u{202f}km/h", "un\u{202f}kilómetro por hora"),
        (
            "2,50\u{a0}km/h",
            "dos coma cinco cero\u{a0}kilómetros por hora",
        ),
        (
            "  1 \u{a0}\u{202f}m²  2,5 km/h\n",
            "  un \u{a0}\u{202f}metro cuadrado  dos coma cinco kilómetros por hora\n",
        ),
    ]);
}

#[test]
fn closed_catalog_rejects_variants_and_prefixes() {
    for input_entry in [
        "1m^2",
        "1m2",
        "1m^3",
        "1m3",
        "1km/s",
        "1dm²",
        "1dm³",
        "1m⁴",
        "1m\u{302}2",
        "1m\u{302}3",
        "1ｍ²",
        "１m²",
        "1M²",
        "1M/S",
        "1KM/H",
        "x1m²",
        "1m²x",
        "1m²2",
        "x1m³",
        "1m³x",
        "1m³2",
        "x1m/s",
        "1m/sx",
        "1m/s2",
        "x1km/h",
        "1km/hx",
        "1km/h2",
        "1m²/s",
        "1m/s²",
        "1km/h/m",
        "1,5dm²",
        "1,5m⁴",
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            input_entry,
            "{input_entry}"
        );
    }
}

#[test]
fn rejected_pairs_use_normal_navigation() {
    inspect_state(&[
        ("1 m^2", "uno m^2"),
        ("1 m2", "uno m2"),
        ("1 dm²", "uno dm²"),
        ("1 m⁴", "uno m⁴"),
        ("1 km/s", "uno km/s"),
        ("1 m/sx", "uno m/sx"),
        ("1 m²x", "uno m²x"),
        ("1\tm²", "uno\tm²"),
        ("1\nm³", "uno\nm³"),
        ("1\u{2009}m/s", "uno\u{2009}m/s"),
        ("1\u{2003}km/h", "uno\u{2003}km/h"),
        ("1,5\tm²", "1,5\tm²"),
        ("1,5 m/sx", "1,5 m/sx"),
        ("1,5 km/s", "1,5 km/s"),
    ]);
}

#[test]
fn out_of_contract_amounts_do_not_expand_partially() {
    for input_entry in [
        "01m²",
        "--1m³",
        "+-1m/s",
        "1.5km/h",
        "1e3m²",
        "1,,5m³",
        "1,5,0m/s",
        "1,m²",
        ",5km/h",
        "01,5m²",
        "1.000,5m³",
        "9223372036854775808m²",
        "-9223372036854775808m³",
        "9223372036854775808,0m/s",
        "-9223372036854775808,0km/h",
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            input_entry,
            "{input_entry}"
        );
    }
    inspect_state(&[
        ("01 m²", "cero uno m²"),
        ("9223372036854775808 m³", "9223372036854775808 m³"),
        ("9223372036854775808,0 m/s", "9223372036854775808,0 m/s"),
    ]);
}

#[test]
fn integer_limit_preserves_cardinal_and_apocope() {
    inspect_state(&[
        (
            "9223372036854775807m²",
            "nueve trillones doscientos veintitrés mil trescientos setenta y dos billones treinta y seis mil ochocientos cincuenta y cuatro millones setecientos setenta y cinco mil ochocientos siete metros cuadrados",
        ),
        (
            "-9223372036854775807,00 km/h",
            "menos nueve trillones doscientos veintitrés mil trescientos setenta y dos billones treinta y seis mil ochocientos cincuenta y cuatro millones setecientos setenta y cinco mil ochocientos siete coma cero cero kilómetros por hora",
        ),
    ]);
}

#[test]
fn external_punctuation_does_not_name_quotient_as_slash() {
    for (tier, anticipated) in [
        (
            PunctuationLevel::NothingSelected,
            "(uno coma cinco cero metros por segundo).",
        ),
        (
            PunctuationLevel::Several,
            "(uno coma cinco cero metros por segundo) punto",
        ),
        (
            PunctuationLevel::TheMajority,
            "paréntesis de apertura uno coma cinco cero metros por segundo paréntesis de cierre punto",
        ),
        (
            PunctuationLevel::Everyone,
            "paréntesis de apertura uno coma cinco cero metros por segundo paréntesis de cierre punto",
        ),
    ] {
        let options = NormalizationOptions {
            score: tier,
            ..Default::default()
        };
        assert_eq!(spoken_text("(1,50m/s).", options), anticipated);
        assert_eq!(spoken_text("(1,50 m/s).", options), anticipated);
    }
    inspect_state(&[(
        "(21m³), 1 m²…",
        "(veintiún metros cúbicos), un metro cuadrado…",
    )]);
}

#[test]
fn nominal_context_does_not_change_masculine_units() {
    let options = NormalizationOptions {
        nouns_feminine: &["m²", "m³", "cm²", "km³", "m/s", "km/h", "casas"],
        ..Default::default()
    };
    assert_eq!(
        spoken_text("21 m² 21m³ 21 cm² 21km³ 21 m/s 21km/h 21 casas", options),
        "veintiún metros cuadrados veintiún metros cúbicos veintiún centímetros cuadrados veintiún kilómetros cúbicos veintiún metros por segundo veintiún kilómetros por hora veintiuna casas"
    );
    inspect_state(&[(
        "21 casas 1,50m²",
        "veintiuna casas uno coma cinco cero metros cuadrados",
    )]);
}

#[test]
fn integer_token_dictionaries_take_precedence_over_units() {
    let global = PronunciationDictionary::new_item(&[
        DictionaryEntry {
            original: "m²",
            pronunciation: "superficie global",
        },
        DictionaryEntry {
            original: "1,50",
            pronunciation: "cantidad global",
        },
    ]);
    let application_layer = PronunciationDictionary::new_item(&[
        DictionaryEntry {
            original: "1,50",
            pronunciation: "cantidad local",
        },
        DictionaryEntry {
            original: "m/s",
            pronunciation: "velocidad local",
        },
        DictionaryEntry {
            original: "km/h,",
            pronunciation: "símbolo completo",
        },
    ]);
    let options = NormalizationOptions {
        dictionary_global: &global,
        dictionary_application: &application_layer,
        ..Default::default()
    };
    assert_eq!(
        spoken_text("1,50 m²", options),
        "cantidad local superficie global"
    );
    assert_eq!(spoken_text("2 m/s", options), "dos velocidad local");
    assert_eq!(spoken_text("2 km/h,", options), "dos símbolo completo");
    assert_eq!(spoken_text("(2 m²)", options), "(dos superficie global)");
}

#[test]
fn local_dictionary_overrides_global_and_empty_value_omits_token() {
    let global = PronunciationDictionary::new_item(&[DictionaryEntry {
        original: "1m³",
        pronunciation: "global",
    }]);
    let application_layer = PronunciationDictionary::new_item(&[
        DictionaryEntry {
            original: "1m³",
            pronunciation: "21m²",
        },
        DictionaryEntry {
            original: "(1m²)",
            pronunciation: "",
        },
        DictionaryEntry {
            original: "km/h",
            pronunciation: "",
        },
    ]);
    let options = NormalizationOptions {
        dictionary_global: &global,
        dictionary_application: &application_layer,
        ..Default::default()
    };
    assert_eq!(spoken_text("(1m³) (1m²)", options), "(21m²) ");
    assert_eq!(spoken_text("1,50 km/h", options), "1,50 ");
}

#[test]
fn denominators_and_fragments_are_not_queried_partially() {
    let dictionary = PronunciationDictionary::new_item(&[
        DictionaryEntry {
            original: "m",
            pronunciation: "metro propio",
        },
        DictionaryEntry {
            original: "s",
            pronunciation: "segundo propio",
        },
        DictionaryEntry {
            original: "km",
            pronunciation: "distancia propia",
        },
        DictionaryEntry {
            original: "h",
            pronunciation: "hora propia",
        },
        DictionaryEntry {
            original: "²",
            pronunciation: "potencia propia",
        },
    ]);
    let options = NormalizationOptions {
        dictionary_application: &dictionary,
        ..Default::default()
    };
    assert_eq!(
        spoken_text("1m² 1 m³ 1cm² 1 km³ 1m/s 1 km/h", options),
        "un metro cuadrado un metro cúbico un centímetro cuadrado un kilómetro cúbico un metro por segundo un kilómetro por hora"
    );
}

#[test]
fn digits_do_not_combine_and_dictionary_precedence_is_preserved() {
    let options = NormalizationOptions {
        numbers: NumberStyle::Digits,
        ..Default::default()
    };
    assert_eq!(
        spoken_text("21m² 21 m³ 1,50m/s 1,00 km/h", options),
        "21m² dos uno m³ 1,50m/s 1,00 km/h"
    );
    let dictionary = PronunciationDictionary::new_item(&[DictionaryEntry {
        original: "21m²",
        pronunciation: "personalizado",
    }]);
    assert_eq!(
        spoken_text(
            "21m²",
            NormalizationOptions {
                dictionary_application: &dictionary,
                ..options
            }
        ),
        "personalizado"
    );
}

#[test]
fn addresses_and_explicit_content_preserve_navigation() {
    for contents_value in [
        ContentKind::DirectoryPath,
        ContentKind::Mail,
        ContentKind::Url,
    ] {
        let options = NormalizationOptions {
            contents_value,
            ..Default::default()
        };
        assert_eq!(spoken_text("1m² 1 m³", options), "1m² 1 m³");
        assert_eq!(spoken_text("1m/s", options), "1m barra s");
        assert_eq!(spoken_text("1 km/h", options), "1 km barra h");
    }
    inspect_state(&[
        ("a/1m²", "a/1m²"),
        ("/tmp/1m³", "/tmp/1m³"),
        ("1m/s@b.org", "1m/s@b.org"),
        ("https://x/1km/h", "https://x/1km/h"),
        ("1m/s/archivo", "1m/s/archivo"),
        ("1 km/h/archivo", "uno km/h/archivo"),
    ]);
}

#[test]
fn emoji_respects_existing_slash_limit() {
    inspect_state(&[
        ("1m²😀", "un metro cuadrado cara sonriendo"),
        ("😀1m³", "cara sonriendo un metro cúbico"),
        ("1m/s😀", "1m/s😀"),
        ("😀1km/h", "😀1km/h"),
        ("1 m²😀", "uno m² cara sonriendo"),
        ("1 m/s😀", "uno m/s😀"),
    ]);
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
fn first_error_stops_each_form_without_retry() {
    for input_entry in [
        "1m²",
        "21 m³",
        "1,50m/s",
        "(1,00\u{202f}km/h).",
        "1m²😀",
        "1m/s😀",
        "1m^2",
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
