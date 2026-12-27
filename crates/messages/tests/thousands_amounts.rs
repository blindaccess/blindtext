//! Public contract of ISO amounts that group thousands with a point or a comma.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use domain::{NumberStyle, PunctuationLevel};
use messages::{NormalizationOptions, normalize};

fn spoken_text(input_entry: &str, options: NormalizationOptions<'_>) -> String {
    let mut output_result = String::new();
    normalize(input_entry, options, &mut output_result).unwrap();
    output_result
}

#[test]
fn groups_thousands_in_all_three_iso_formats() {
    for (input_entry, anticipated) in [
        (
            "ARS1.234,50",
            "mil doscientos treinta y cuatro pesos argentinos con cincuenta centavos",
        ),
        (
            "-1.234.567,89EUR",
            "menos un millón doscientos treinta y cuatro mil quinientos sesenta y siete euros con ochenta y nueve céntimos",
        ),
        (
            "USD\u{202f}+1.000,01",
            "más mil\u{202f}dólares estadounidenses con un centavo",
        ),
        (
            "USD1,234.50",
            "mil doscientos treinta y cuatro dólares estadounidenses con cincuenta centavos",
        ),
        (
            "-1,234,567.89EUR",
            "menos un millón doscientos treinta y cuatro mil quinientos sesenta y siete euros con ochenta y nueve céntimos",
        ),
        (
            "USD\u{202f}+1,000.01",
            "más mil\u{202f}dólares estadounidenses con un centavo",
        ),
        ("EUR12.001,01", "doce mil un euros con un céntimo"),
        (
            "BRL\u{a0}-1.000,00",
            "menos mil\u{a0}reales brasileños con cero centavos",
        ),
        (
            "ARS123.000.000,00",
            "ciento veintitrés millones de pesos argentinos con cero centavos",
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
fn preserves_magnitude_limit_with_grouping() {
    let options = NormalizationOptions::default();
    let greatest = "ARS-9.223.372.036.854.775.807,99";
    let anticipated = spoken_text("ARS-9223372036854775807,99", options);
    assert_eq!(spoken_text(greatest, options), anticipated);
    assert_eq!(
        spoken_text("ARS-9,223,372,036,854,775,807.99", options),
        anticipated
    );
    for overran in [
        "ARS-9.223.372.036.854.775.808,99",
        "18.446.744.073.709.551.616,00USD",
    ] {
        assert_eq!(spoken_text(overran, options), overran);
    }
}

#[test]
fn preserves_two_decimal_places_and_rejects_ambiguous_formats() {
    let options = NormalizationOptions::default();
    let decimal = "un dólar estadounidense con veintitrés centavos";
    assert_eq!(spoken_text("USD1.23", options), decimal);
    assert_eq!(spoken_text("USD1,23", options), decimal);
    for input_entry in [
        "USD1.234",
        "USD1,234",
        "USD1,234,50",
        "USD1.234.50",
        "USD1.234,5",
        "USD1.234,500",
        "USD0.234,50",
        "USD01.234,50",
        "USD1234.567,50",
        "USD1.23.456,50",
        "USD1.2345,50",
        "USD1..234,50",
        "USD1.２34,50",
        "USD1.234,５0",
        "$1.234,50",
        "1.234,50 kg",
        "1.234,50",
        "https://ejemplo.ar/1.234,50USD",
        "ana@1.234,50USD",
    ] {
        assert_eq!(spoken_text(input_entry, options), input_entry);
    }
}

#[test]
fn preserves_outer_punctuation_and_number_style() {
    let input_entry = "(EUR 1.000,01).";
    assert_eq!(
        spoken_text(input_entry, NormalizationOptions::default()),
        "(mil euros con un céntimo)."
    );
    let options = NormalizationOptions {
        score: PunctuationLevel::Several,
        ..Default::default()
    };
    assert_eq!(
        spoken_text(input_entry, options),
        "(mil euros con un céntimo) punto"
    );
    let numerals = NormalizationOptions {
        numbers: NumberStyle::Digits,
        ..Default::default()
    };
    assert_eq!(spoken_text(input_entry, numerals), input_entry);
    assert_eq!(spoken_text("1.000,01EUR", numerals), "1.000,01EUR");
}

#[test]
fn recognizes_latin_american_currencies_by_iso_code() {
    let options = NormalizationOptions::default();
    for (input_entry, anticipated) in [
        ("MXN1.01", "un peso mexicano con un centavo"),
        ("COP 2,05", "dos pesos colombianos con cinco centavos"),
        ("PEN1,01", "un sol peruano con un céntimo"),
        (
            "-2.50PEN",
            "menos dos soles peruanos con cincuenta céntimos",
        ),
        (
            "BOB\u{202f}+1.000,02",
            "más mil\u{202f}bolivianos con dos centavos",
        ),
        ("2,001.02MXN", "dos mil un pesos mexicanos con dos centavos"),
    ] {
        assert_eq!(
            spoken_text(input_entry, options),
            anticipated,
            "{input_entry}"
        );
    }
    for input_entry in [
        "MXV1,01", "COU1,01", "BOV1,01", "S/1,01", "mxn1,01", "PEN1,5",
    ] {
        assert_eq!(spoken_text(input_entry, options), input_entry);
    }
}

#[test]
fn groups_whole_chilean_pesos_with_explicit_code() {
    let options = NormalizationOptions::default();
    for (input_entry, anticipated) in [
        ("CLP1", "un peso chileno"),
        ("CLP1.234", "mil doscientos treinta y cuatro pesos chilenos"),
        ("-1,001CLP", "menos mil un pesos chilenos"),
        (
            "CLP\u{202f}+1.000.000",
            "más un millón de\u{202f}pesos chilenos",
        ),
        ("1.000 CLP", "mil pesos chilenos"),
    ] {
        assert_eq!(
            spoken_text(input_entry, options),
            anticipated,
            "{input_entry}"
        );
    }
    assert_eq!(
        spoken_text("CLP9.223.372.036.854.775.807", options),
        spoken_text("CLP9223372036854775807", options)
    );
}

#[test]
fn preserves_invalid_chilean_peso_fractions_and_groupings() {
    let options = NormalizationOptions::default();
    for input_entry in [
        "CLP1,01",
        "CLP1.00",
        "CLP1.234,00",
        "CLP1,234.567",
        "CLP12.34.567",
        "CLP0.123",
        "CLP01.234",
        "CLP9.223.372.036.854.775.808",
        "$1.234",
    ] {
        assert_eq!(spoken_text(input_entry, options), input_entry);
    }
}

#[test]
fn groups_paraguayan_guaranies_without_fraction() {
    let options = NormalizationOptions::default();
    for (input_entry, anticipated) in [
        ("PYG1", "un guaraní paraguayo"),
        ("PYG 1.000", "mil guaraníes paraguayos"),
        ("-1,001PYG", "menos mil un guaraníes paraguayos"),
        ("1.000.000 PYG", "un millón de guaraníes paraguayos"),
        ("PYG\u{202f}+2", "más dos\u{202f}guaraníes paraguayos"),
        ("₲1.000", "mil guaraníes paraguayos"),
    ] {
        assert_eq!(
            spoken_text(input_entry, options),
            anticipated,
            "{input_entry}"
        );
    }
    for input_entry in [
        "PYG1.00",
        "1.234,00 PYG",
        "PYG0.123",
        "PYG01.234",
        "PYG9.223.372.036.854.775.808",
        "₲1.000,00",
    ] {
        assert_eq!(
            spoken_text(input_entry, options),
            input_entry,
            "{input_entry}"
        );
    }
}
