//! Read explicit currencies without guessing the meaning of a bare dollar sign.

use std::fmt::{self, Write};

use crate::numbers::{Sign, write_amount_masculine};

const MAGNITUDE_MAXIMUM: u64 = i64::MAX as u64;
// Both explicit signs have the same UTF-8 width as an ISO currency code.
const EURO_SIGN: &[u8] = "€".as_bytes();
const GUARANI_SIGN: &[u8] = "₲".as_bytes();

#[derive(Clone, Copy)]
enum Coin {
    Weight(CountryOfWeight),
    DollarUs,
    Euro,
    RealBrazilian,
    ParaguayanGuarani,
    SolPeruvian,
    Boliviano,
}

#[derive(Clone, Copy)]
enum CountryOfWeight {
    Argentino,
    Uruguayan,
    Mexican,
    Colombian,
    Chilean,
}

#[derive(Clone, Copy)]
enum Cents {
    Missing,
    Available(u8),
}

struct MonetaryAmount {
    coin: Coin,
    units: u64,
    cents: Cents,
    sign: Sign,
}

/// Write a recognized currency and amount together.
pub(crate) fn write_amount(token: &str, destination: &mut impl Write) -> Option<fmt::Result> {
    let monetary_amount = analyze_amount(token.as_bytes())?;
    Some(write_amount_analyzed(&monetary_amount, " ", destination))
}

pub(crate) fn is_initial_coin(byte: u8) -> bool {
    matches!(byte, b'A' | b'U' | b'E' | b'B' | b'M' | b'C' | b'P')
}

// Find the currency and let the amount parser validate its adjacent quantity.
fn analyze_amount(bytes: &[u8]) -> Option<MonetaryAmount> {
    let (source_code, quantity) = if is_initial_coin(*bytes.first()?)
        || bytes.starts_with(EURO_SIGN)
        || bytes.starts_with(GUARANI_SIGN)
    {
        bytes.split_first_chunk::<3>()?
    } else {
        let (quantity, source_code) = bytes.split_last_chunk::<3>()?;
        (source_code, quantity)
    };
    analyze_parts(analyze_coin(source_code)?, quantity)
}

fn analyze_coin(bytes: &[u8]) -> Option<Coin> {
    match bytes {
        b"ARS" => Some(Coin::Weight(CountryOfWeight::Argentino)),
        b"UYU" => Some(Coin::Weight(CountryOfWeight::Uruguayan)),
        b"USD" | b"US$" => Some(Coin::DollarUs),
        b"EUR" | EURO_SIGN => Some(Coin::Euro),
        b"BRL" => Some(Coin::RealBrazilian),
        b"PYG" | GUARANI_SIGN => Some(Coin::ParaguayanGuarani),
        b"MXN" => Some(Coin::Weight(CountryOfWeight::Mexican)),
        _ => analyze_coin_andean(bytes),
    }
}

fn analyze_coin_andean(bytes: &[u8]) -> Option<Coin> {
    match bytes {
        b"COP" => Some(Coin::Weight(CountryOfWeight::Colombian)),
        b"CLP" => Some(Coin::Weight(CountryOfWeight::Chilean)),
        b"PEN" => Some(Coin::SolPeruvian),
        b"BOB" => Some(Coin::Boliviano),
        _ => None,
    }
}

/// Recognized amount with its borrowed separator, without intermediate strings.
pub(crate) struct AmountSpacing<'a> {
    monetary_amount: MonetaryAmount,
    separator: &'a str,
}

impl AmountSpacing<'_> {
    pub(crate) fn author(&self, destination: &mut impl Write) -> fmt::Result {
        write_amount_analyzed(&self.monetary_amount, self.separator, destination)
    }
}

pub(crate) fn amount_spacing<'a>(
    coin: &str,
    separator: &'a str,
    quantity: &str,
) -> Option<AmountSpacing<'a>> {
    let source_code = analyze_coin(coin.as_bytes())?;
    if !crate::units::is_separator_nominal(separator) {
        return None;
    }
    Some(AmountSpacing {
        monetary_amount: analyze_parts(source_code, quantity.as_bytes())?,
        separator,
    })
}

fn analyze_parts(coin: Coin, bytes: &[u8]) -> Option<MonetaryAmount> {
    let (sign, bytes) = Sign::split_sign(bytes);
    let (units, item_index) = analyze_units(bytes)?;
    let remainder = &bytes[item_index..];
    let (units, cents) = if matches!(
        coin,
        Coin::Weight(CountryOfWeight::Chilean) | Coin::ParaguayanGuarani
    ) {
        (analyze_integer_groupable(units, remainder)?, Cents::Missing)
    } else {
        match analyze_cents(remainder) {
            Some(cents) => (units, cents),
            None => analyze_thousands(units, remainder)?,
        }
    };

    Some(MonetaryAmount {
        coin,
        units,
        cents,
        sign,
    })
}

fn analyze_units(bytes: &[u8]) -> Option<(u64, usize)> {
    let mut item_index = 0;
    let mut units = 0_u64;
    while item_index < bytes.len() && bytes[item_index].is_ascii_digit() {
        let input_value = bytes[item_index] - b'0';
        units = units.checked_mul(10)?.checked_add(u64::from(input_value))?;
        item_index += 1;
    }
    if item_index == 0 || units > MAGNITUDE_MAXIMUM {
        return None;
    }
    if item_index > 1 && bytes[0] == b'0' {
        return None;
    }
    Some((units, item_index))
}

fn analyze_integer_groupable(units: u64, remainder: &[u8]) -> Option<u64> {
    match remainder.first() {
        None => Some(units),
        Some(&separator @ (b'.' | b',')) => analyze_groups(units, remainder, separator),
        _ => None,
    }
}

fn analyze_thousands(units: u64, remainder: &[u8]) -> Option<(u64, Cents)> {
    let (thousands, decimals) = remainder.split_last_chunk::<3>()?;
    let separator = match decimals[0] {
        b',' => b'.',
        b'.' => b',',
        _ => return None,
    };
    let cents = analyze_cents(decimals)?;
    let units = analyze_groups(units, thousands, separator)?;
    Some((units, cents))
}

fn analyze_groups(mut units: u64, remainder: &[u8], separator: u8) -> Option<u64> {
    if !(1..=999).contains(&units) {
        return None;
    }
    let (groups, extra_data) = remainder.as_chunks::<4>();
    if groups.is_empty() || !extra_data.is_empty() {
        return None;
    }
    for object_group in groups {
        units = accumulate_group(units, *object_group, separator)?;
    }
    (units <= MAGNITUDE_MAXIMUM).then_some(units)
}

fn accumulate_group(units: u64, object_group: [u8; 4], separator: u8) -> Option<u64> {
    let [mark, hundred, ten, unit] = object_group;
    if mark != separator {
        return None;
    }
    let input_value = u64::from(numeral(hundred)?) * 100
        + u64::from(numeral(ten)?) * 10
        + u64::from(numeral(unit)?);
    units.checked_mul(1_000)?.checked_add(input_value)
}

fn analyze_cents(bytes: &[u8]) -> Option<Cents> {
    if bytes.is_empty() {
        return Some(Cents::Missing);
    }
    if bytes.len() != 3 || !matches!(bytes[0], b'.' | b',') {
        return None;
    }
    Some(Cents::Available(
        numeral(bytes[1])? * 10 + numeral(bytes[2])?,
    ))
}

fn numeral(byte: u8) -> Option<u8> {
    byte.is_ascii_digit().then(|| byte - b'0')
}

fn write_amount_analyzed(
    monetary_amount: &MonetaryAmount,
    separator: &str,
    destination: &mut impl Write,
) -> fmt::Result {
    monetary_amount.sign.write_sign(destination)?;
    write_amount_masculine(monetary_amount.units, destination)?;
    let (singular, plural) = name_coin(monetary_amount.coin);
    destination.write_str(separator)?;
    destination.write_str(if monetary_amount.units == 1 {
        singular
    } else {
        plural
    })?;

    match monetary_amount.cents {
        Cents::Available(cents) => write_cents(monetary_amount.coin, cents, destination),
        Cents::Missing => Ok(()),
    }
}

/// Writes the cents that go after the whole amount.
fn write_cents(coin: Coin, cents: u8, destination: &mut impl Write) -> fmt::Result {
    destination.write_str(" con ")?;
    write_amount_masculine(u64::from(cents), destination)?;
    destination.write_char(' ')?;
    destination.write_str(name_fraction(coin, cents))
}

fn name_coin(coin: Coin) -> (&'static str, &'static str) {
    match coin {
        Coin::Weight(country) => name_weight(country),
        Coin::DollarUs => ("dólar estadounidense", "dólares estadounidenses"),
        Coin::Euro => ("euro", "euros"),
        Coin::RealBrazilian => ("real brasileño", "reales brasileños"),
        Coin::ParaguayanGuarani => ("guaraní paraguayo", "guaraníes paraguayos"),
        Coin::SolPeruvian => ("sol peruano", "soles peruanos"),
        Coin::Boliviano => ("boliviano", "bolivianos"),
    }
}

fn name_weight(country: CountryOfWeight) -> (&'static str, &'static str) {
    match country {
        CountryOfWeight::Argentino => ("peso argentino", "pesos argentinos"),
        CountryOfWeight::Uruguayan => ("peso uruguayo", "pesos uruguayos"),
        CountryOfWeight::Mexican => ("peso mexicano", "pesos mexicanos"),
        CountryOfWeight::Colombian => ("peso colombiano", "pesos colombianos"),
        CountryOfWeight::Chilean => ("peso chileno", "pesos chilenos"),
    }
}

fn name_fraction(coin: Coin, cents: u8) -> &'static str {
    match (coin, cents) {
        (Coin::Euro | Coin::SolPeruvian, 1) => "céntimo",
        (Coin::Euro | Coin::SolPeruvian, _) => "céntimos",
        (Coin::Weight(CountryOfWeight::Uruguayan), 1) => "centésimo",
        (Coin::Weight(CountryOfWeight::Uruguayan), _) => "centésimos",
        (_, 1) => "centavo",
        (_, _) => "centavos",
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::{analyze_amount, write_amount};
    use std::fmt::{self, Write};

    fn spoken_text(token: &str) -> Option<String> {
        let mut output_result = String::new();
        write_amount(token, &mut output_result)?.ok()?;
        Some(output_result)
    }

    #[test]
    fn formats_singular_plural_and_masculine_apocope() {
        assert_eq!(spoken_text("ARS1").as_deref(), Some("un peso argentino"));
        assert_eq!(
            spoken_text("ARS21").as_deref(),
            Some("veintiún pesos argentinos")
        );
        assert_eq!(
            spoken_text("ARS101").as_deref(),
            Some("ciento un pesos argentinos")
        );
        assert_eq!(
            spoken_text("USD2").as_deref(),
            Some("dos dólares estadounidenses")
        );
        assert_eq!(spoken_text("EUR1").as_deref(), Some("un euro"));
        assert_eq!(spoken_text("EUR2").as_deref(), Some("dos euros"));
        assert_eq!(spoken_text("BRL1").as_deref(), Some("un real brasileño"));
        assert_eq!(
            spoken_text("BRL2").as_deref(),
            Some("dos reales brasileños")
        );
    }

    #[test]
    fn formats_millions_hundreds_of_millions_and_maximum_amounts() {
        assert_eq!(
            spoken_text("ARS1000000").as_deref(),
            Some("un millón de pesos argentinos")
        );
        assert_eq!(
            spoken_text("EUR2000000").as_deref(),
            Some("dos millones de euros")
        );
        assert_eq!(
            spoken_text("USD9223372036854775807").as_deref(),
            Some(
                "nueve trillones doscientos veintitrés mil trescientos setenta y dos billones treinta y seis mil ochocientos cincuenta y cuatro millones setecientos setenta y cinco mil ochocientos siete dólares estadounidenses"
            )
        );
    }

    #[test]
    fn preserves_explicit_signs_and_cents_including_zero() {
        assert_eq!(
            spoken_text("ARS+0").as_deref(),
            Some("más cero pesos argentinos")
        );
        assert_eq!(
            spoken_text("USD-0.00").as_deref(),
            Some("menos cero dólares estadounidenses con cero centavos")
        );
        assert_eq!(
            spoken_text("EUR1,01").as_deref(),
            Some("un euro con un céntimo")
        );
        assert_eq!(
            spoken_text("ARS21.50").as_deref(),
            Some("veintiún pesos argentinos con cincuenta centavos")
        );
        assert_eq!(
            spoken_text("ARS1,00").as_deref(),
            Some("un peso argentino con cero centavos")
        );
    }

    #[test]
    fn rejects_noncanonical_or_ambiguous_forms_without_writing() {
        for token in [
            "ars1",
            "USD01",
            "EUR00",
            "ARS+01",
            "ARS-01",
            "ARS1,2",
            "ARS1.234",
            "USD1,234",
            "USD1,234,50",
            "USD1.234.50",
            "USD1,234.567,89",
            "USD12,34.50",
            "USD0,234.50",
            "ARS1,00.00",
            "ARS1 000",
            "ARS1e3",
            "ARS",
            "USD+",
            "EUR-",
            "ARS1x",
            "ARS1,!0",
            "ARS1,0!",
            "$1",
            "1usd",
            "ARS9223372036854775808",
        ] {
            let mut output_result = String::from("antes:");
            assert_eq!(
                write_amount(token, &mut output_result),
                None,
                "token: {token}"
            );
            assert_eq!(output_result, "antes:", "token: {token}");
        }
    }

    #[test]
    fn cents_accept_only_ascii_digit_pairs() {
        for ten in u8::MIN..=u8::MAX {
            for unit in u8::MIN..=u8::MAX {
                let token = [b'U', b'S', b'D', b'1', b',', ten, unit];
                assert_eq!(
                    analyze_amount(&token).is_some(),
                    ten.is_ascii_digit() && unit.is_ascii_digit(),
                    "centavos: {ten:?} {unit:?}"
                );
            }
        }
    }

    #[test]
    fn propagates_writer_error() {
        struct WriterFailed;
        impl Write for WriterFailed {
            fn write_str(&mut self, _: &str) -> fmt::Result {
                Err(fmt::Error)
            }
        }

        assert_eq!(
            write_amount("USD1", &mut WriterFailed),
            Some(Err(fmt::Error))
        );
    }
}
