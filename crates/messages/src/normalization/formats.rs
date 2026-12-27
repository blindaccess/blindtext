//! Recognition of numeric formats before ordinary text.

use crate::numbers::{FormOrdinal, Sign, write_ordinal_marked};
use crate::units::write_unit;

use super::{
    ContextNominal, Date, Hour, NormalizationOptions, NumberStyle, Output, Write, fmt,
    text_abbreviation, write_amount, write_amount_feminine, write_amount_masculine, write_cardinal,
    write_date, write_time,
};

pub(super) fn format_fixed(
    token: &str,
    options: NormalizationOptions<'_>,
    output_result: &mut Output<'_, impl Write>,
) -> Option<fmt::Result> {
    if let Some(abbreviation) = text_abbreviation(token) {
        return Some(output_result.write_str(abbreviation));
    }
    if let Some(calendar_date) = Date::parse_input(token) {
        return Some(write_date(calendar_date, output_result));
    }
    if let Some(hour) = Hour::parse_input(token) {
        return Some(write_time(hour, output_result));
    }
    if options.numbers == NumberStyle::Words {
        return write_amount(token, output_result).or_else(|| write_unit(token, output_result));
    }
    None
}

enum TerminationOrdinal {
    MasculineForm,
    FeminineForm,
    Abbreviated,
}

fn separate_ordinal(token: &str, context: ContextNominal) -> Option<(&str, TerminationOrdinal)> {
    if let Some(numerals) = token.strip_suffix(".er") {
        let allowed_item = context == ContextNominal::Masculine && !numerals.starts_with('0');
        return allowed_item.then_some((numerals, TerminationOrdinal::Abbreviated));
    }
    let message_body = token.strip_suffix(['º', 'ª'])?;
    let numerals = message_body.strip_suffix('.').unwrap_or(message_body);
    let termination = if token.ends_with('ª') {
        TerminationOrdinal::FeminineForm
    } else {
        TerminationOrdinal::MasculineForm
    };
    Some((numerals, termination))
}

pub(super) fn ordinal(
    token: &str,
    context: ContextNominal,
    output_result: &mut Output<'_, impl Write>,
) -> Option<fmt::Result> {
    let (numerals, termination) = separate_ordinal(token, context)?;
    if !numerals.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let number = numerals.parse::<u64>().ok()?;
    let form = match (termination, context) {
        (TerminationOrdinal::Abbreviated, _) => FormOrdinal::Abbreviated,
        (TerminationOrdinal::FeminineForm, _) => FormOrdinal::Feminine,
        (_, ContextNominal::Masculine | ContextNominal::Ambiguous) => FormOrdinal::Masculine,
        (_, _) => FormOrdinal::Separated,
    };
    write_ordinal_marked(number, form, output_result)
}

pub(super) fn number(
    token: &str,
    options: NormalizationOptions<'_>,
    context: ContextNominal,
    output_result: &mut Output<'_, impl Write>,
) -> Option<fmt::Result> {
    let (sign, numerals) = Sign::split_sign(token.as_bytes());
    if numerals.is_empty() || !numerals.iter().all(u8::is_ascii_digit) {
        return None;
    }
    if reads_by_digits(sign, numerals) {
        return Some(write_digits(sign, numerals, output_result));
    }
    let magnitude = token[token.len() - numerals.len()..].parse::<u64>().ok()?;
    let number = sign.signed_magnitude(magnitude)?;
    Some(match options.numbers {
        NumberStyle::Words => write_number(number, context, output_result),
        NumberStyle::Digits => write_digits(sign, numerals, output_result),
    })
}

// Find the signs and zeros that an integer cannot hold, as in the option `-0`.
fn reads_by_digits(sign: Sign, numerals: &[u8]) -> bool {
    let leading_zero = numerals.len() > 1 && numerals.starts_with(b"0");
    let negative_zero = sign == Sign::Negative && numerals == b"0";
    sign == Sign::Positive || leading_zero || negative_zero
}

fn write_number(
    number: i64,
    context: ContextNominal,
    output_result: &mut Output<'_, impl Write>,
) -> fmt::Result {
    match context {
        ContextNominal::Masculine => amount_contextual(number, false, output_result),
        ContextNominal::Feminine => amount_contextual(number, true, output_result),
        ContextNominal::Ambiguous | ContextNominal::Isolated => {
            write_cardinal(number, output_result)
        }
    }
}

fn amount_contextual(number: i64, feminine: bool, output_result: &mut impl Write) -> fmt::Result {
    if number < 0 {
        output_result.write_str("menos ")?;
    }
    let magnitude = number.unsigned_abs();
    if feminine {
        write_amount_feminine(magnitude, output_result)
    } else {
        write_amount_masculine(magnitude, output_result)
    }
}

// Speak the sign and preserve the digits of a validated sequence.
fn write_digits(
    sign: Sign,
    numerals: &[u8],
    output_result: &mut Output<'_, impl Write>,
) -> fmt::Result {
    sign.write_sign(output_result)?;
    for (item_index, numeral) in numerals.iter().enumerate() {
        if item_index > 0 {
            output_result.write_char(' ')?;
        }
        write_cardinal(i64::from(numeral - b'0'), output_result)?;
    }
    Ok(())
}
