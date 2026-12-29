//! Detection of simple text that does not need the full normalization (f11.032).
//!
//! The fast path copies the input to the output. It is taken only when the full path cannot change
//! anything: the content is text, both dictionaries are empty, each character is a letter or a
//! space without being an emoji candidate (there are enclosed letters, such as `🅰`, that
//! `is_alphabetic` accepts and the full path names; `ª` and `º` are also read as ordinals), no
//! token has an uppercase letter after its first character when identifiers are split, and no run
//! reaches the repetition threshold. The detection walks the text only once, stops as soon as it
//! finds something that disables it, and reserves no memory.

use domain::PunctuationLevel;

use super::{ContentKind, NormalizationOptions};
use crate::{language::SessionLanguage, symbols_mathematical};

/// What the pass needs to remember between characters.
struct State {
    previous: Option<char>,
    streak: usize,
    /// The previous character was from a token; the first of each token does not count for
    /// uppercase.
    as_token: bool,
}

/// `true` if the text and the options allow copying the input without normalizing it.
pub(super) fn is_text_simple(spoken_text: &str, options: &NormalizationOptions<'_>) -> bool {
    if options.contents_value != ContentKind::TextContent || !dictionaries_empty(options) {
        return false;
    }
    let mut current_status = State {
        previous: None,
        streak: 0,
        as_token: false,
    };
    for character in spoken_text.chars() {
        if !allows_character(character)
            || is_named_symbol(character, options.score)
            || breaks_identifier(character, &current_status, options.separate_identifiers)
            || exceeds_streak(character, &mut current_status, options.threshold_repetition)
        {
            return false;
        }
        current_status.as_token = !character.is_whitespace();
    }
    true
}

fn dictionaries_empty(options: &NormalizationOptions<'_>) -> bool {
    options.dictionary_global.is_empty_value() && options.dictionary_application.is_empty_value()
}

/// Discards the characters that the full path would read differently: `ª` and `º` as ordinals, the
/// emoji candidates (some enclosed letters, such as `🅰`, are alphabetic and the full path names
/// them), and everything that is not a letter or space (digits, signs, combining marks).
fn allows_character(character: char) -> bool {
    if character == 'ª' || character == 'º' || crate::emojis::is_candidate_emoji(character) {
        return false;
    }
    character.is_alphabetic() || character.is_whitespace()
}

/// With all the punctuation, a letter that is also a symbol is said by its name, such as `µ`.
fn is_named_symbol(character: char, score: PunctuationLevel) -> bool {
    score == PunctuationLevel::Everyone
        && !character.is_ascii()
        && symbols_mathematical::name(character, SessionLanguage::Spanish).is_some()
}

/// With identifier splitting active, an uppercase letter after a token's first character would
/// split it; the first character may be uppercase without a problem.
fn breaks_identifier(character: char, current_status: &State, separate: bool) -> bool {
    separate && current_status.as_token && character.is_uppercase()
}

/// Updates the character's run and says whether it reached the threshold, which only counts from
/// two.
fn exceeds_streak(character: char, current_status: &mut State, threshold: usize) -> bool {
    if current_status.previous == Some(character) {
        current_status.streak += 1;
    } else {
        current_status.previous = Some(character);
        current_status.streak = 1;
    }
    threshold >= 2 && current_status.streak >= threshold
}
