//! The name that another object gives to the focus, and the question about it.

use infrastructure_atspi::service::{RelatedNameState, RequestNameRelated, ServiceMirror};

use super::{Destination, TextContent};

pub(super) struct SourceState {
    request: RequestNameRelated,
    pub(super) spoken_text: TextContent,
    pub(super) pending: bool,
}

impl SourceState {
    pub(super) fn new_instance() -> Self {
        Self {
            request: RequestNameRelated::new_item(),
            spoken_text: TextContent::new_item(),
            pending: false,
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
        self.pending = service
            .start_name_related(
                &mut self.request,
                destination.bus.as_str(),
                destination.file_path.as_str(),
            )
            .is_ok();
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
        match service.advance_name_related(&mut self.request, &mut self.spoken_text) {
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
        }
    }

    pub(super) fn spoken_text(&self) -> Option<&str> {
        let spoken_text = self.spoken_text.as_str().trim();
        (!spoken_text.is_empty()).then_some(spoken_text)
    }
}
