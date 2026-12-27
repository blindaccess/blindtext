use std::fmt::Write as _;
use std::time::Instant;

use domain::TextFixed;
use infrastructure_atspi::input_event::{AtspiEvent, ChangeText, ReferenceObject};

use super::{Destination, Insertion};

const LIMIT_BYTES: usize = 1024;
pub(super) const TIMEOUT_REPLACEMENT_NS: u64 = 100_000_000;

/// What matters here of an event about a text.
#[derive(Clone, Copy)]
pub(in super::super) struct TextEvent<'a> {
    pub object: ReferenceObject<'a>,
    pub change: Option<ChangeText>,
    pub text: Option<&'a str>,
    pub start: i32,
    /// In characters.
    pub length: i32,
}

impl<'a> From<&AtspiEvent<'a>> for TextEvent<'a> {
    fn from(event: &AtspiEvent<'a>) -> Self {
        Self {
            object: event.accessible_object,
            change: event.change_text_without_mark_of_system(),
            text: event.text_of_value(),
            start: event.data1,
            length: event.data2,
        }
    }
}

pub(super) struct ErasureComplete {
    time_ns: u64,
    source: Destination,
    spoken_text: TextFixed<LIMIT_BYTES>,
}

// Read an insertion and, if the object had just removed its whole text, what is new in that text.
pub(super) fn read_change(
    erasure: &mut Option<ErasureComplete>,
    input_event: TextEvent<'_>,
    hour: Instant,
    time_ns: u64,
) -> Option<(Insertion, Option<Insertion>)> {
    match input_event.change {
        Some(ChangeText::Insertion) => {
            let rewrite = erasure
                .take()
                .and_then(|erasure| read_replacement(&erasure, input_event, hour, time_ns));
            let insertion = read_insertion(input_event, hour).or(rewrite)?;
            Some((insertion, rewrite))
        }
        Some(ChangeText::Deletion) => {
            *erasure = read_erasure(input_event, time_ns);
            None
        }
        None => {
            *erasure = None;
            None
        }
    }
}

fn read_erasure(input_event: TextEvent<'_>, time_ns: u64) -> Option<ErasureComplete> {
    let mut spoken_text = TextFixed::new_item();
    spoken_text
        .write_str(text_from_the_start(input_event)?)
        .ok()?;
    Some(ErasureComplete {
        time_ns,
        source: Destination::desde(input_event.object)?,
        spoken_text,
    })
}

fn text_from_the_start(input_event: TextEvent<'_>) -> Option<&str> {
    let spoken_text = input_event.text?;
    if input_event.start != 0 || spoken_text.is_empty() || spoken_text.len() > LIMIT_BYTES {
        return None;
    }
    let quantity = usize::try_from(input_event.length).ok()?;
    (spoken_text.chars().count() == quantity).then_some(spoken_text)
}

fn read_insertion(input_event: TextEvent<'_>, hour: Instant) -> Option<Insertion> {
    let character = match input_event
        .text
        .filter(|spoken_text| !spoken_text.is_empty())
    {
        // an inline completion inserts the typed character followed by its proposal
        Some(spoken_text) => {
            let first = spoken_text.chars().next();
            Some(first.filter(|c| *c == '\n' || !c.is_control())?)
        }
        None if input_event.length == 1 => None,
        None => return None,
    };
    Some(Insertion {
        hour,
        character,
        item_position: input_event.start,
        beginning_replacement_ns: None,
    })
}

fn read_replacement(
    previous: &ErasureComplete,
    input_event: TextEvent<'_>,
    hour: Instant,
    time_ns: u64,
) -> Option<Insertion> {
    if time_ns.checked_sub(previous.time_ns)? > TIMEOUT_REPLACEMENT_NS
        || previous.source.reference() != input_event.object
    {
        return None;
    }
    let new_item = text_from_the_start(input_event)?;
    let (item_position, character) = character_changed(previous.spoken_text.as_str(), new_item)?;
    Some(Insertion {
        hour,
        character: Some(character),
        item_position,
        beginning_replacement_ns: Some(previous.time_ns),
    })
}

fn character_changed(previous: &str, current_item: &str) -> Option<(i32, char)> {
    let mut bytes_prefix = 0;
    let mut item_position = 0;
    for (before, after) in previous.chars().zip(current_item.chars()) {
        if before != after {
            break;
        }
        bytes_prefix += before.len_utf8();
        item_position += 1;
    }
    let previous = previous.get(bytes_prefix..)?;
    let current_item = current_item.get(bytes_prefix..)?;
    let bytes_suffix = previous
        .chars()
        .rev()
        .zip(current_item.chars().rev())
        .take_while(|(before, after)| before == after)
        .map(|(character, _)| character.len_utf8())
        .sum::<usize>();
    let character =
        a_character(current_item.get(..current_item.len().checked_sub(bytes_suffix)?)?)?;
    Some((item_position, character))
}

fn a_character(spoken_text: &str) -> Option<char> {
    let mut characters = spoken_text.chars();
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
