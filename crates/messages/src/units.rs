//! Quantities with explicit unit symbols, joined or spaced.

use std::fmt::{self, Write};

use crate::numbers::{Sign, write_amount_feminine, write_amount_masculine, write_cardinal};

enum GenderUnit {
    Masculine,
    Feminine,
    Invariant,
}

struct Unit {
    singular: &'static str,
    plural: &'static str,
    gender: GenderUnit,
}

impl Unit {
    fn masculine_form(singular: &'static str, plural: &'static str) -> Self {
        Self {
            singular,
            plural,
            gender: GenderUnit::Masculine,
        }
    }

    fn woman(singular: &'static str, plural: &'static str) -> Self {
        Self {
            singular,
            plural,
            gender: GenderUnit::Feminine,
        }
    }

    // Use the same expression after every cardinal form.
    fn invariant(expression: &'static str) -> Self {
        Self {
            singular: expression,
            plural: expression,
            gender: GenderUnit::Invariant,
        }
    }
}

struct Quantity<'a> {
    sign: Sign,
    magnitude: u64,
    unit: Unit,
    fraction: Option<&'a str>,
}

/// Recognizes the complete core before writing; does not reserve memory.
pub(crate) fn write_unit(token: &str, destination: &mut impl Write) -> Option<fmt::Result> {
    let quantity = analyze(token)?;
    Some(write_quantity(&quantity, " ", destination))
}

/// Pair validated before writing its external signs or its result.
pub(crate) struct UnitSpaced<'a> {
    quantity: Quantity<'a>,
    separator: &'a str,
}

impl UnitSpaced<'_> {
    pub(crate) fn author(&self, destination: &mut impl Write) -> fmt::Result {
        write_quantity(&self.quantity, self.separator, destination)
    }
}

pub(crate) fn unit_spaced<'a>(
    quantity: &'a str,
    separator: &'a str,
    symbol: &str,
) -> Option<UnitSpaced<'a>> {
    if !is_separator_nominal(separator) {
        return None;
    }
    Some(UnitSpaced {
        quantity: analyze_parts(quantity, symbol)?,
        separator,
    })
}

pub(crate) fn is_separator_nominal(separator: &str) -> bool {
    !separator.is_empty()
        && separator
            .chars()
            .all(|character| matches!(character, ' ' | '\u{a0}' | '\u{202f}'))
}

fn analyze(token: &str) -> Option<Quantity<'_>> {
    let (_, without_sign) = Sign::split_sign(token.as_bytes());
    let sequence_length = without_sign
        .iter()
        .take_while(|byte| byte.is_ascii_digit() || **byte == b',')
        .count();
    let item_index = token.len() - without_sign.len() + sequence_length;
    analyze_parts(&token[..item_index], &token[item_index..])
}

fn analyze_parts<'a>(quantity: &'a str, symbol: &str) -> Option<Quantity<'a>> {
    if quantity.is_empty() {
        return None;
    }
    let unit = name_unit(symbol)?;
    // The sign parser only consumes complete UTF-8 characters.
    let (sign, magnitude_bytes) = Sign::split_sign(quantity.as_bytes());
    let numerals = &quantity[quantity.len() - magnitude_bytes.len()..];
    let (numerals, fraction) = separate_fraction(numerals)?;
    if fraction.is_none() && names_a_place(symbol) {
        return None;
    }
    let magnitude = analyze_magnitude(numerals)?;
    Some(Quantity {
        sign,
        magnitude,
        unit,
        fraction,
    })
}

// After a whole number these letters name a flat, a seat or a class more often than a unit.
fn names_a_place(symbol: &str) -> bool {
    matches!(symbol, "A" | "B" | "J")
}

fn analyze_magnitude(numerals: &str) -> Option<u64> {
    if numerals.is_empty()
        || (numerals.len() > 1 && numerals.starts_with('0'))
        || !numerals.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let magnitude = numerals.parse::<u64>().ok()?;
    i64::try_from(magnitude).is_ok().then_some(magnitude)
}

fn separate_fraction(numerals: &str) -> Option<(&str, Option<&str>)> {
    match numerals.split_once(',') {
        Some((integer, fraction))
            if !fraction.is_empty() && fraction.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            Some((integer, Some(fraction)))
        }
        Some(_) => None,
        None => Some((numerals, None)),
    }
}

fn name_unit(symbol: &str) -> Option<Unit> {
    let (singular, plural) = match symbol {
        "kg" => ("kilogramo", "kilogramos"),
        "g" => ("gramo", "gramos"),
        "km" => ("kilómetro", "kilómetros"),
        "m" => ("metro", "metros"),
        "cm" => ("centímetro", "centímetros"),
        "mm" => ("milímetro", "milímetros"),
        "°C" => ("grado Celsius", "grados Celsius"),
        "°F" => ("grado Fahrenheit", "grados Fahrenheit"),
        _ => return name_unit_composite(symbol).or_else(|| name_unit_additional(symbol)),
    };
    Some(Unit::masculine_form(singular, plural))
}

// Select feminine, invariant and other common units by their exact symbols.
fn name_unit_additional(symbol: &str) -> Option<Unit> {
    Some(match symbol {
        "%" => Unit::invariant("por ciento"),
        "‰" => Unit::invariant("por mil"),
        "h" => Unit::woman("hora", "horas"),
        "t" => Unit::woman("tonelada", "toneladas"),
        "L" | "l" => Unit::masculine_form("litro", "litros"),
        "mL" | "ml" => Unit::masculine_form("mililitro", "mililitros"),
        "mg" => Unit::masculine_form("miligramo", "miligramos"),
        "µg" | "μg" => Unit::masculine_form("microgramo", "microgramos"),
        _ => return name_unit_of_time_or_frequency(symbol),
    })
}

fn name_unit_of_time_or_frequency(symbol: &str) -> Option<Unit> {
    let (singular, plural) = match symbol {
        "min" => ("minuto", "minutos"),
        "s" => ("segundo", "segundos"),
        "ms" => ("milisegundo", "milisegundos"),
        "µs" | "μs" => ("microsegundo", "microsegundos"),
        "ns" => ("nanosegundo", "nanosegundos"),
        "Hz" => ("hercio", "hercios"),
        "kHz" => ("kilohercio", "kilohercios"),
        "MHz" => ("megahercio", "megahercios"),
        "GHz" => ("gigahercio", "gigahercios"),
        _ => return name_unit_electric(symbol),
    };
    Some(Unit::masculine_form(singular, plural))
}

fn name_unit_electric(symbol: &str) -> Option<Unit> {
    let (singular, plural) = match symbol {
        "V" => ("voltio", "voltios"),
        "mV" => ("milivoltio", "milivoltios"),
        "A" => ("amperio", "amperios"),
        "mA" => ("miliamperio", "miliamperios"),
        "Ω" | "\u{2126}" => ("ohmio", "ohmios"),
        "kΩ" | "k\u{2126}" => ("kilohmio", "kilohmios"),
        _ => return name_unit_of_power_or_energy(symbol),
    };
    Some(Unit::masculine_form(singular, plural))
}

// Name exact power and energy symbols.
fn name_unit_of_power_or_energy(symbol: &str) -> Option<Unit> {
    let (singular, plural) = match symbol {
        "W" => ("vatio", "vatios"),
        "kW" => ("kilovatio", "kilovatios"),
        "Wh" => ("vatio hora", "vatios hora"),
        "kWh" => ("kilovatio hora", "kilovatios hora"),
        "J" => ("julio", "julios"),
        "kJ" => ("kilojulio", "kilojulios"),
        _ => return name_unit_information(symbol),
    };
    Some(Unit::masculine_form(singular, plural))
}

// Distinguish decimal and binary storage units by their exact symbols.
fn name_unit_information(symbol: &str) -> Option<Unit> {
    let (singular, plural) = match symbol {
        "B" => ("byte", "bytes"),
        "kB" | "KB" => ("kilobyte", "kilobytes"),
        "MB" => ("megabyte", "megabytes"),
        "GB" => ("gigabyte", "gigabytes"),
        "TB" => ("terabyte", "terabytes"),
        "KiB" => ("kibibyte", "kibibytes"),
        "MiB" => ("mebibyte", "mebibytes"),
        "GiB" => ("gibibyte", "gibibytes"),
        "TiB" => ("tebibyte", "tebibytes"),
        _ => return name_unit_data_rate(symbol),
    };
    Some(Unit::masculine_form(singular, plural))
}

// Name data rates while preserving the distinction between bits and bytes.
fn name_unit_data_rate(symbol: &str) -> Option<Unit> {
    let (singular, plural) = match symbol {
        "bit/s" | "bps" => ("bit por segundo", "bits por segundo"),
        "B/s" => ("byte por segundo", "bytes por segundo"),
        "kbit/s" | "kbps" => ("kilobit por segundo", "kilobits por segundo"),
        "Mbit/s" | "Mbps" => ("megabit por segundo", "megabits por segundo"),
        "Gbit/s" | "Gbps" => ("gigabit por segundo", "gigabits por segundo"),
        "kB/s" | "KB/s" => ("kilobyte por segundo", "kilobytes por segundo"),
        "MB/s" => ("megabyte por segundo", "megabytes por segundo"),
        "GB/s" => ("gigabyte por segundo", "gigabytes por segundo"),
        _ => return None,
    };
    Some(Unit::masculine_form(singular, plural))
}

fn name_unit_composite(symbol: &str) -> Option<Unit> {
    let (singular, plural) = match symbol {
        "mm²" => ("milímetro cuadrado", "milímetros cuadrados"),
        "cm²" => ("centímetro cuadrado", "centímetros cuadrados"),
        "m²" => ("metro cuadrado", "metros cuadrados"),
        "km²" => ("kilómetro cuadrado", "kilómetros cuadrados"),
        "mm³" => ("milímetro cúbico", "milímetros cúbicos"),
        "cm³" => ("centímetro cúbico", "centímetros cúbicos"),
        "m³" => ("metro cúbico", "metros cúbicos"),
        "km³" => ("kilómetro cúbico", "kilómetros cúbicos"),
        _ => return name_unit_speed(symbol),
    };
    Some(Unit::masculine_form(singular, plural))
}

fn name_unit_speed(symbol: &str) -> Option<Unit> {
    let (singular, plural) = match symbol {
        "m/s" => ("metro por segundo", "metros por segundo"),
        "km/h" => ("kilómetro por hora", "kilómetros por hora"),
        _ => return None,
    };
    Some(Unit::masculine_form(singular, plural))
}

fn write_quantity(
    quantity: &Quantity<'_>,
    separator: &str,
    destination: &mut impl Write,
) -> fmt::Result {
    quantity.sign.write_sign(destination)?;
    write_magnitude(quantity, destination)?;
    destination.write_str(separator)?;
    destination.write_str(if is_singular(quantity) {
        quantity.unit.singular
    } else {
        quantity.unit.plural
    })
}

// Use an isolated cardinal for fractions and invariant expressions.
fn write_magnitude(quantity: &Quantity<'_>, destination: &mut impl Write) -> fmt::Result {
    if let Some(fraction) = quantity.fraction {
        let integer = i64::try_from(quantity.magnitude).map_err(|_| fmt::Error)?;
        write_cardinal(integer, destination)?;
        return write_fraction(fraction, destination);
    }
    match quantity.unit.gender {
        GenderUnit::Masculine => write_amount_masculine(quantity.magnitude, destination),
        GenderUnit::Feminine => write_amount_feminine(quantity.magnitude, destination),
        GenderUnit::Invariant => {
            let integer = i64::try_from(quantity.magnitude).map_err(|_| fmt::Error)?;
            write_cardinal(integer, destination)
        }
    }
}

fn is_singular(quantity: &Quantity<'_>) -> bool {
    quantity.magnitude == 1
        && quantity
            .fraction
            .is_none_or(|fraction| fraction.bytes().all(|numeral| numeral == b'0'))
}

fn write_fraction(fraction: &str, destination: &mut impl Write) -> fmt::Result {
    destination.write_str(" coma")?;
    for numeral in fraction.bytes() {
        destination.write_char(' ')?;
        write_cardinal(i64::from(numeral - b'0'), destination)?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::write_unit;
    use std::fmt::{self, Write};

    fn spoken_text(token: &str) -> Option<String> {
        let mut output_result = String::new();
        write_unit(token, &mut output_result)?.ok()?;
        Some(output_result)
    }

    #[test]
    fn units_and_amounts_agree() {
        for (token, anticipated) in [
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
            ("0m", "cero metros"),
            ("+0m", "más cero metros"),
            ("-0m", "menos cero metros"),
            ("-1m", "menos un metro"),
            ("21km", "veintiún kilómetros"),
            ("101g", "ciento un gramos"),
            ("1000000m", "un millón de metros"),
            ("-2000000kg", "menos dos millones de kilogramos"),
            ("1000001m", "un millón un metros"),
        ] {
            assert_eq!(spoken_text(token).as_deref(), Some(anticipated), "{token}");
        }
    }

    #[test]
    fn reads_time_frequency_volume_and_mass_with_exact_symbols() {
        for (token, anticipated) in [
            ("1h", "una hora"),
            ("21h", "veintiuna horas"),
            ("201t", "doscientas una toneladas"),
            ("1000000t", "un millón de toneladas"),
            ("1min", "un minuto"),
            ("2s", "dos segundos"),
            ("3ms", "tres milisegundos"),
            ("1µs", "un microsegundo"),
            ("2μs", "dos microsegundos"),
            ("-1,50Hz", "menos uno coma cinco cero hercios"),
            ("1kHz", "un kilohercio"),
            ("2MHz", "dos megahercios"),
            ("3GHz", "tres gigahercios"),
            ("2l", "dos litros"),
            ("1mL", "un mililitro"),
            ("2ml", "dos mililitros"),
            ("1mg", "un miligramo"),
            ("2µg", "dos microgramos"),
            ("3μg", "tres microgramos"),
        ] {
            assert_eq!(spoken_text(token).as_deref(), Some(anticipated), "{token}");
        }
        for token in ["1MhZ", "1MS", "2ML", "2hz", "3UG"] {
            assert_eq!(spoken_text(token), None, "{token}");
        }
    }

    #[test]
    fn distinguishes_electrical_and_energy_symbols() {
        for (token, anticipated) in [
            ("1V", "un voltio"),
            ("21mV", "veintiún milivoltios"),
            ("2,5A", "dos coma cinco amperios"),
            ("3mA", "tres miliamperios"),
            ("2Ω", "dos ohmios"),
            ("1k\u{2126}", "un kilohmio"),
            ("-1W", "menos un vatio"),
            ("2,5kW", "dos coma cinco kilovatios"),
            ("1Wh", "un vatio hora"),
            ("2kWh", "dos kilovatios hora"),
            ("1,5J", "uno coma cinco julios"),
            ("10kJ", "diez kilojulios"),
        ] {
            assert_eq!(spoken_text(token).as_deref(), Some(anticipated), "{token}");
        }
        for token in ["1v", "1Kw", "2MA", "3KΩ", "2WH", "2KWh"] {
            assert_eq!(spoken_text(token), None, "{token}");
        }
    }

    // The letter of a flat, a seat or a class is what the user needs to hear.
    #[test]
    fn a_letter_after_a_whole_number_is_not_a_unit() {
        for token in ["5A", "12A", "3B", "-3B", "7J"] {
            assert_eq!(spoken_text(token), None, "{token}");
        }
    }

    #[test]
    fn unsupported_limits_and_shapes_are_not_written() {
        assert!(spoken_text("9223372036854775807m").is_some());
        assert!(spoken_text("-9223372036854775807m").is_some());
        for token in [
            "",
            "+",
            "m",
            "00kg",
            "+01m",
            "-01m",
            "9223372036854775808m",
            "-9223372036854775808m",
            "1.5m",
            "1 000m",
            "1e3m",
            "1 m",
            "1Mg",
            "1KM",
            "1Kg",
            "x1m",
            "1mmx",
            "١m",
            "1ｍ",
        ] {
            let mut output_result = String::from("antes");
            assert!(write_unit(token, &mut output_result).is_none(), "{token}");
            assert_eq!(output_result, "antes", "{token}");
        }
    }

    #[test]
    fn propagates_first_error_without_retrying_partial_prefix() {
        struct Destination {
            calls: usize,
            fails: usize,
            spoken_text: String,
        }
        impl Write for Destination {
            fn write_str(&mut self, spoken_text: &str) -> fmt::Result {
                self.calls += 1;
                if self.calls == self.fails {
                    return Err(fmt::Error);
                }
                self.spoken_text.push_str(spoken_text);
                Ok(())
            }
        }
        let mut count_value = Destination {
            calls: 0,
            fails: usize::MAX,
            spoken_text: String::new(),
        };
        assert_eq!(write_unit("-1000001kg", &mut count_value), Some(Ok(())));
        for fails in 1..=count_value.calls {
            let mut destination = Destination {
                calls: 0,
                fails,
                spoken_text: String::new(),
            };
            assert_eq!(
                write_unit("-1000001kg", &mut destination),
                Some(Err(fmt::Error))
            );
            assert_eq!(destination.calls, fails);
            assert!(
                count_value
                    .spoken_text
                    .starts_with(&destination.spoken_text)
            );
            if fails > 1 {
                assert_ne!(destination.spoken_text, "");
            }
        }
    }
}
