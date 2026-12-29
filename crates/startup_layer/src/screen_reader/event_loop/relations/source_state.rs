//! The name that another object gives to the focus, and the question about it.

use infrastructure_atspi::service::{
    ErrorService, RelatedNameState, RequestNameRelated, ServiceMirror,
};

use super::{Destination, TextContent};

pub(super) struct SourceState {
    request: RequestNameRelated,
    pub(super) spoken_text: TextContent,
    pub(super) pending: bool,
    /// The object of the text, while the question about it has no room.
    waiting: Option<Destination>,
    place: Option<Destination>,
}

impl SourceState {
    pub(super) fn new_instance() -> Self {
        Self {
            request: RequestNameRelated::new_item(),
            spoken_text: TextContent::new_item(),
            pending: false,
            waiting: None,
            place: None,
        }
    }

    pub(super) fn launch(
        &mut self,
        service: &mut ServiceMirror,
        destination: Option<&Destination>,
    ) {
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
    fn ask(&mut self, service: &mut ServiceMirror, destination: &Destination) {
        let sent = service.start_name_related(
            &mut self.request,
            destination.bus.as_str(),
            destination.file_path.as_str(),
        );
        let lacks_room = sent.as_ref().is_err_and(ErrorService::lacks_room);
        self.waiting = lacks_room.then_some(*destination);
        self.pending = sent.is_ok() || lacks_room;
    }

    pub(super) fn read_mirror(
        &mut self,
        service: &mut ServiceMirror,
        destination: &Destination,
    ) -> bool {
        let source = destination.reference();
        service.known_name_related(&mut self.request, source, &mut self.spoken_text)
    }

    // Leave a text whose object may be private by now.
    pub(super) fn leave_private(&mut self, service: &ServiceMirror) {
        if !self.spoken_text.is_empty() && !service.is_related_public(&self.request) {
            self.spoken_text.clear();
        }
    }

    pub(super) fn move_ahead(&mut self, service: &mut ServiceMirror) {
        if !self.pending {
            return;
        }
        if let Some(destination) = self.waiting.take() {
            self.ask(service, &destination);
            return;
        }
        match service.advance_name_related(&mut self.request, &mut self.spoken_text) {
            // the role came, and there was no room to ask for the name
            Err(refusal) if refusal.lacks_room() => self.waiting = self.place,
            Ok(RelatedNameState::InProgress) => {}
            Ok(RelatedNameState::Completed) => self.pending = false,
            Ok(RelatedNameState::Unsuccessful) | Err(_) => {
                self.spoken_text.clear();
                self.cancel(service);
            }
        }
    }

    pub(super) fn cancel(&mut self, service: &mut ServiceMirror) {
        if self.pending {
            service.cancel_name_related(&mut self.request);
            self.pending = false;
            self.waiting = None;
        }
    }

    pub(super) fn spoken_text(&self) -> Option<&str> {
        let spoken_text = self.spoken_text.as_str().trim();
        (!spoken_text.is_empty()).then_some(spoken_text)
    }
}
