//! Puts the words of a terminal in a phrase of a fixed size.

use std::fmt::{self, Write as _};

use messages::speak_focus::CAPACITY_PHRASE_FOCUS;

use super::TerminalPhrase;

/// Room that a cut word leaves for the notice that there is more.
pub(super) const CUT_NOTICE_ROOM: usize = 32;

/// What the phrase lacks because a word is longer than all of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Missing {
    #[default]
    Nothing,
    /// The phrase is only the start of that word.
    Rest,
    /// The word was left out, and the phrase has the others.
    Word,
}

// Add the words in order, and tell whether all of them were taken.
pub(super) fn append_words<'a>(
    phrase: &mut TerminalPhrase,
    missing: &mut Missing,
    words: impl Iterator<Item = &'a str>,
    adaptive: bool,
) -> Result<bool, fmt::Error> {
    for lexical_item in words {
        if lexical_item.len() > CAPACITY_PHRASE_FOCUS {
            keep_start(phrase, missing, lexical_item)?;
        } else if !add_word(phrase, missing, lexical_item, adaptive)? {
            return Ok(false);
        }
    }
    Ok(true)
}

// Without any other word, keep the start of one that does not fit.
fn keep_start(phrase: &mut TerminalPhrase, missing: &mut Missing, word: &str) -> fmt::Result {
    if phrase.is_empty() {
        *missing = Missing::Rest;
        return phrase.write_str(start_of(word));
    }
    if *missing == Missing::Nothing {
        *missing = Missing::Word;
    }
    Ok(())
}

// Add a word that fits, which takes the place of a cut one; a fixed output stops when full.
fn add_word(
    phrase: &mut TerminalPhrase,
    missing: &mut Missing,
    word: &str,
    adaptive: bool,
) -> Result<bool, fmt::Error> {
    if *missing == Missing::Rest {
        phrase.clear();
        *missing = Missing::Word;
    }
    let space = CAPACITY_PHRASE_FOCUS - word.len();
    if !phrase.is_empty() && space <= phrase.len() {
        if !adaptive {
            return Ok(false);
        }
        keep_end(phrase, space.saturating_sub(1))?;
    }
    if !phrase.is_empty() {
        phrase.write_char(' ')?;
    }
    phrase.write_str(word)?;
    Ok(true)
}

// The start of a long word, up to a whole character.
pub(super) fn start_of(word: &str) -> &str {
    let mut end = word.len().min(CAPACITY_PHRASE_FOCUS - CUT_NOTICE_ROOM);
    while !word.is_char_boundary(end) {
        end -= 1;
    }
    &word[..end]
}

// Keep the end of the phrase in whole words, or the start of its last one if none of them fits.
pub(super) fn keep_end_or_start(phrase: &mut TerminalPhrase, space: usize) -> fmt::Result {
    let whole = *phrase;
    keep_end(phrase, space)?;
    if phrase.is_empty() {
        let last = whole.as_str().rsplit(' ').next().unwrap_or_default();
        phrase.write_str(start_of(last))?;
    }
    Ok(())
}

pub(super) fn keep_end(phrase: &mut TerminalPhrase, space: usize) -> fmt::Result {
    let mut pending_queue = phrase.as_str();
    while pending_queue.len() > space {
        pending_queue = pending_queue
            .split_once(' ')
            .map_or("", |(_, remainder)| remainder);
    }
    let mut new_instance = TerminalPhrase::new();
    new_instance.write_str(pending_queue)?;
    *phrase = new_instance;
    Ok(())
}
