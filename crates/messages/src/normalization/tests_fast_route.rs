//! Tests of the fast path: equivalence with the full one, and texts that disable it (f11.032).

use domain::{NumberStyle, PunctuationLevel};

use super::route_fast::is_text_simple;
use super::{
    DictionaryEntry, NormalizationOptions, PronunciationDictionary, normalize, normalize_text,
};

/// Words with accents, ñ, ü, initial capitals, two uppercase letters, repeated runs, and letters
/// that the full path treats differently (the alphabetic emoji and the mathematical one).
const WORDS: [&str; 16] = [
    "árbol",
    "niño",
    "pingüino",
    "mañana",
    "señal",
    "canción",
    "Educación",
    "Ñandú",
    "Über",
    "Guía",
    "Hélice",
    "XML",
    "aB",
    "ñññ",
    "🅰",
    "𝐀rbol",
];

/// Separators the real text carries: spaces, tab, NBSP and NNBSP, alone and combined.
const SPACES: [&str; 6] = [" ", "  ", "\t", "\u{00A0}", "\u{202F}", " \t"];

/// Extremes of the text, even empty ones.
const ENDPOINTS: [&str; 7] = ["", " ", "  ", "\t", "\u{00A0}", "\u{202F}", "   "];

/// Deterministic generator with no dependencies; cryptographic quality is not needed.
struct Chance(u64);

impl Chance {
    fn following(&mut self, greatest: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap_or(0) % greatest
    }
}

fn all_the_options() -> Vec<NormalizationOptions<'static>> {
    let mut all_items = Vec::new();
    for separate_identifiers in [false, true] {
        for threshold_repetition in [0, 2, 3] {
            for score in [
                PunctuationLevel::NothingSelected,
                PunctuationLevel::Several,
                PunctuationLevel::TheMajority,
                PunctuationLevel::Everyone,
            ] {
                for numbers in [NumberStyle::Words, NumberStyle::Digits] {
                    all_items.push(NormalizationOptions {
                        numbers,
                        score,
                        separate_identifiers,
                        threshold_repetition,
                        ..NormalizationOptions::default()
                    });
                }
            }
        }
    }
    all_items
}

/// Deterministic corpus: empty, only spaces, and about six hundred texts built from words and
/// separators with a fixed random seed.
fn corpus() -> Vec<String> {
    let mut texts = vec![
        String::new(),
        " ".to_owned(),
        "  ".to_owned(),
        "\t".to_owned(),
        "\u{00A0}".to_owned(),
        "\u{202F}".to_owned(),
        "\t \u{00A0}".to_owned(),
    ];
    let mut randomness = Chance(20_261_117);
    for _ in 0..600 {
        let mut spoken_text = String::new();
        spoken_text.push_str(ENDPOINTS[randomness.following(ENDPOINTS.len())]);
        for _ in 0..randomness.following(7) {
            spoken_text.push_str(WORDS[randomness.following(WORDS.len())]);
            spoken_text.push_str(SPACES[randomness.following(SPACES.len())]);
        }
        spoken_text.push_str(ENDPOINTS[randomness.following(ENDPOINTS.len())]);
        texts.push(spoken_text);
    }
    texts
}

fn text_with(input_entry: &str, options: NormalizationOptions<'_>) -> String {
    let mut outcome = String::new();
    normalize(input_entry, options, &mut outcome).unwrap();
    outcome
}

#[test]
fn fast_path_matches_full_path_across_entire_corpus() {
    let options = all_the_options();
    let mut simple = 0_usize;
    let mut complete_items = 0_usize;
    for input_entry in corpus() {
        for selection_option in &options {
            let mut complete_item = String::new();
            normalize_text(&input_entry, *selection_option, &mut complete_item).unwrap();
            if is_text_simple(&input_entry, selection_option) {
                assert_eq!(
                    input_entry, complete_item,
                    "texto {input_entry:?} con {selection_option:?}"
                );
                let mut publicly_available = String::new();
                normalize(&input_entry, *selection_option, &mut publicly_available).unwrap();
                assert_eq!(
                    publicly_available, complete_item,
                    "público {input_entry:?} con {selection_option:?}"
                );
                simple += 1;
            } else {
                complete_items += 1;
            }
        }
    }
    assert!(simple > 2_000, "solo {simple} textos por la vía rápida");
    assert!(
        complete_items > 1_000,
        "solo {complete_items} textos por la vía completa"
    );
}

#[test]
fn items_unsupported_by_fast_path_use_full_path() {
    let per_default = NormalizationOptions::default();
    for (input_entry, anticipated) in [
        ("árbol 2", "árbol dos"),
        ("2ª", "segunda"),
        ("árbol 🦀", "árbol cangrejo"),
        // Alphabetic enclosed letter: the full path names it as an emoji.
        ("🅰", "grupo sanguíneo A"),
    ] {
        assert!(
            !is_text_simple(input_entry, &per_default),
            "{input_entry:?}"
        );
        assert_eq!(
            text_with(input_entry, per_default),
            anticipated,
            "{input_entry:?}"
        );
    }
    let with_score = NormalizationOptions {
        score: PunctuationLevel::Several,
        ..per_default
    };
    for (input_entry, anticipated) in [("árbol.", "árbol punto"), ("árbol,", "árbol coma")] {
        assert!(!is_text_simple(input_entry, &with_score), "{input_entry:?}");
        assert_eq!(
            text_with(input_entry, with_score),
            anticipated,
            "{input_entry:?}"
        );
    }
    let with_all = NormalizationOptions {
        score: PunctuationLevel::Everyone,
        ..per_default
    };
    assert!(!is_text_simple("árbol +", &with_all));
    assert_eq!(text_with("árbol +", with_all), "árbol más");
    // a letter that is also a symbol has the same name with and without other signs
    assert_eq!(text_with("valor µ", with_all), "valor símbolo de micro");
    assert_eq!(
        text_with("valor µ.", with_all),
        "valor símbolo de micro punto"
    );
    assert!(is_text_simple("valor µ", &per_default));
}

#[test]
fn nonempty_dictionary_disables_fast_path() {
    let entries = [DictionaryEntry {
        original: "árbol",
        pronunciation: "otro",
    }];
    let dictionary = PronunciationDictionary::new_item(&entries);
    for options in [
        NormalizationOptions {
            dictionary_global: &dictionary,
            ..NormalizationOptions::default()
        },
        NormalizationOptions {
            dictionary_application: &dictionary,
            ..NormalizationOptions::default()
        },
    ] {
        assert!(!is_text_simple("el árbol", &options));
        assert_eq!(text_with("el árbol", options), "el otro");
    }
}

#[test]
fn separation_and_repetition_narrow_detection() {
    let with_separation = NormalizationOptions {
        separate_identifiers: true,
        ..NormalizationOptions::default()
    };
    assert!(is_text_simple("Guardar como botón", &with_separation));
    assert!(!is_text_simple("guardaR", &with_separation));
    assert!(is_text_simple("guardaR", &NormalizationOptions::default()));

    let with_threshold = NormalizationOptions {
        threshold_repetition: 3,
        ..NormalizationOptions::default()
    };
    assert!(is_text_simple("ññ", &with_threshold));
    assert!(!is_text_simple("ñññ", &with_threshold));
    assert!(is_text_simple("ñññ", &NormalizationOptions::default()));
    assert_eq!(text_with("ñññ", NormalizationOptions::default()), "ñññ");
    assert_eq!(text_with("ñññ", with_threshold), "ñ repetido tres veces");

    let as_url = NormalizationOptions {
        contents_value: super::ContentKind::Url,
        ..NormalizationOptions::default()
    };
    assert!(!is_text_simple("árbol", &as_url));
}
