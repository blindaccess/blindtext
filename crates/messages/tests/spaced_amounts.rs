//! Public contract of amounts with an ISO code separated from the quantity.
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
fn three_exact_codes_preserve_agreement_and_cents() {
    for (input_entry, anticipated) in [
        ("ARS 1", "un peso argentino"),
        ("ARS 2", "dos pesos argentinos"),
        ("USD 1", "un dólar estadounidense"),
        ("USD 21", "veintiún dólares estadounidenses"),
        ("EUR 1", "un euro"),
        ("EUR 2", "dos euros"),
        ("ARS 101", "ciento un pesos argentinos"),
        ("ARS +0", "más cero pesos argentinos"),
        (
            "USD -0.00",
            "menos cero dólares estadounidenses con cero centavos",
        ),
        ("ARS +21,01", "más veintiún pesos argentinos con un centavo"),
        (
            "USD -1.50",
            "menos un dólar estadounidense con cincuenta centavos",
        ),
        ("EUR 1,01", "un euro con un céntimo"),
        ("EUR 2.21", "dos euros con veintiún céntimos"),
        ("EUR 0,00", "cero euros con cero céntimos"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated,
            "{input_entry}"
        );
    }
}

#[test]
fn preserves_allowed_separator_between_amount_and_currency() {
    for (input_entry, anticipated) in [
        (
            "USD\u{202f}21,50",
            "veintiún\u{202f}dólares estadounidenses con cincuenta centavos",
        ),
        ("ARS\u{a0}1", "un\u{a0}peso argentino"),
        ("EUR  2", "dos  euros"),
        (
            "ARS \u{a0}\u{202f}21",
            "veintiún \u{a0}\u{202f}pesos argentinos",
        ),
        ("EUR\u{202f}1000000", "un millón de\u{202f}euros"),
        (
            "ARS 1000000,00",
            "un millón de pesos argentinos con cero centavos",
        ),
        (
            "USD\u{a0}-2000000.01",
            "menos dos millones de\u{a0}dólares estadounidenses con un centavo",
        ),
        (" \tEUR 1\n", " \tun euro\n"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated,
            "{input_entry}"
        );
    }
}

#[test]
fn maximum_magnitude_accepts_sign_and_cents_without_overflow() {
    let quantity = "nueve trillones doscientos veintitrés mil trescientos setenta y dos billones treinta y seis mil ochocientos cincuenta y cuatro millones setecientos setenta y cinco mil ochocientos siete";
    for (input_entry, anticipated) in [
        (
            "USD 9223372036854775807",
            format!("{quantity} dólares estadounidenses"),
        ),
        (
            "EUR -9223372036854775807,99",
            format!("menos {quantity} euros con noventa y nueve céntimos"),
        ),
        (
            "ARS +9223372036854775807.00",
            format!("más {quantity} pesos argentinos con cero centavos"),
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
fn external_punctuation_wraps_pair_without_changing_cents() {
    for (tier, anticipated) in [
        (
            PunctuationLevel::NothingSelected,
            "(un dólar estadounidense con cero centavos).",
        ),
        (
            PunctuationLevel::Several,
            "(un dólar estadounidense con cero centavos) punto",
        ),
        (
            PunctuationLevel::TheMajority,
            "paréntesis de apertura un dólar estadounidense con cero centavos paréntesis de cierre punto",
        ),
        (
            PunctuationLevel::Everyone,
            "paréntesis de apertura un dólar estadounidense con cero centavos paréntesis de cierre punto",
        ),
    ] {
        let options = NormalizationOptions {
            score: tier,
            ..Default::default()
        };
        assert_eq!(spoken_text("(USD 1,00).", options), anticipated);
    }
    assert_eq!(
        spoken_text("USD 1,", NormalizationOptions::default()),
        "un dólar estadounidense,"
    );
    assert_eq!(
        spoken_text("EUR 1.", NormalizationOptions::default()),
        "un euro."
    );
}

#[test]
fn rejections_preserve_each_token_normalization() {
    for (input_entry, anticipated) in [
        ("ARS 01", "ARS cero uno"),
        ("USD -01", "USD menos cero uno"),
        ("EUR +01", "EUR más cero uno"),
        ("usd 1", "usd uno"),
        ("Eur 2", "Eur dos"),
        ("USDX 1", "USDX uno"),
        ("1 usd", "uno usd"),
        ("1, USD", "uno, USD"),
        ("$ 1", "$ uno"),
        ("USD\t1", "USD\tuno"),
        ("USD\n1", "USD\nuno"),
        ("USD\u{2009}1", "USD\u{2009}uno"),
        ("USD \t 1", "USD \t uno"),
        ("USD - 1", "USD - uno"),
        ("USD, 1", "USD, uno"),
        ("USD (1)", "USD (uno)"),
        ("USD １", "USD １"),
        ("EUR ١", "EUR ١"),
        ("ARS 1,5", "ARS 1,5"),
        ("USD 1,234", "USD 1,234"),
        ("EUR 1.2", "EUR 1.2"),
        ("USD 1..50", "USD 1..50"),
        ("ARS 1.000", "ARS 1.000"),
        ("USD 1,00.00", "USD 1,00.00"),
        ("EUR 9223372036854775808", "EUR 9223372036854775808"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated,
            "{input_entry}"
        );
    }
}

#[test]
fn dictionary_on_whole_token_or_stem_prevents_grouping() {
    for (original, pronunciation, anticipated) in [
        ("(USD", "código", "código uno)."),
        ("USD", "código", "(código uno)."),
        ("1).", "monto", "(USD monto"),
        ("1", "EUR 2", "(USD EUR 2)."),
        ("(USD", "", " uno)."),
        ("USD", "", "( uno)."),
        ("1).", "", "(USD "),
        ("1", "", "(USD )."),
    ] {
        let dictionary = PronunciationDictionary::new_item(&[DictionaryEntry {
            original,
            pronunciation,
        }]);
        for application_layer in [false, true] {
            let mut options = NormalizationOptions::default();
            if application_layer {
                options.dictionary_application = &dictionary;
            } else {
                options.dictionary_global = &dictionary;
            }
            assert_eq!(
                spoken_text("(USD 1).", options),
                anticipated,
                "{original}, aplicación={application_layer}"
            );
        }
    }
}

#[test]
fn explicit_digits_and_addresses_do_not_group_amounts() {
    let numerals = NormalizationOptions {
        numbers: NumberStyle::Digits,
        ..Default::default()
    };
    assert_eq!(
        spoken_text("USD 21 EUR 1,50", numerals),
        "USD dos uno EUR 1,50"
    );
    for contents_value in [
        ContentKind::DirectoryPath,
        ContentKind::Mail,
        ContentKind::Url,
    ] {
        let options = NormalizationOptions {
            contents_value,
            ..Default::default()
        };
        assert_eq!(spoken_text("USD 21 EUR 1", options), "USD 21 EUR 1");
    }
}

#[test]
fn cursor_advance_preserves_adjacent_tokens_and_units() {
    for (input_entry, anticipated) in [
        (
            "inicio USD 1 fin EUR 2",
            "inicio un dólar estadounidense fin dos euros",
        ),
        (
            "ARS 1 USD 2 EUR 3",
            "un peso argentino dos dólares estadounidenses tres euros",
        ),
        (
            "1 kg USD 21 2m EUR 1,01 fin",
            "un kilogramo veintiún dólares estadounidenses dos metros un euro con un céntimo fin",
        ),
        ("USD ARS 1 2 kg", "USD un peso argentino dos kilogramos"),
        ("USD 01 EUR 2", "USD cero uno dos euros"),
        ("USD 1,5 EUR 2", "USD 1,5 dos euros"),
        ("USD1 2 EUR 3", "un dólar estadounidense dos tres euros"),
        ("USD", "USD"),
        ("USD ", "USD "),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated,
            "{input_entry}"
        );
    }
}

#[test]
fn recognizes_final_code_and_preserves_prefix_precedence() {
    let options = NormalizationOptions::default();
    for (input_entry, anticipated) in [
        ("1 USD", "un dólar estadounidense"),
        (
            "pagué (1.234,50 USD).",
            "pagué (mil doscientos treinta y cuatro dólares estadounidenses con cincuenta centavos).",
        ),
        (
            "-1,234.50\u{202f}MXN",
            "menos mil doscientos treinta y cuatro\u{202f}pesos mexicanos con cincuenta centavos",
        ),
        ("2 USD 3", "dos tres dólares estadounidenses"),
        ("2 USD. 3", "dos dólares estadounidenses. tres"),
        ("2 USD -01", "dos dólares estadounidenses menos cero uno"),
        ("2 kg 1 PEN", "dos kilogramos un sol peruano"),
        ("2.00 BOB\t3", "dos bolivianos con cero centavos\ttres"),
    ] {
        assert_eq!(
            spoken_text(input_entry, options),
            anticipated,
            "{input_entry}"
        );
    }
}

// A number with its own pronunciation takes no currency, so the one before keeps it.
#[test]
fn a_number_of_the_dictionary_leaves_the_currency_to_the_one_before() {
    let dictionary = PronunciationDictionary::new_item(&[DictionaryEntry {
        original: "3",
        pronunciation: "tres especial",
    }]);
    let base = NormalizationOptions::default();
    for options in [
        NormalizationOptions {
            dictionary_global: &dictionary,
            ..base
        },
        NormalizationOptions {
            dictionary_application: &dictionary,
            ..base
        },
    ] {
        for (text, expected) in [
            ("2 USD 3", "dos dólares estadounidenses tres especial"),
            ("2 USD 3.", "dos dólares estadounidenses tres especial."),
            ("2 USD 4", "dos cuatro dólares estadounidenses"),
        ] {
            assert_eq!(spoken_text(text, options), expected, "{text}");
        }
    }
}
