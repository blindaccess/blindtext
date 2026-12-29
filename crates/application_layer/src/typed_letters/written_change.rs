//! What an application wrote with a change of its text, also when it writes all of it again.

use std::fmt::Write as _;
use std::time::Instant;

use domain::{ChangeText, ObjectAddress, ReferenceObject, TextFixed};

use super::pending::Insertion;

const LIMIT_BYTES: usize = 1024;
const TIMEOUT_REPLACEMENT_NS: u64 = 100_000_000;

/// A change that an application tells of one of its texts.
#[derive(Clone, Copy, Debug)]
pub struct WrittenChange<'a> {
    pub object: ReferenceObject<'a>,
    pub kind: Option<ChangeText>,
    pub text: Option<&'a str>,
    pub start: i32,
    /// In characters.
    pub length: i32,
}

/// The whole text that an object has just removed.
pub(super) struct ErasedText {
    time_ns: u64,
    source: ObjectAddress,
    text: TextFixed<LIMIT_BYTES>,
}

// Read an insertion and, if the object had just removed its whole text, what is new in that text.
pub(super) fn read_change(
    erasure: &mut Option<ErasedText>,
    change: WrittenChange<'_>,
    hour: Instant,
    time_ns: u64,
) -> Option<(Insertion, Option<Insertion>)> {
    match change.kind {
        Some(ChangeText::Insertion) => {
            let rewrite = erasure
                .take()
                .and_then(|erasure| read_replacement(&erasure, change, hour, time_ns));
            let insertion = read_insertion(change, hour).or(rewrite)?;
            Some((insertion, rewrite))
        }
        Some(ChangeText::Deletion) => {
            *erasure = read_erasure(change, time_ns);
            None
        }
        None => {
            *erasure = None;
            None
        }
    }
}

fn read_erasure(change: WrittenChange<'_>, time_ns: u64) -> Option<ErasedText> {
    let mut text = TextFixed::new();
    text.write_str(text_from_the_start(change)?).ok()?;
    Some(ErasedText {
        time_ns,
        source: ObjectAddress::from_reference(change.object)?,
        text,
    })
}

fn text_from_the_start(change: WrittenChange<'_>) -> Option<&str> {
    let text = change.text?;
    if change.start != 0 || text.is_empty() || text.len() > LIMIT_BYTES {
        return None;
    }
    let quantity = usize::try_from(change.length).ok()?;
    (text.chars().count() == quantity).then_some(text)
}

fn read_insertion(change: WrittenChange<'_>, hour: Instant) -> Option<Insertion> {
    let character = match change.text.filter(|text| !text.is_empty()) {
        // an inline completion inserts the typed character followed by its proposal
        Some(text) => {
            let first = text.chars().next();
            Some(first.filter(|c| *c == '\n' || !c.is_control())?)
        }
        None if change.length == 1 => None,
        None => return None,
    };
    Some(Insertion {
        hour,
        character,
        place: change.start,
        replaced_ns: None,
    })
}

fn read_replacement(
    previous: &ErasedText,
    change: WrittenChange<'_>,
    hour: Instant,
    time_ns: u64,
) -> Option<Insertion> {
    if time_ns.checked_sub(previous.time_ns)? > TIMEOUT_REPLACEMENT_NS
        || previous.source.as_reference() != change.object
    {
        return None;
    }
    let written = text_from_the_start(change)?;
    let (place, character) = character_changed(previous.text.as_str(), written)?;
    Some(Insertion {
        hour,
        character: Some(character),
        place,
        replaced_ns: Some(previous.time_ns),
    })
}

fn character_changed(previous: &str, current: &str) -> Option<(i32, char)> {
    let mut bytes_prefix = 0;
    let mut place = 0;
    for (before, after) in previous.chars().zip(current.chars()) {
        if before != after {
            break;
        }
        bytes_prefix += before.len_utf8();
        place += 1;
    }
    let previous = previous.get(bytes_prefix..)?;
    let current = current.get(bytes_prefix..)?;
    let bytes_suffix = previous
        .chars()
        .rev()
        .zip(current.chars().rev())
        .take_while(|(before, after)| before == after)
        .map(|(character, _)| character.len_utf8())
        .sum::<usize>();
    let character = a_character(current.get(..current.len().checked_sub(bytes_suffix)?)?)?;
    Some((place, character))
}

fn a_character(text: &str) -> Option<char> {
    let mut characters = text.chars();
    let character = characters.next()?;
    (characters.next().is_none() && !character.is_control()).then_some(character)
}

#[cfg(test)]
mod test_suite {
    use super::character_changed;

    #[test]
    fn finds_character_with_unicode_prefix_and_suffix() {
        assert_eq!(character_changed("año 0 💡", "año ñ 💡"), Some((4, 'ñ')));
        assert_eq!(character_changed("año 💡", "año ñ💡"), Some((4, 'ñ')));
    }

    #[test]
    fn discards_rewrite_when_equal_or_when_multiple_new_characters_arrive() {
        assert_eq!(character_changed("año 0 💡", "año 0 💡"), None);
        assert_eq!(character_changed("año 0 💡", "año yz 💡"), None);
        assert_eq!(character_changed("año 0 💡", "año  💡"), None);
    }
}
