//! Asks for the word or the sentence that a letter ends, and says it.

use crate::LoopError;
use std::time::Instant;

use crate::applications::RequestText;
use application_layer::{
    known_objects::text_field::{allows_echo, current_object},
    queries::{AskedText, Reply, TextQueries},
    typed_letters::{ConfirmedLetter, FragmentQuestion},
    waiting_speech::Scope,
};
use domain::{ClassAnnouncement, ObjectAddress, ObjectId, TextFixed};
use messages::command_notice::CommandNotice;
use messages::write_reader_text;

use crate::event_loop::{CAPACITY_TEXT, ReaderLoop};

/// The word or the sentence that is asked, and its answer.
pub(in crate::event_loop) struct FragmentEcho {
    search_query: Option<FragmentQuestion>,
    request: RequestText,
    spoken_text: TextFixed<CAPACITY_TEXT>,
    /// The focus whose question ended without an answer, while the user has not been told.
    failed_in: Option<ObjectId>,
}

impl FragmentEcho {
    pub(super) fn new() -> Self {
        Self {
            search_query: None,
            request: RequestText::default(),
            spoken_text: TextFixed::new(),
            failed_in: None,
        }
    }
}

impl ReaderLoop {
    pub(in crate::event_loop) fn request_echo_of_fragment(&mut self, letter: &ConfirmedLetter) {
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
        let piece = &mut self.writing.confirmed.piece;
        (piece.search_query, piece.failed_in) = (Some(next), None);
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
        let sent = self.desk.live.service().start_text(
            &mut piece.request,
            source.sender,
            source.path,
            query.place,
            query.granularity(),
        );
        match sent {
            Ok(()) => query.note_sent(),
            Err(error) if error.lacks_room() && query.can_wait(Instant::now()) => {}
            Err(_) => {
                piece.failed_in = Some(query.focus);
                piece.search_query = None;
            }
        }
    }

    // Say that what was typed could not be read, so that nobody waits for its echo.
    fn tell_unread_echo(&mut self) -> Result<(), LoopError> {
        if let Some(focus) = self.writing.confirmed.piece.failed_in.take()
            && self.focus_current() == Some(focus)
        {
            let notice = CommandNotice::UnreadEcho.text(self.desk.language);
            let class = ClassAnnouncement::AnnouncementPolite;
            self.speak_in(Scope::Echo(focus), notice, class)?;
        }
        Ok(())
    }

    pub(in crate::event_loop) fn advance_echo_of_fragment(&mut self) -> Result<(), LoopError> {
        let Some(search_query) = self.writing.confirmed.piece.search_query else {
            // the question may have been refused as it was sent
            return self.tell_unread_echo();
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
            .desk
            .live
            .service()
            .advance_text(&mut piece.request, &mut piece.spoken_text);
        match current_status {
            Ok(Reply::Pending) => return Ok(()),
            Ok(Reply::Ready(())) => piece.search_query = None,
            Ok(Reply::Unavailable) | Err(_) => {
                self.cancel_echo_of_fragment();
                self.writing.confirmed.piece.failed_in = Some(search_query.focus);
                return self.tell_unread_echo();
            }
        }
        let request = &piece.request;
        let answer = piece.spoken_text.as_str();
        let places_of = |part: &str| request.places_of(part);
        let Some(spoken_text) = search_query.read(answer, request.range_extent(), places_of) else {
            return Ok(());
        };
        self.desk.phrase.clear();
        write_reader_text(&mut self.desk.phrase, spoken_text, self.desk.language)?;
        if self.desk.phrase.is_empty() {
            return Ok(());
        }
        self.say_or_keep_echo(search_query.cause, false, Some(&search_query.source))
    }

    pub(in crate::event_loop) fn cancel_echo_of_fragment(&mut self) {
        let piece = &mut self.writing.confirmed.piece;
        if piece.search_query.take().is_some() {
            self.desk.live.service().cancel_text(&mut piece.request);
            piece.spoken_text.clear();
        }
    }

    // The focus, while its text and the one of the source can be said.
    fn focus_for_echo_of_fragment(&self, source: &ObjectAddress) -> Option<ObjectId> {
        let navigation_target = self.focus_current()?;
        let (bus, file_path) = (self.desk.bus.as_str(), self.desk.path.as_str());
        let allowed = current_object(self.desk.live.service_ref().mirror(), bus, file_path)
            .is_some_and(allows_echo)
            && self.is_text_of_focus(source.as_reference());
        allowed.then_some(navigation_target)
    }
}
