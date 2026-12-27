//! Reads the size and position of the focus in its window.

use std::error::Error;

use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::service::{RequestExtents, ServiceMirror, StateExtents};
use messages::window_title::write_size_position;

use super::super::ReaderLoop;
use super::super::relations::Destination;

/// the rectangle requested from the bus and the cause of the request.
pub(in super::super) struct ExtentsRequest {
    request: RequestExtents,
    /// The control whose place was asked.
    source: Option<Destination>,
    cause: Option<u32>,
}

impl ExtentsRequest {
    pub(in super::super) fn new_item() -> Self {
        Self {
            request: RequestExtents::new_item(),
            source: None,
            cause: None,
        }
    }

    // Leave the question without an answer.
    pub(super) fn cancel(&mut self, service: &mut ServiceMirror) {
        if self.cause.take().is_some() {
            service.cancel_extents(&mut self.request);
        }
    }
}

impl ReaderLoop {
    /// requests the focus rectangle in its window's coordinates (f20.005).
    pub(super) fn say_size_position(&mut self) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let accessible_object = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        let request = &mut self.commands.extents.request;
        if self
            .live
            .service()
            .start_extents(request, accessible_object)
            .is_ok()
        {
            self.commands.extents.source = self.focus_destination();
            self.commands.extents.cause = Some(cause);
            return Ok(());
        }
        self.say_extents(None, cause)
    }

    pub(in super::super) fn focus_destination(&self) -> Option<Destination> {
        Destination::desde(ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        })
    }

    /// collects the rectangle without blocking and says it when it arrives.
    pub(super) fn advance_size_position(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(cause) = self.commands.extents.cause else {
            return Ok(());
        };
        if self.commands.extents.source != self.focus_destination() {
            self.commands.extents.cancel(self.live.service());
            return Ok(());
        }
        let extents = match self
            .live
            .service()
            .advance_extents(&mut self.commands.extents.request)
        {
            Ok(StateExtents::InProgress) => return Ok(()),
            Ok(StateExtents::Completed(extents)) => {
                Some((extents.x, extents.y, extents.width, extents.height))
            }
            Ok(StateExtents::Unsuccessful) | Err(_) => None,
        };
        self.commands.extents.cause = None;
        self.say_extents(extents, cause)
    }

    fn say_extents(
        &mut self,
        extents: Option<(i32, i32, i32, i32)>,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        self.phrase.clear();
        // the fixed buffer never returns an error
        let _ = write_size_position(&mut self.phrase, extents, self.voice.language());
        self.say_response_command(cause)
    }
}
