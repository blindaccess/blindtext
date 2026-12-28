//! Core writing after dictionaries and emoji splitting.

use super::formats::{format_fixed, number, ordinal};
use super::{
    ContextNominal, NormalizationOptions, Output, PunctuationLevel, Write, fmt, name_symbol,
    partitions_identifier,
};

pub(super) fn write_core(
    token: &str,
    options: NormalizationOptions<'_>,
    context: ContextNominal,
    output_result: &mut Output<'_, impl Write>,
) -> fmt::Result {
    if token.is_empty() {
        return Ok(());
    }
    if let Some(outcome) = format_fixed(token, options, output_result) {
        return outcome;
    }
    if let Some(outcome) = ordinal(token, context, output_result) {
        return outcome;
    }
    if let Some(outcome) = number(token, options, context, output_result) {
        return outcome;
    }
    // Does not decompose compound formats that could be versions, decimals or addresses.
    if is_composite_or_invalid(token) {
        return output_result.write_str(token);
    }
    if options.threshold_repetition >= 2
        && domain::repetition_character(token, options.threshold_repetition).is_some()
    {
        return write_repetitions_with_signs(token, options, output_result);
    }
    write_text_ordinary(token, options, output_result)
}

fn write_text_ordinary(
    token: &str,
    options: NormalizationOptions<'_>,
    output_result: &mut Output<'_, impl Write>,
) -> fmt::Result {
    if options.separate_identifiers
        && token.chars().any(char::is_alphabetic)
        && token
            .chars()
            .all(|character| character.is_alphanumeric() || character == '_')
    {
        for (item_index, part) in partitions_identifier(token).enumerate() {
            if item_index > 0 {
                output_result.separate = true;
            }
            write_symbols(part, options.score, output_result)?;
        }
        return Ok(());
    }
    write_symbols(token, options.score, output_result)
}

fn is_composite_or_invalid(token: &str) -> bool {
    token
        .trim_end_matches(['º', 'ª'])
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        || (token.len() > 1 && token.contains(['@', '/', '\\']))
        || (token.bytes().any(|byte| byte.is_ascii_digit())
            && token
                .chars()
                .any(|character| !character.is_alphanumeric() && character != '_'))
}

pub(super) fn write_symbols(
    spoken_text: &str,
    tier: PunctuationLevel,
    output_result: &mut Output<'_, impl Write>,
) -> fmt::Result {
    for character in spoken_text.chars() {
        if let Some(object_name) = name_symbol(character, tier) {
            output_result.separate = true;
            output_result.write_str(object_name)?;
            output_result.separate = true;
        } else {
            output_result.write_char(character)?;
        }
    }
    Ok(())
}

// Processes signs separately: the summarizer cannot skip silent signs nor name its own output
// again. Literal spans keep their UTF-8 boundaries.
fn write_repetitions_with_signs(
    token: &str,
    options: NormalizationOptions<'_>,
    output_result: &mut Output<'_, impl Write>,
) -> fmt::Result {
    let mut startup_state = 0;
    while startup_state < token.len() {
        let remainder = &token[startup_state..];
        let Some((end_point, is_sign)) = end_segment(remainder) else {
            break;
        };
        write_segment_repeated(&remainder[..end_point], is_sign, options, output_result)?;
        startup_state += end_point;
    }
    Ok(())
}

fn end_segment(remainder: &str) -> Option<(usize, bool)> {
    let mut characters = remainder.char_indices();
    let (_, first_element) = characters.next()?;
    let is_sign = name_symbol(first_element, PunctuationLevel::Everyone).is_some();
    let end_point = characters
        .find_map(|(item_index, character)| {
            let next_is_sign = name_symbol(character, PunctuationLevel::Everyone).is_some();
            (next_is_sign != is_sign || (is_sign && character != first_element))
                .then_some(item_index)
        })
        .unwrap_or(remainder.len());
    Some((end_point, is_sign))
}

fn write_segment_repeated(
    range_segment: &str,
    is_sign: bool,
    options: NormalizationOptions<'_>,
    output_result: &mut Output<'_, impl Write>,
) -> fmt::Result {
    let Some(first_element) = range_segment.chars().next() else {
        return Ok(());
    };
    if is_sign && name_symbol(first_element, options.score).is_none() {
        return output_result.write_str(range_segment);
    }
    if is_sign && range_segment.chars().count() < options.threshold_repetition {
        return write_symbols(range_segment, options.score, output_result);
    }
    if is_sign {
        output_result.separate = true;
    }
    crate::repetitions::write_repetitions(
        range_segment,
        options.threshold_repetition,
        options.score,
        output_result,
    )?;
    if is_sign {
        output_result.separate = true;
    }
    Ok(())
}
