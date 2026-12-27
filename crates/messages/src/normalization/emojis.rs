//! Integration of emoji groups with the normalization writer.

use super::{ContextNominal, NormalizationOptions, Output, Write, fmt, write_core};
use crate::emojis::{Groups, ObjectGroup, can_require_groups};

pub(super) fn write_with_emojis(
    token: &str,
    options: NormalizationOptions<'_>,
    output_result: &mut Output<'_, impl Write>,
) -> Result<bool, fmt::Error> {
    if !requires_processing_emoji(token) {
        return Ok(false);
    }
    let mut groups = Groups::new_item(token).peekable();
    let mut startup_state = 0;
    let mut item_position = 0;
    while let Some(object_group) = groups.next() {
        if object_group.object_name.is_none() && !object_group.protected {
            item_position += object_group.spoken_text.len();
            continue;
        }
        write_core(
            &token[startup_state..item_position],
            options,
            ContextNominal::Isolated,
            output_result,
        )?;
        item_position += object_group.spoken_text.len();
        if let Some(object_name) = object_group.object_name {
            let quantity = count_equal(object_group, &mut groups, &mut item_position);
            write_emoji(
                object_name,
                quantity,
                options.threshold_repetition,
                output_result,
            )?;
        } else {
            output_result.write_str(object_group.spoken_text)?;
        }
        startup_state = item_position;
    }
    write_core(
        &token[startup_state..],
        options,
        ContextNominal::Isolated,
        output_result,
    )?;
    Ok(true)
}

// Emoji-test 18 contains no ASCII-only sequences, not even the keycaps.
fn requires_processing_emoji(token: &str) -> bool {
    !token.is_ascii()
        && can_require_groups(token)
        && Groups::new_item(token)
            .any(|object_group| object_group.object_name.is_some() || object_group.protected)
}

fn count_equal<'a>(
    first_element: ObjectGroup<'a>,
    groups: &mut std::iter::Peekable<Groups<'a>>,
    item_position: &mut usize,
) -> usize {
    let mut quantity = 1;
    while groups
        .peek()
        .is_some_and(|object_group| object_group.spoken_text == first_element.spoken_text)
    {
        let Some(object_group) = groups.next() else {
            break;
        };
        *item_position += object_group.spoken_text.len();
        quantity += 1;
    }
    quantity
}

fn write_emoji(
    object_name: &str,
    quantity: usize,
    threshold: usize,
    output_result: &mut Output<'_, impl Write>,
) -> fmt::Result {
    if threshold >= 2 && quantity >= threshold {
        output_result.separate = true;
        crate::repetitions::write_repetition_name(object_name, quantity, output_result)?;
        output_result.separate = true;
    } else {
        for _ in 0..quantity {
            output_result.separate = true;
            output_result.write_str(object_name)?;
            output_result.separate = true;
        }
    }
    Ok(())
}

#[cfg(test)]
mod test_suite {
    use super::requires_processing_emoji;

    #[test]
    fn ignores_ascii_and_recognizes_emoji_keys() {
        for token in ["", "0", "123", "#", "*", "abc123"] {
            assert!(!requires_processing_emoji(token));
        }
        for token in ["1️⃣", "#️⃣", "*️⃣", "abc😀"] {
            assert!(requires_processing_emoji(token));
        }
    }
}
