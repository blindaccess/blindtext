//! regressions of the numeric context and of the signs sent to the voice.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use domain::PunctuationLevel;
use messages::{NormalizationOptions, normalize};
use proptest::prelude::*;
use std::fmt::{self, Write};

fn spoken_text(input_entry: &str, options: NormalizationOptions<'_>) -> String {
    let mut output_result = String::new();
    normalize(input_entry, options, &mut output_result).unwrap();
    output_result
}

#[test]
fn quantities_and_ordinals_apocopate_only_with_explicit_masculine_vocabulary() {
    for (input_entry, anticipated) in [
        ("21 informes", "veintiún informes"),
        ("1 archivo", "un archivo"),
        ("31 archivos", "treinta y un archivos"),
        ("1000000 archivos", "un millón de archivos"),
        ("-2000000000000 archivos", "menos dos billones de archivos"),
        ("1200000 archivos", "un millón doscientos mil archivos"),
        ("1000000 proyectos", "un millón proyectos"),
        ("1000000 de archivos", "un millón de archivos"),
        ("1º piso", "primer piso"),
        ("3º piso", "tercer piso"),
        ("13º piso", "decimotercer piso"),
        ("21º piso", "vigésimo primer piso"),
        ("1  \tarchivo", "un  \tarchivo"),
        ("1 archivo.", "un archivo."),
        ("1, archivo", "uno, archivo"),
        ("1 ¿archivo?", "uno ¿archivo?"),
        ("1 casa", "una casa"),
        ("1 directorio", "uno directorio"),
        ("1º 3º", "primero tercero"),
        ("21", "veintiuno"),
        ("-21 informes", "menos veintiún informes"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated
        );
    }
    let options = NormalizationOptions {
        nouns_masculine: &["directorio"],
        ..NormalizationOptions::default()
    };
    assert_eq!(spoken_text("1 directorio", options), "un directorio");
    assert_eq!(spoken_text("1 archivo", options), "uno archivo");
}

#[test]
fn real_normalizer_handles_feminine_cardinals() {
    let options = NormalizationOptions {
        nouns_feminine: &["casa", "casas", "ventanas", "páginas"],
        ..NormalizationOptions::default()
    };
    for (input_entry, anticipated) in [
        ("1 casa", "una casa"),
        ("0 casas", "cero casas"),
        ("500 casas", "quinientas casas"),
        ("1200000 casas", "un millón doscientas mil casas"),
        ("-01 casas", "menos cero uno casas"),
        ("21 casas", "veintiuna casas"),
        ("31 ventanas", "treinta y una ventanas"),
        ("221 páginas", "doscientas veintiuna páginas"),
        ("21000 casas", "veintiuna mil casas"),
        ("231000 casas", "doscientas treinta y una mil casas"),
        ("1000000 casas", "un millón de casas"),
        ("21000000 casas", "veintiún millones de casas"),
        ("1000001 casas", "un millón una casas"),
        (
            "221000000000 casas",
            "doscientos veintiún mil millones de casas",
        ),
        ("1000000000000 casas", "un billón de casas"),
        ("1000000000000000000 casas", "un trillón de casas"),
        ("-21 casas", "menos veintiuna casas"),
        ("+21 casas", "más dos uno casas"),
        ("021 casas", "cero dos uno casas"),
        ("1, casa", "uno, casa"),
        ("1 ¿casa?", "uno ¿casa?"),
        ("1 persona", "uno persona"),
        ("1º casa", "primero casa"),
        ("1ª casa", "primera casa"),
        (
            "-9223372036854775808 casas",
            "menos nueve trillones doscientos veintitrés mil trescientos setenta y dos billones treinta y seis mil ochocientos cincuenta y cuatro millones setecientas setenta y cinco mil ochocientas ocho casas",
        ),
    ] {
        assert_eq!(
            spoken_text(input_entry, options),
            anticipated,
            "{input_entry}"
        );
    }
}

#[test]
fn each_vocabulary_decides_its_own_gender() {
    assert_eq!(
        spoken_text("1 ventana", NormalizationOptions::default()),
        "una ventana"
    );
    let options = NormalizationOptions {
        nouns_feminine: &["persona"],
        ..NormalizationOptions::default()
    };
    assert_eq!(spoken_text("1 persona", options), "una persona");
    assert_eq!(spoken_text("1 casa", options), "uno casa");
    let conflict = NormalizationOptions {
        nouns_masculine: &["casa"],
        nouns_feminine: &["casa"],
        ..NormalizationOptions::default()
    };
    assert_eq!(spoken_text("1 casa", conflict), "uno casa");
    assert_eq!(spoken_text("1º casa", conflict), "primer casa");
}

#[test]
fn expands_explicit_apocope_for_compound_ordinals() {
    for (input_entry, anticipated) in [
        ("11.er piso", "decimoprimer piso"),
        ("13.er piso", "decimotercer piso"),
        ("21.er piso", "vigésimo primer piso"),
        ("103.er piso", "centésimo tercer piso"),
        ("11º piso", "undécimo piso"),
        ("21.er casa", "21.er casa"),
        ("22.er piso", "22.er piso"),
        ("01.er piso", "01.er piso"),
        ("10001.er piso", "diezmilésimo primer piso"),
        ("2000013.er piso", "dosmillonésimo decimotercer piso"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated
        );
    }
}

#[test]
fn explicit_feminine_ordinals_reuse_range_and_composition() {
    for (input_entry, anticipated) in [
        ("1ª", "primera"),
        ("3ª casa", "tercera casa"),
        ("13ª", "decimotercera"),
        ("21ª", "vigésima primera"),
        ("101ª", "centésima primera"),
        ("999ª", "noningentésima nonagésima novena"),
        ("0ª 1000ª 10000ª", "0ª milésima diezmilésima"),
        ("10001.ª", "diezmilésima primera"),
        ("21000º", "veintiunmilésimo"),
        ("31003ª", "treintaiunmilésima tercera"),
        ("100000.º", "cienmilésimo"),
        ("500000ª", "quinientosmilésima"),
        ("1000000.ª 1000001ª", "millonésima millonésima primera"),
        (
            "2001248.º",
            "dosmillonésimo milésimo ducentésimo cuadragésimo octavo",
        ),
        ("1000000000ª", "milmillonésima"),
        ("1001000000001ª", "billonésima milmillonésima primera"),
        ("1000000000000000000.º", "trillonésimo"),
        ("18446744073709551616º", "18446744073709551616º"),
        ("21ª,", "vigésima primera,"),
        ("21º", "vigésimo primero"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated
        );
    }
}

#[test]
fn numeric_dictionary_precedes_feminine_context() {
    use messages::{DictionaryEntry, PronunciationDictionary};
    let entries = [DictionaryEntry {
        original: "21",
        pronunciation: "personalizado",
    }];
    let dictionary = PronunciationDictionary::new(&entries);
    let options = NormalizationOptions {
        dictionary_application: &dictionary,
        ..NormalizationOptions::default()
    };
    assert_eq!(spoken_text("21 casas", options), "personalizado casas");
}

#[test]
fn signs_zeros_and_negative_extremes_preserve_information() {
    for (input_entry, anticipated) in [
        ("007", "cero cero siete"),
        ("0800", "cero ocho cero cero"),
        ("+54", "más cinco cuatro"),
        ("-007", "menos cero cero siete"),
        ("+000", "más cero cero cero"),
        (
            "00000000000000000000000",
            "cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero cero",
        ),
        ("¿C# y C++?", "¿C# y C++?"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated
        );
    }
    let mut anticipated = String::new();
    messages::write_cardinal(i64::MIN, &mut anticipated).unwrap();
    assert_eq!(
        spoken_text(&i64::MIN.to_string(), NormalizationOptions::default()),
        anticipated
    );
    assert_eq!(
        spoken_text(
            "C# C++?",
            NormalizationOptions {
                score: PunctuationLevel::Everyone,
                ..NormalizationOptions::default()
            }
        ),
        "C numeral C más más interrogación"
    );
}

#[test]
fn repetition_keeps_unicode_symbols_and_endpoints_unchanged() {
    for (input_entry, anticipated) in [
        ("¿ñññ?", "¿ñ repetido tres veces?"),
        ("λ!!!𐍈", "λ!!!𐍈"),
        ("ñññC++?🦀", "ñ repetido tres veces C++? cangrejo"),
        ("C+++", "C+++"),
        ("«aaa»", "«a repetido tres veces»"),
        ("a###b", "a###b"),
    ] {
        assert_eq!(
            spoken_text(
                input_entry,
                NormalizationOptions {
                    threshold_repetition: 3,
                    ..NormalizationOptions::default()
                }
            ),
            anticipated
        );
    }
    assert_eq!(
        spoken_text(
            "a!!!b",
            NormalizationOptions {
                threshold_repetition: 3,
                score: PunctuationLevel::Everyone,
                ..NormalizationOptions::default()
            }
        ),
        "a exclamación repetido tres veces b"
    );
}

/// Fails in one of its calls.
struct Destination {
    calls: usize,
    upper_bound: usize,
}
impl Write for Destination {
    fn write_str(&mut self, _: &str) -> fmt::Result {
        self.calls += 1;
        if self.calls == self.upper_bound {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

const INPUTS_WITH_SEVERAL_WRITES: [&str; 13] = [
    "007",
    "+54",
    "-9223372036854775808 informes",
    "21 informes",
    "221000000 casas",
    "1000000 archivos",
    "-9223372036854775808 casas",
    "1º piso",
    "3º piso",
    "1ª casa",
    "1001000000001ª",
    "¿ñññC+++?",
    "λ!!!𐍈",
];

#[test]
fn traversal_stops_retrying_after_first_destination_error() {
    for input_entry in INPUTS_WITH_SEVERAL_WRITES {
        for score in [
            PunctuationLevel::NothingSelected,
            PunctuationLevel::Everyone,
        ] {
            let options = NormalizationOptions {
                score,
                threshold_repetition: 3,
                ..NormalizationOptions::default()
            };
            let mut count_items = Destination {
                calls: 0,
                upper_bound: usize::MAX,
            };
            normalize(input_entry, options, &mut count_items).unwrap();
            for upper_bound in 1..=count_items.calls {
                let mut unsuccessful = Destination {
                    calls: 0,
                    upper_bound,
                };
                assert_eq!(
                    normalize(input_entry, options, &mut unsuccessful),
                    Err(fmt::Error)
                );
                assert_eq!(unsuccessful.calls, upper_bound);
            }
        }
    }
}

proptest! {
    #[test]
    fn versions_ip_and_emails_preserve_components(
        a in 0_u8..=255, b in 0_u8..=255, c in 0_u8..=255, d in 0_u8..=255,
        user in "[a-z]{1,12}",
        threshold in 0_usize..=5,
    ) {
        let input_entry = format!("{a}.{b}.{c} {a}.{b}.{c}.{d} {user}{a}@ejemplo.org https://ejemplo.org/v{b}");
        prop_assert_eq!(spoken_text(&input_entry, NormalizationOptions {
            threshold_repetition: threshold,
            ..NormalizationOptions::default()
        }), input_entry);
    }

    #[test]
    fn zero_initial_and_more_read_as_sequence_complete(
        numerals in "[0-9]{1,40}", more in any::<bool>(),
    ) {
        let input_entry = format!("{}0{numerals}", if more { "+" } else { "" });
        let names = ["cero", "uno", "dos", "tres", "cuatro", "cinco", "seis", "siete", "ocho", "nueve"];
        let mut anticipated = String::from(if more { "más cero" } else { "cero" });
        for numeral in numerals.bytes() {
            anticipated.push(' ');
            anticipated.push_str(names[usize::from(numeral - b'0')]);
        }
        prop_assert_eq!(spoken_text(&input_entry, NormalizationOptions::default()), anticipated);
    }

    #[test]
    fn questions_and_signs_semantic_without_reading_no_change(
        letter in prop::sample::select(vec!["λ", "ñ", "𐍈", "C", "界"]),
        sign in prop::sample::select(vec!["#", "+", "++", "!!!", "?", "..."]),
        threshold in 2_usize..=6,
    ) {
        let input_entry = format!("¿{letter}{sign}{letter}?");
        prop_assert_eq!(spoken_text(&input_entry, NormalizationOptions {
            threshold_repetition: threshold,
            ..NormalizationOptions::default()
        }), input_entry);
    }
}
