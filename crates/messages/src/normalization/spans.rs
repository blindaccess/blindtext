//! Token walk with a single look-ahead for noun phrases.

use super::{
    ContextNominal, NormalizationOptions, NumberStyle, Output, Write, fmt, is_shutdown,
    limits_token, look_up, write_symbols, write_token,
};
use crate::amounts::{AmountSpacing, amount_spacing, is_initial_coin};
use crate::numbers::MINUS_SIGN;
use crate::units::{UnitSpaced, unit_spaced};

#[derive(Clone, Copy)]
struct Segment<'a> {
    token: &'a str,
    spaces: &'a str,
}

#[derive(Clone, Copy)]
struct Cursor<'a> {
    remainder: &'a str,
}

impl<'a> Cursor<'a> {
    fn record(&mut self) -> Option<Segment<'a>> {
        if self.remainder.is_empty() {
            return None;
        }
        let end_point = self
            .remainder
            .find(char::is_whitespace)
            .unwrap_or(self.remainder.len());
        let token = &self.remainder[..end_point];
        let tras_token = &self.remainder[end_point..];
        let remaining = tras_token.trim_start_matches(char::is_whitespace);
        let spaces = &tras_token[..tras_token.len() - remaining.len()];
        self.remainder = remaining;
        Some(Segment { token, spaces })
    }
}

pub(super) fn author(
    spoken_text: &str,
    options: NormalizationOptions<'_>,
    output_result: &mut Output<'_, impl Write>,
) -> fmt::Result {
    let mut cursor = Cursor {
        remainder: spoken_text,
    };
    let mut pending = cursor.record();
    while let Some(range_segment) = pending {
        let following = cursor.record();
        if let Some(following) = following
            && let Some(outcome) =
                pair_set(range_segment, following, cursor, options, output_result)
        {
            outcome?;
            output_result.write_str(following.spaces)?;
            pending = cursor.record();
        } else {
            let context = context_nominal(range_segment, following, options);
            write_token(range_segment.token, options, context, output_result)?;
            output_result.write_str(range_segment.spaces)?;
            pending = following;
        }
    }
    Ok(())
}

enum NominalSpacing<'a> {
    Unit(UnitSpaced<'a>),
    MonetaryAmount(AmountSpacing<'a>),
    AmountDeferred(AmountSpacing<'a>),
}

impl NominalSpacing<'_> {
    fn author(&self, output_result: &mut impl Write) -> fmt::Result {
        match self {
            Self::Unit(unit) => unit.author(output_result),
            Self::MonetaryAmount(monetary_amount) | Self::AmountDeferred(monetary_amount) => {
                monetary_amount.author(output_result)
            }
        }
    }
}

fn pair_set(
    first_element: Segment<'_>,
    second_item: Segment<'_>,
    remainder: Cursor<'_>,
    options: NormalizationOptions<'_>,
    output_result: &mut Output<'_, impl Write>,
) -> Option<fmt::Result> {
    if options.numbers != NumberStyle::Words {
        return None;
    }
    if !possible_nominal(first_element.token) {
        return None;
    }
    let (startup_state, end_point) = limits_token(first_element.token);
    let (start_second, end_second) = limits_token(second_item.token);
    if end_point != first_element.token.len() || start_second != 0 {
        return None;
    }
    let core_first = &first_element.token[startup_state..end_point];
    let core_second = &second_item.token[..end_second];
    let nominal = recognize_nominal(core_first, first_element.spaces, core_second)?;
    if look_up(first_element.token, core_first, options).is_some()
        || look_up(second_item.token, core_second, options).is_some()
        || (matches!(nominal, NominalSpacing::AmountDeferred(_))
            && starts_other_amount(second_item, remainder, options))
    {
        return None;
    }
    Some((|| {
        write_symbols(
            &first_element.token[..startup_state],
            options.score,
            output_result,
        )?;
        nominal.author(output_result)?;
        write_symbols(
            &second_item.token[end_second..],
            options.score,
            output_result,
        )
    })())
}

fn recognize_nominal<'a>(
    first_element: &'a str,
    separator: &'a str,
    second_item: &'a str,
) -> Option<NominalSpacing<'a>> {
    if !starts_numeric(first_element) {
        return amount_spacing(first_element, separator, second_item)
            .map(NominalSpacing::MonetaryAmount);
    }
    unit_spaced(first_element, separator, second_item)
        .map(NominalSpacing::Unit)
        .or_else(|| {
            amount_spacing(second_item, separator, first_element)
                .map(NominalSpacing::AmountDeferred)
        })
}

// If the code also starts a valid amount, it keeps its interpretation as a prefix. A quantity with
// its own pronunciation forms no amount.
fn starts_other_amount(
    coin: Segment<'_>,
    mut remainder: Cursor<'_>,
    options: NormalizationOptions<'_>,
) -> bool {
    if coin.token.len() != 3 {
        return false;
    }
    let Some(quantity) = remainder.record() else {
        return false;
    };
    let (startup_state, end_point) = limits_token(quantity.token);
    let normalization_core = &quantity.token[startup_state..end_point];
    startup_state == 0
        && look_up(quantity.token, normalization_core, options).is_none()
        && amount_spacing(coin.token, coin.spaces, normalization_core).is_some()
}

// Quantities start without letters. For currencies it filters by initial.
fn possible_nominal(token: &str) -> bool {
    token
        .as_bytes()
        .first()
        .is_some_and(|b| !b.is_ascii_alphabetic() || is_initial_coin(*b))
}

// Consult noun lists only for tokens that can start a cardinal or ordinal.
fn context_nominal(
    segment: Segment<'_>,
    following: Option<Segment<'_>>,
    options: NormalizationOptions<'_>,
) -> ContextNominal {
    // A noun on another line cannot determine the form of this number.
    let Some(following) = following.filter(|_| {
        !segment.spaces.contains([
            '\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}',
        ])
    }) else {
        return ContextNominal::Isolated;
    };
    if !starts_numeric(segment.token.trim_start_matches(super::is_opening)) {
        return ContextNominal::Isolated;
    }
    let lexical_item = following.token.trim_end_matches(is_shutdown);
    let masculine = options
        .nouns_masculine
        .iter()
        .any(|object_name| noun_matches(lexical_item, object_name));
    let feminine = options
        .nouns_feminine
        .iter()
        .any(|object_name| noun_matches(lexical_item, object_name));
    match (masculine, feminine) {
        (true, false) => ContextNominal::Masculine,
        (false, true) => ContextNominal::Feminine,
        (true, true) => ContextNominal::Ambiguous,
        (false, false) => ContextNominal::Isolated,
    }
}

// Compare listed nouns case-insensitively without allocating.
fn noun_matches(lexical_item: &str, object_name: &str) -> bool {
    if lexical_item.is_ascii() && object_name.is_ascii() {
        return lexical_item.eq_ignore_ascii_case(object_name);
    }
    lexical_item
        .chars()
        .flat_map(char::to_lowercase)
        .eq(object_name.chars().flat_map(char::to_lowercase))
}

// Consider both minus characters before trying numeric grammars.
fn starts_numeric(token: &str) -> bool {
    matches!(token.as_bytes().first(), Some(b'0'..=b'9' | b'-' | b'+'))
        || token.starts_with(MINUS_SIGN)
}
