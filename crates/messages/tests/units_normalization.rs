//! Unit contract through the public normalizer, with independent expected values.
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
fn six_units_distinguish_singular_and_plural() {
    for (input_entry, anticipated) in [
        ("1kg", "un kilogramo"),
        ("2kg", "dos kilogramos"),
        ("1g", "un gramo"),
        ("2g", "dos gramos"),
        ("1km", "un kilómetro"),
        ("2km", "dos kilómetros"),
        ("1m", "un metro"),
        ("2m", "dos metros"),
        ("1cm", "un centímetro"),
        ("2cm", "dos centímetros"),
        ("1mm", "un milímetro"),
        ("2mm", "dos milímetros"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated
        );
    }
}

#[test]
fn explicit_signs_and_zero_keep_their_meaning() {
    for (input_entry, anticipated) in [
        ("0kg", "cero kilogramos"),
        ("+0g", "más cero gramos"),
        ("-0km", "menos cero kilómetros"),
        ("+1m", "más un metro"),
        ("-1cm", "menos un centímetro"),
        ("-1mm", "menos un milímetro"),
        ("+21kg", "más veintiún kilogramos"),
        ("-21g", "menos veintiún gramos"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated
        );
    }
}

#[test]
fn apocope_and_million_wording_depend_on_full_magnitude() {
    for (input_entry, anticipated) in [
        ("21km", "veintiún kilómetros"),
        ("101g", "ciento un gramos"),
        ("1000mm", "mil milímetros"),
        ("21000cm", "veintiún mil centímetros"),
        ("1000000m", "un millón de metros"),
        ("-2000000kg", "menos dos millones de kilogramos"),
        ("21000000km", "veintiún millones de kilómetros"),
        ("1000001m", "un millón un metros"),
        ("1001000g", "un millón mil gramos"),
        ("1000000000000cm", "un billón de centímetros"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated
        );
    }
}

#[test]
fn maximum_accepted_value_is_spoken_without_overflow() {
    assert_eq!(
        spoken_text("9223372036854775807kg", NormalizationOptions::default()),
        "nueve trillones doscientos veintitrés mil trescientos setenta y dos billones treinta y seis mil ochocientos cincuenta y cuatro millones setecientos setenta y cinco mil ochocientos siete kilogramos"
    );
    assert_eq!(
        spoken_text("-9223372036854775807m", NormalizationOptions::default()),
        "menos nueve trillones doscientos veintitrés mil trescientos setenta y dos billones treinta y seis mil ochocientos cincuenta y cuatro millones setecientos setenta y cinco mil ochocientos siete metros"
    );
}

#[test]
fn unknown_forms_keep_default_literal_traversal() {
    for input_entry in [
        "00kg",
        "+01m",
        "-01g",
        "+kg",
        "-m",
        "kg",
        "1KG",
        "1Kg",
        "1Mg",
        "1kms",
        "kg1",
        "x1kg",
        "1kgx",
        "1kg2",
        "1,kg",
        "01,5kg",
        "1,5,2kg",
        "9223372036854775808,0kg",
        "1.5m",
        "1.000g",
        "1e3kg",
        "1kg/m",
        "9223372036854775808kg",
        "-9223372036854775808kg",
        "18446744073709551616g",
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            input_entry
        );
    }
}

#[test]
fn outer_signs_follow_each_punctuation_level() {
    for (tier, anticipated) in [
        (PunctuationLevel::NothingSelected, "(veintiún kilogramos)."),
        (PunctuationLevel::Several, "(veintiún kilogramos) punto"),
        (
            PunctuationLevel::TheMajority,
            "paréntesis de apertura veintiún kilogramos paréntesis de cierre punto",
        ),
        (
            PunctuationLevel::Everyone,
            "paréntesis de apertura veintiún kilogramos paréntesis de cierre punto",
        ),
    ] {
        let options = NormalizationOptions {
            score: tier,
            ..Default::default()
        };
        assert_eq!(spoken_text("(21kg).", options), anticipated);
        assert_eq!(
            spoken_text("-1m +0g", options),
            "menos un metro más cero gramos"
        );
    }
}

fn dictionaries_units() -> (
    PronunciationDictionary<'static>,
    PronunciationDictionary<'static>,
) {
    let global = PronunciationDictionary::new_item(&[
        DictionaryEntry {
            original: "1kg",
            pronunciation: "global",
        },
        DictionaryEntry {
            original: "(1kg)",
            pronunciation: "global completo",
        },
        DictionaryEntry {
            original: "2m",
            pronunciation: "",
        },
    ]);
    let application_layer = PronunciationDictionary::new_item(&[
        DictionaryEntry {
            original: "1kg",
            pronunciation: "local",
        },
        DictionaryEntry {
            original: "(21kg)",
            pronunciation: "",
        },
        DictionaryEntry {
            original: "3m",
            pronunciation: "21kg",
        },
    ]);
    (global, application_layer)
}

#[test]
fn dictionaries_precede_units_and_preserve_silences_without_recursion() {
    let (global, application_layer) = dictionaries_units();
    let options = NormalizationOptions {
        dictionary_global: &global,
        dictionary_application: &application_layer,
        ..Default::default()
    };
    assert_eq!(spoken_text("1kg 2m 3m", options), "local  21kg");
    assert_eq!(spoken_text("(1kg)", options), "(local)");
    assert_eq!(spoken_text("(21kg)", options), "");
    assert_eq!(spoken_text("(2m)", options), "()");
    assert_eq!(
        spoken_text(
            "(1kg)",
            NormalizationOptions {
                dictionary_global: &global,
                ..Default::default()
            }
        ),
        "global completo"
    );
}

#[test]
fn digit_and_identifier_styles_preserve_existing_contract() {
    let numerals = NormalizationOptions {
        numbers: NumberStyle::Digits,
        ..Default::default()
    };
    assert_eq!(spoken_text("21kg -1m +0g", numerals), "21kg -1m +0g");
    assert_eq!(
        spoken_text(
            "21kg 1m abc12",
            NormalizationOptions {
                separate_identifiers: true,
                ..numerals
            }
        ),
        "21 kg 1 m abc 12"
    );
    assert_eq!(
        spoken_text(
            "21kg abc12",
            NormalizationOptions {
                separate_identifiers: true,
                ..Default::default()
            }
        ),
        "veintiún kilogramos abc 12"
    );
    assert_eq!(
        spoken_text(
            "111kg aaa",
            NormalizationOptions {
                threshold_repetition: 3,
                ..Default::default()
            }
        ),
        "ciento once kilogramos a repetido tres veces"
    );
}

#[test]
fn explicit_addresses_bypass_units_and_dictionaries() {
    let dictionary = PronunciationDictionary::new_item(&[DictionaryEntry {
        original: "1kg",
        pronunciation: "peso personalizado",
    }]);
    for (contents_value, input_entry, anticipated) in [
        (
            ContentKind::DirectoryPath,
            "/tmp/1kg",
            "barra tmp barra 1kg",
        ),
        (
            ContentKind::Mail,
            "1kg@ejemplo.org",
            "1kg arroba ejemplo punto org",
        ),
        (
            ContentKind::Url,
            "https://ejemplo.org/21km",
            "https dos puntos barra barra ejemplo punto org barra 21km",
        ),
    ] {
        let options = NormalizationOptions {
            contents_value,
            dictionary_application: &dictionary,
            ..Default::default()
        };
        assert_eq!(spoken_text("1kg", options), "1kg");
        assert_eq!(spoken_text(input_entry, options), anticipated);
    }
    assert_eq!(
        spoken_text(
            "a/1kg 1kg@b.org https://x/1m",
            NormalizationOptions::default()
        ),
        "a/1kg 1kg@b.org https://x/1m"
    );
}

#[test]
fn unicode_spaces_and_noun_context_preserve_units() {
    for (input_entry, anticipated) in [
        ("１kg ١m 1㎏ 1kɡ λ", "１kg ١m 1㎏ 1kɡ λ"),
        ("1kg\u{a0}\t2m\n", "un kilogramo\u{a0}\tdos metros\n"),
        ("21kg casas", "veintiún kilogramos casas"),
        ("1m casa", "un metro casa"),
        ("21kg😀", "veintiún kilogramos cara sonriendo"),
        ("😀1m", "cara sonriendo un metro"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated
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
fn first_writer_error_stops_entire_normalizer() {
    for input_entry in [
        "1kg",
        "+0g",
        "-21m",
        "1000000cm",
        "21kg😀",
        "(2mm).",
        "1,5kg",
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

#[test]
fn decimals_preserve_digits_sign_and_agreement() {
    for (input_entry, anticipated) in [
        ("1,50kg", "uno coma cinco cero kilogramos"),
        ("21,1g", "veintiuno coma uno gramos"),
        ("-0,01km", "menos cero coma cero uno kilómetros"),
        ("+1,0m", "más uno coma cero metro"),
        ("-1,00cm", "menos uno coma cero cero centímetro"),
        ("0,0mm", "cero coma cero milímetros"),
        ("1000000,0m", "un millón coma cero metros"),
        (
            "1,000000000000000000000000001kg",
            "uno coma cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero uno kilogramos",
        ),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated,
            "{input_entry}"
        );
    }
}

// Keep the letter of an address, the noun of a parenthesis and the sign of an option.
#[test]
fn keeps_what_a_number_belongs_to() {
    for (input_entry, anticipated) in [
        (
            "Rivadavia 4500, 5 A",
            "Rivadavia cuatro mil quinientos, cinco A",
        ),
        ("piso 3 B", "piso tres B"),
        ("asiento 12A", "asiento 12A"),
        ("12 V y 2 L", "doce voltios y dos litros"),
        ("Descargas (1 archivo)", "Descargas (un archivo)"),
        (
            "«1 línea» (21 ventanas)",
            "«una línea» (veintiuna ventanas)",
        ),
        ("xargs -0", "xargs menos cero"),
        ("−0 y -1", "menos cero y menos uno"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated,
            "{input_entry}"
        );
    }
}

// Read desktop storage sizes, timing statistics and network speeds as quantities.
#[test]
fn reads_information_units_and_data_rates() {
    let options = NormalizationOptions::default();
    for (input_entry, anticipated) in [
        ("1B", "1B"),
        ("21 kB", "veintiún kilobytes"),
        ("1 KB", "un kilobyte"),
        ("2MB", "dos megabytes"),
        ("3,50 GB", "tres coma cinco cero gigabytes"),
        ("2TB", "dos terabytes"),
        ("1 KiB", "un kibibyte"),
        ("21 MiB", "veintiún mebibytes"),
        ("4 GiB", "cuatro gibibytes"),
        ("1\u{202f}TiB", "un\u{202f}tebibyte"),
        ("(1 Mbit/s).", "(un megabit por segundo)."),
        ("21 Mbps", "veintiún megabits por segundo"),
        (
            "1 bit/s y 21 bps",
            "un bit por segundo y veintiún bits por segundo",
        ),
        ("2B/s", "dos bytes por segundo"),
        ("1 MB/s", "un megabyte por segundo"),
        ("3 Gbps", "tres gigabits por segundo"),
        ("5kB/s", "cinco kilobytes por segundo"),
        ("2 GB/s", "dos gigabytes por segundo"),
        ("-40 °F", "menos cuarenta grados Fahrenheit"),
        ("21ns", "veintiún nanosegundos"),
        ("1mb 2mbps 3Mb/s 4MIB", "1mb 2mbps 3Mb/s 4MIB"),
        ("1.5GB", "1.5GB"),
    ] {
        assert_eq!(
            spoken_text(input_entry, options),
            anticipated,
            "{input_entry}"
        );
    }
    let digits = NormalizationOptions {
        numbers: NumberStyle::Digits,
        ..options
    };
    assert_eq!(spoken_text("21 MiB", digits), "dos uno MiB");
    assert_eq!(spoken_text("1MB", digits), "1MB");
}
