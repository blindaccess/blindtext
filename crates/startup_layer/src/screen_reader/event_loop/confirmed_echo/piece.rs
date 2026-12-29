use std::error::Error;
use std::time::{Duration, Instant};

use domain::{ClassAnnouncement, EchoMode, ObjectId, TextFixed};
use infrastructure_atspi::service::{RequestText, StateText, TextGranularity};
use messages::command_notice::CommandNotice;
use messages::write_reader_text;

use super::{Destination, EchoVerified};
use crate::screen_reader::event_loop::source_items::unsaid::Scope;
use crate::screen_reader::event_loop::{
    CAPACITY_TEXT, ReaderLoop, batch::object_of_mirror, reverberation::allows_echo,
};

/// How long a question waits for a place among those in flight.
const LONGEST_WAIT: Duration = Duration::from_secs(1);

#[derive(Clone, Copy)]
enum Unit {
    Word,
    Sentence,
}

impl Unit {
    fn of_insertion(operation_mode: EchoMode, character: char) -> Option<Self> {
        match operation_mode {
            EchoMode::Word if separates_word(character) => Some(Self::Word),
            EchoMode::Sentence if character.is_whitespace() => Some(Self::Sentence),
            _ => None,
        }
    }

    const fn granularity(self) -> TextGranularity {
        match self {
            Self::Word => TextGranularity::Word,
            Self::Sentence => TextGranularity::Sentence,
        }
    }

    fn ends_in(self, character: char) -> bool {
        match self {
            Self::Word => !separates_word(character),
            Self::Sentence => matches!(character, '.' | '!' | '?' | '…'),
        }
    }
}

fn separates_word(character: char) -> bool {
    character.is_whitespace() || matches!(character, '.' | ',' | ';' | ':' | '!' | '?' | '…')
}

#[derive(Clone, Copy)]
struct Query {
    navigation_target: ObjectId,
    /// Whose text it is, which may be a paragraph inside the focus.
    source: Destination,
    cause: u32,
    displacement: i32,
    /// The place after the last separator that came behind the piece.
    end: i32,
    unit: Unit,
    /// Until when the question can still be sent, if it has not been sent yet.
    unsent: Option<Instant>,
}

impl Query {
    // Tell whether a separator at this place comes right behind the ones of this query.
    fn goes_on(&self, source: &Destination, place: i32) -> bool {
        self.source == *source && self.end == place
    }
}

pub(in crate::screen_reader::event_loop) struct EchoOfFragment {
    search_query: Option<Query>,
    request: RequestText,
    spoken_text: TextFixed<CAPACITY_TEXT>,
    /// The last question ended without an answer, and the user has not been told.
    has_failed: bool,
}

impl EchoOfFragment {
    pub(super) fn new_item() -> Self {
        Self {
            search_query: None,
            request: RequestText::new_item(),
            spoken_text: TextFixed::new_item(),
            has_failed: false,
        }
    }
}

impl ReaderLoop {
    pub(in crate::screen_reader::event_loop) fn request_echo_of_fragment(
        &mut self,
        reverberation: &EchoVerified,
    ) {
        let Some(unit) = Unit::of_insertion(self.reverberation, reverberation.character) else {
            return;
        };
        let Some(displacement) = reverberation
            .item_position
            .checked_sub(1)
            .filter(|input_value| *input_value >= 0)
        else {
            return;
        };
        let source = reverberation.source;
        let Some(navigation_target) = self.focus_for_echo_of_fragment(&source) else {
            return;
        };
        // the space after a comma ends the same word, which is still on its way
        let end = reverberation.item_position.saturating_add(1);
        if let Some(query) = &mut self.confirmed_echo.piece.search_query
            && query.goes_on(&source, reverberation.item_position)
        {
            query.end = end;
            return;
        }
        self.cancel_echo_of_fragment();
        self.confirmed_echo.piece.search_query = Some(Query {
            navigation_target,
            source,
            cause: reverberation.cause,
            displacement,
            end,
            unit,
            unsent: Some(Instant::now() + LONGEST_WAIT),
        });
        self.send_echo_of_fragment();
    }

    // Ask for the text of the piece. Without room for the question it waits, because no other event
    // would ask it.
    fn send_echo_of_fragment(&mut self) {
        let piece = &mut self.confirmed_echo.piece;
        let Some(query) = &mut piece.search_query else {
            return;
        };
        let sent = self.live.service().start_text(
            &mut piece.request,
            query.source.bus.as_str(),
            query.source.file_path.as_str(),
            query.displacement,
            query.unit.granularity(),
        );
        match sent {
            Ok(()) => query.unsent = None,
            Err(error)
                if error.lacks_room()
                    && query.unsent.is_some_and(|until| Instant::now() < until) => {}
            Err(_) => {
                piece.search_query = None;
                piece.has_failed = true;
            }
        }
    }

    // Say that what was typed could not be read, so that nobody waits for its echo.
    fn tell_unread_echo(&mut self) -> Result<(), Box<dyn Error>> {
        if std::mem::take(&mut self.confirmed_echo.piece.has_failed)
            && let Some(focus) = self.focus_current()
        {
            let notice = CommandNotice::UnreadEcho.text(self.voice.language());
            let class = ClassAnnouncement::AnnouncementPolite;
            self.speak_in(Scope::Echo(focus), notice, class)?;
        }
        Ok(())
    }

    pub(in crate::screen_reader::event_loop) fn advance_echo_of_fragment(
        &mut self,
    ) -> Result<(), Box<dyn Error>> {
        let Some(search_query) = self.confirmed_echo.piece.search_query else {
            return Ok(());
        };
        let focus = self.focus_for_echo_of_fragment(&search_query.source);
        if focus != Some(search_query.navigation_target) {
            self.cancel_echo_of_fragment();
            return Ok(());
        }
        if search_query.unsent.is_some() {
            self.send_echo_of_fragment();
            return self.tell_unread_echo();
        }
        let piece = &mut self.confirmed_echo.piece;
        let current_status = self
            .live
            .service()
            .advance_text(&mut piece.request, &mut piece.spoken_text);
        match current_status {
            Ok(StateText::InProgress) => return Ok(()),
            Ok(StateText::Completed) => piece.search_query = None,
            Ok(StateText::Unsuccessful) | Err(_) => {
                self.cancel_echo_of_fragment();
                self.confirmed_echo.piece.has_failed = true;
                return self.tell_unread_echo();
            }
        }
        let Some(spoken_text) = read_fragment(
            piece.spoken_text.as_str(),
            piece.request.range_extent(),
            search_query.displacement,
            (search_query.unit, |part| piece.request.places_of(part)),
        ) else {
            return Ok(());
        };
        self.phrase.clear();
        write_reader_text(&mut self.phrase, spoken_text, self.voice.language())?;
        if self.phrase.is_empty() {
            return Ok(());
        }
        self.say_or_keep_echo(search_query.cause, false)
    }

    pub(in crate::screen_reader::event_loop) fn cancel_echo_of_fragment(&mut self) {
        let piece = &mut self.confirmed_echo.piece;
        if piece.search_query.take().is_some() {
            self.live.service().cancel_text(&mut piece.request);
            piece.spoken_text.clear();
        }
    }

    // The focus, while its text and the one of the source can be said.
    fn focus_for_echo_of_fragment(&self, source: &Destination) -> Option<ObjectId> {
        let navigation_target = self.focus_current()?;
        let (bus, file_path) = (self.bus.as_str(), self.file_path.as_str());
        let allowed = object_of_mirror(self.live.service_ref(), bus, file_path)
            .is_some_and(allows_echo)
            && self.is_text_of_focus(source.reference());
        allowed.then_some(navigation_target)
    }
}

fn read_fragment(
    spoken_text: &str,
    (startup_state, end_point): (i32, i32),
    displacement: i32,
    (unit, places_of): (Unit, impl Fn(&str) -> usize),
) -> Option<&str> {
    if startup_state < 0 || !(startup_state..end_point).contains(&displacement) {
        return None;
    }
    let comparative_relation = usize::try_from(displacement - startup_state).ok()?;
    // an application may count some characters as two places
    let mut place = 0;
    let (byte, character) = spoken_text.char_indices().find(|(byte, character)| {
        let is_there = place == comparative_relation;
        place += places_of(&spoken_text[*byte..byte + character.len_utf8()]);
        is_there
    })?;
    if !unit.ends_in(character) {
        return None;
    }
    let name_prefix = spoken_text.get(..byte + character.len_utf8())?.trim();
    name_prefix
        .chars()
        .any(char::is_alphanumeric)
        .then_some(name_prefix)
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // An application that counts characters.
    fn one_place(text: &str) -> usize {
        text.chars().count()
    }

    // A character that takes two places does not move the end of the sentence.
    #[test]
    fn a_sentence_with_an_emoji_is_read_whole() {
        for (range, place, places_of) in [
            (
                (0, 8),
                6,
                (|text| text.encode_utf16().count()) as fn(&str) -> usize,
            ),
            ((0, 7), 5, one_place),
        ] {
            let read = read_fragment("Hola😀. ", range, place, (Unit::Sentence, places_of));
            assert_eq!(read, Some("Hola😀."));
        }
    }

    #[test]
    fn short_word_is_measured_in_offsets_not_bytes() {
        assert_eq!(
            read_fragment("niño siguiente", (10, 24), 13, (Unit::Word, one_place)),
            Some("niño")
        );
        assert!(read_fragment("niño ", (10, 15), 14, (Unit::Word, one_place)).is_none());
    }

    // The comma of "hola, " asks for the word, and its space must not leave it without an answer.
    #[test]
    fn separators_in_a_row_keep_the_same_word() {
        let query = Query {
            navigation_target: ObjectId::new_item(1).unwrap(),
            source: Destination::new_item(),
            cause: 1,
            displacement: 3,
            end: 5,
            unit: Unit::Word,
            unsent: None,
        };
        assert!(query.goes_on(&Destination::new_item(), 5));
        assert!(!query.goes_on(&Destination::new_item(), 9));
        let mut other = Destination::new_item();
        std::fmt::Write::write_str(&mut other.bus, ":1.7").unwrap();
        assert!(!query.goes_on(&other, 5));
    }

    #[test]
    fn sentence_requires_punctuation_before_space() {
        assert_eq!(
            read_fragment("¿Sí? Después.", (0, 13), 3, (Unit::Sentence, one_place)),
            Some("¿Sí?")
        );
        assert!(read_fragment("¿Sí? Después.", (0, 13), 7, (Unit::Sentence, one_place)).is_none());
    }
}
