//! Public contract of amounts with an ISO code at the end of the token.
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
fn exact_suffixes_support_signs_cents_and_agreement() {
    for (input_entry, anticipated) in [
        ("21USD", "veintiún dólares estadounidenses"),
        ("-1,50EUR", "menos un euro con cincuenta céntimos"),
        ("+0.00ARS", "más cero pesos argentinos con cero centavos"),
        ("2.01USD", "dos dólares estadounidenses con un centavo"),
        ("1000000EUR", "un millón de euros"),
        ("-2.01BRL", "menos dos reales brasileños con un centavo"),
        ("BRL+1,02", "más un real brasileño con dos centavos"),
        ("UYU+1,01", "más un peso uruguayo con un centésimo"),
        ("-2.02UYU", "menos dos pesos uruguayos con dos centésimos"),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            anticipated,
            "{input_entry}"
        );
    }
}

#[test]
fn suffixes_preserve_magnitude_limit() {
    let options = NormalizationOptions::default();
    let greatest = "-9223372036854775807,99EUR";
    let anticipated = spoken_text("EUR-9223372036854775807,99", options);
    assert_eq!(spoken_text(greatest, options), anticipated);
    let overran = "-9223372036854775808,99EUR";
    assert_eq!(spoken_text(overran, options), overran);
}

#[test]
fn rejects_suffixes_and_values_outside_grammar() {
    let options = NormalizationOptions::default();
    let declined_values =
        "01USD -01EUR 1,2USD 1.234EUR 1,00.00ARS 1_000USD 1USD2 1USDEUR USD1EUR 1usd 1Usd ١USD 1€A";
    assert_eq!(spoken_text(declined_values, options), declined_values);
    assert_eq!(spoken_text("1\tUSD", options), "uno\tUSD");
    let rejected_brl = "brl1 BrL1 1brl 1BrL BRL01 BRL1,2 BRL1.234 BRL1EUR R$1 $1";
    assert_eq!(spoken_text(rejected_brl, options), rejected_brl);
    let rejected_uyu = "uyu1 Uyu1 1uyu 1UyU UYU01 UYU1,2 UYU1.234 UYU1,234,50 $U1 $1";
    assert_eq!(spoken_text(rejected_uyu, options), rejected_uyu);
    assert_eq!(spoken_text("1\nUYU", options), "uno\nUYU");
    assert_eq!(
        spoken_text("1 USD 2", options),
        "uno dos dólares estadounidenses"
    );
}

#[test]
fn suffix_preserves_punctuation_and_numeric_style() {
    let input_entry = "(1.01EUR).";
    assert_eq!(
        spoken_text(input_entry, NormalizationOptions::default()),
        "(un euro con un céntimo)."
    );
    let options = NormalizationOptions {
        score: PunctuationLevel::Several,
        ..Default::default()
    };
    assert_eq!(
        spoken_text(input_entry, options),
        "(un euro con un céntimo) punto"
    );
    let numerals = NormalizationOptions {
        numbers: NumberStyle::Digits,
        ..Default::default()
    };
    assert_eq!(spoken_text(input_entry, numerals), input_entry);
}

#[test]
fn dictionaries_and_addresses_preserve_precedence() {
    let dictionary = PronunciationDictionary::new_item(&[DictionaryEntry {
        original: "21USD",
        pronunciation: "monto configurado",
    }]);
    let options = NormalizationOptions {
        dictionary_global: &dictionary,
        ..Default::default()
    };
    assert_eq!(spoken_text("(21USD)", options), "(monto configurado)");

    for (contents_value, input_entry, anticipated) in [
        (ContentKind::Mail, "ana@21USD", "ana arroba 21USD"),
        (
            ContentKind::Url,
            "ejemplo.ar/21USD",
            "ejemplo punto ar barra 21USD",
        ),
        (
            ContentKind::DirectoryPath,
            "/tmp/21USD",
            "barra tmp barra 21USD",
        ),
    ] {
        assert_eq!(
            spoken_text(input_entry, NormalizationOptions::default()),
            input_entry
        );
        let options = NormalizationOptions {
            contents_value,
            ..Default::default()
        };
        assert_eq!(spoken_text(input_entry, options), anticipated);
        assert_eq!(spoken_text("21USD", options), "21USD");
    }
}

// Exercise Spanish desktop counts and explicit currency signs together.
#[test]
fn reads_desktop_counts_and_currency_signs() {
    let options = NormalizationOptions::default();
    for (input_entry, anticipated) in [
        (
            "21 ventanas y 31 mensajes",
            "veintiuna ventanas y treinta y un mensajes",
        ),
        (
            "1.er enlace y 3.ª pestaña",
            "primer enlace y tercera pestaña",
        ),
        ("201 carpetas", "doscientas una carpetas"),
        ("1 línea, 1 resultado.", "una línea, un resultado."),
        ("1.er ventana", "1.er ventana"),
        ("21 desconocidas", "veintiuno desconocidas"),
        ("21 PÁGINAS y 1 LÍNEA", "veintiuna PÁGINAS y una LÍNEA"),
        ("21\u{202f}LÍNEAS", "veintiuna\u{202f}LÍNEAS"),
        (
            "21 botones y 31 opciones",
            "veintiún botones y treinta y una opciones",
        ),
        (
            "201 palabras y 1 carácter",
            "doscientas una palabras y un carácter",
        ),
        ("1.er BOTÓN", "primer BOTÓN"),
        ("1 acción y 21 contactos", "una acción y veintiún contactos"),
        ("€1,50", "un euro con cincuenta céntimos"),
        ("2 €", "dos euros"),
        ("US$1", "un dólar estadounidense"),
        ("21US$", "veintiún dólares estadounidenses"),
        ("US$ 2,01", "dos dólares estadounidenses con un centavo"),
        ("₲1", "un guaraní paraguayo"),
        ("21₲", "veintiún guaraníes paraguayos"),
        ("₲\u{a0}1.000", "mil\u{a0}guaraníes paraguayos"),
        ("-2 ₲", "menos dos guaraníes paraguayos"),
        ("₲1,50", "₲1,50"),
        ("$1 €1,2 2US$A", "$1 €1,2 2US$A"),
    ] {
        assert_eq!(
            spoken_text(input_entry, options),
            anticipated,
            "{input_entry}"
        );
    }
}

// Keep agreement within the line and retain tabs between a count and noun.
#[test]
fn number_agreement_stops_at_line_breaks() {
    let options = NormalizationOptions::default();
    for (input_entry, anticipated) in [
        ("21\tventanas", "veintiuna\tventanas"),
        ("21\nventanas", "veintiuno\nventanas"),
        ("1º\u{2028}botón", "primero\u{2028}botón"),
        ("1.er\r\nbotón", "1.er\r\nbotón"),
    ] {
        assert_eq!(
            spoken_text(input_entry, options),
            anticipated,
            "{input_entry}"
        );
    }
}

// Exercise the battery unit through the ordinary Spanish text route.
#[test]
fn reads_spaced_battery_energy() {
    assert_eq!(
        spoken_text("Batería: 51,2 Wh", NormalizationOptions::default()),
        "Batería: cincuenta y uno coma dos vatios hora",
    );
}
