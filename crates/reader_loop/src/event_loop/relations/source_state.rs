//! The name that another object gives to the focus, and the question about it.

use crate::applications::AppQueries;
use crate::applications::RequestNameRelated;
use application_layer::queries::{NameQueries, QueryRefusal, Reply};
use domain::{ObjectAddress, say_if_cut};
use messages::language::SessionLanguage;
use messages::screen_reader::name_cut;

use super::TextContent;

pub(super) struct SourceState {
    request: RequestNameRelated,
    pub(super) text: TextContent,
    pub(super) pending: bool,
    /// The object of the text, while the question about it has no room.
    waiting: Option<ObjectAddress>,
    place: Option<ObjectAddress>,
}

impl SourceState {
    pub(super) fn new() -> Self {
        Self {
            request: RequestNameRelated::default(),
            text: TextContent::new(),
            pending: false,
            waiting: None,
            place: None,
        }
    }

    pub(super) fn launch(&mut self, service: &mut AppQueries, destination: Option<&ObjectAddress>) {
        let Some(destination) = destination else {
            return;
        };
        if self.read_mirror(service, destination) {
            return;
        }
        self.place = Some(*destination);
        self.ask(service, destination);
    }

    // Send the question, or leave it for when there is room.
    fn ask(&mut self, service: &mut AppQueries, destination: &ObjectAddress) {
        let source = destination.as_reference();
        let sent = service.start_name_related(&mut self.request, source.sender, source.path);
        let lacks_room = sent.as_ref().is_err_and(QueryRefusal::lacks_room);
        self.waiting = lacks_room.then_some(*destination);
        self.pending = sent.is_ok() || lacks_room;
    }

    pub(super) fn read_mirror(
        &mut self,
        service: &mut AppQueries,
        destination: &ObjectAddress,
    ) -> bool {
        let source = destination.as_reference();
        service.known_name_related(&mut self.request, source, &mut self.text)
    }

    // Leave a text whose object may be private by now, and tell if something of it is missing.
    pub(super) fn leave_private(&mut self, service: &AppQueries, language: SessionLanguage) {
        if !self.text.is_empty() && !service.is_related_public(&self.request) {
            self.text.clear();
        }
        say_if_cut(&mut self.text, name_cut(language));
    }

    pub(super) fn move_ahead(&mut self, service: &mut AppQueries) {
        if !self.pending {
            return;
        }
        if let Some(destination) = self.waiting.take() {
            self.ask(service, &destination);
            return;
        }
        match service.advance_name_related(&mut self.request, &mut self.text) {
            // the role came, and there was no room to ask for the name
            Err(refusal) if refusal.lacks_room() => self.waiting = self.place,
            Ok(Reply::Pending) => {}
            Ok(Reply::Ready(())) => self.pending = false,
            Ok(Reply::Unavailable) | Err(_) => {
                self.text.clear();
                self.cancel(service);
            }
        }
    }

    pub(super) fn cancel(&mut self, service: &mut AppQueries) {
        if self.pending {
            service.cancel_name_related(&mut self.request);
            self.pending = false;
            self.waiting = None;
        }
    }

    pub(super) fn text(&self) -> Option<&str> {
        let text = self.text.as_str().trim();
        (!text.is_empty()).then_some(text)
    }
}

#[cfg(test)]
mod test_suite {
    use std::fmt::Write as _;

    use super::*;

    // A number at the end of a text that does not fit is left out whole, and the user hears it.
    #[test]
    fn a_cut_text_never_ends_in_half_a_number() {
        let words = "word ".repeat(50);
        let mut text = TextContent::new();
        write!(text, "{words}1234567890").unwrap();
        say_if_cut(&mut text, name_cut(SessionLanguage::English));
        assert!(
            !text
                .as_str()
                .contains(|letter: char| letter.is_ascii_digit())
        );
        assert!(text.as_str().ends_with("word, there is more text"));
    }
}
