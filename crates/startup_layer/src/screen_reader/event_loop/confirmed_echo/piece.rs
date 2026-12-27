use std::error::Error;

use domain::{EchoMode, ObjectId, TextFixed};
use infrastructure_atspi::service::{RequestText, StateText, TextGranularity};
use messages::write_reader_text;

use super::{Destination, EchoVerified};
use crate::screen_reader::event_loop::{
    CAPACITY_TEXT, ReaderLoop, batch::object_of_mirror, reverberation::allows_echo,
};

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
    unit: Unit,
}

pub(in crate::screen_reader::event_loop) struct EchoOfFragment {
    search_query: Option<Query>,
    request: RequestText,
    spoken_text: TextFixed<CAPACITY_TEXT>,
}

impl EchoOfFragment {
    pub(super) fn new_item() -> Self {
        Self {
            search_query: None,
            request: RequestText::new_item(),
            spoken_text: TextFixed::new_item(),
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
        self.cancel_echo_of_fragment();
        let piece = &mut self.confirmed_echo.piece;
        let initialized = self.live.service().start_text(
            &mut piece.request,
            source.bus.as_str(),
            source.file_path.as_str(),
            displacement,
            unit.granularity(),
        );
        if initialized.is_ok() {
            piece.search_query = Some(Query {
                navigation_target,
                source,
                cause: reverberation.cause,
                displacement,
                unit,
            });
        }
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
                return Ok(());
            }
        }
        let Some(spoken_text) = read_fragment(
            piece.spoken_text.as_str(),
            piece.request.range_extent(),
            search_query.displacement,
            search_query.unit,
        ) else {
            return Ok(());
        };
        self.phrase.clear();
        write_reader_text(&mut self.phrase, spoken_text, self.voice.language())?;
        if !self.phrase.is_empty() {
            self.say_echo_phrase(search_query.cause, None)?;
        }
        Ok(())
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
    unit: Unit,
) -> Option<&str> {
    if startup_state < 0 || !(startup_state..end_point).contains(&displacement) {
        return None;
    }
    let comparative_relation = usize::try_from(displacement - startup_state).ok()?;
    let (byte, character) = spoken_text.char_indices().nth(comparative_relation)?;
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

    #[test]
    fn short_word_is_measured_in_offsets_not_bytes() {
        assert_eq!(
            read_fragment("niño siguiente", (10, 24), 13, Unit::Word),
            Some("niño")
        );
        assert!(read_fragment("niño ", (10, 15), 14, Unit::Word).is_none());
    }

    #[test]
    fn sentence_requires_punctuation_before_space() {
        assert_eq!(
            read_fragment("¿Sí? Después.", (0, 13), 3, Unit::Sentence),
            Some("¿Sí?")
        );
        assert!(read_fragment("¿Sí? Después.", (0, 13), 7, Unit::Sentence).is_none());
    }
}
