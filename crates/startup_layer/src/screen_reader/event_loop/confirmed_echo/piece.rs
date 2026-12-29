//! Asks for the word or the sentence that a letter ends, and says it.

use std::error::Error;
use std::time::Instant;

use application_layer::typed_letters::{ConfirmedLetter, FragmentQuestion};
use domain::{ClassAnnouncement, ObjectAddress, ObjectId, TextFixed};
use infrastructure_atspi::service::{RequestText, StateText};
use messages::command_notice::CommandNotice;
use messages::write_reader_text;

use crate::screen_reader::event_loop::{
    CAPACITY_TEXT, ReaderLoop, batch::object_of_mirror, reverberation::allows_echo,
};
use application_layer::waiting_speech::Scope;

/// The word or the sentence that is asked, and its answer.
pub(in crate::screen_reader::event_loop) struct FragmentEcho {
    search_query: Option<FragmentQuestion>,
    request: RequestText,
    spoken_text: TextFixed<CAPACITY_TEXT>,
    /// The last question ended without an answer, and the user has not been told.
    has_failed: bool,
}

impl FragmentEcho {
    pub(super) fn new() -> Self {
        Self {
            search_query: None,
            request: RequestText::new(),
            spoken_text: TextFixed::new(),
            has_failed: false,
        }
    }
}

impl ReaderLoop {
    pub(in crate::screen_reader::event_loop) fn request_echo_of_fragment(
        &mut self,
        letter: &ConfirmedLetter,
    ) {
        let focus = || self.focus_for_echo_of_fragment(&letter.source);
        let Some(next) = FragmentQuestion::after(self.writing.mode, letter, Instant::now(), focus)
        else {
            return;
        };
        if let Some(question) = &mut self.writing.confirmed.piece.search_query
            && question.takes(&next)
        {
            return;
        }
        self.cancel_echo_of_fragment();
        self.writing.confirmed.piece.search_query = Some(next);
        self.send_echo_of_fragment();
    }

    // Ask for the text of the piece. Without room for the question it waits, because no other event
    // would ask it.
    fn send_echo_of_fragment(&mut self) {
        let piece = &mut self.writing.confirmed.piece;
        let Some(query) = &mut piece.search_query else {
            return;
        };
        let source = query.source.as_reference();
        let sent = self.live.service().start_text(
            &mut piece.request,
            source.sender,
            source.file_path,
            query.place,
            query.granularity(),
        );
        match sent {
            Ok(()) => query.note_sent(),
            Err(error) if error.lacks_room() && query.can_wait(Instant::now()) => {}
            Err(_) => {
                piece.search_query = None;
                piece.has_failed = true;
            }
        }
    }

    // Say that what was typed could not be read, so that nobody waits for its echo.
    fn tell_unread_echo(&mut self) -> Result<(), Box<dyn Error>> {
        if std::mem::take(&mut self.writing.confirmed.piece.has_failed)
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
        let Some(search_query) = self.writing.confirmed.piece.search_query else {
            return Ok(());
        };
        let focus = self.focus_for_echo_of_fragment(&search_query.source);
        if focus != Some(search_query.focus) {
            self.cancel_echo_of_fragment();
            return Ok(());
        }
        if search_query.is_unsent() {
            self.send_echo_of_fragment();
            return self.tell_unread_echo();
        }
        let piece = &mut self.writing.confirmed.piece;
        let current_status = self
            .live
            .service()
            .advance_text(&mut piece.request, &mut piece.spoken_text);
        match current_status {
            Ok(StateText::InProgress) => return Ok(()),
            Ok(StateText::Completed) => piece.search_query = None,
            Ok(StateText::Unsuccessful) | Err(_) => {
                self.cancel_echo_of_fragment();
                self.writing.confirmed.piece.has_failed = true;
                return self.tell_unread_echo();
            }
        }
        let request = &piece.request;
        let answer = piece.spoken_text.as_str();
        let places_of = |part: &str| request.places_of(part);
        let Some(spoken_text) = search_query.read(answer, request.range_extent(), places_of) else {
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
        let piece = &mut self.writing.confirmed.piece;
        if piece.search_query.take().is_some() {
            self.live.service().cancel_text(&mut piece.request);
            piece.spoken_text.clear();
        }
    }

    // The focus, while its text and the one of the source can be said.
    fn focus_for_echo_of_fragment(&self, source: &ObjectAddress) -> Option<ObjectId> {
        let navigation_target = self.focus_current()?;
        let (bus, file_path) = (self.bus.as_str(), self.file_path.as_str());
        let allowed = object_of_mirror(self.live.service_ref(), bus, file_path)
            .is_some_and(allows_echo)
            && self.is_text_of_focus(source.as_reference());
        allowed.then_some(navigation_target)
    }
}
