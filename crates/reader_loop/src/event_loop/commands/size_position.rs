//! Reads the size and position of the focus in its window.

use crate::applications::AppQueries;
use crate::applications::RequestExtents;
use application_layer::queries::{ExtentsQueries, Reply};
use domain::{ObjectAddress, ReferenceObject};
use messages::window_title::write_size_position;

use super::super::desk::{Answer, Desk};

/// the rectangle requested from the bus and the cause of the request.
pub(in super::super) struct ExtentsRequest {
    request: RequestExtents,
    /// The control whose place was asked.
    source: Option<ObjectAddress>,
    cause: Option<u32>,
}

impl ExtentsRequest {
    pub(in super::super) fn new() -> Self {
        Self {
            request: RequestExtents::default(),
            source: None,
            cause: None,
        }
    }

    // Leave the question without an answer.
    pub(super) fn cancel(&mut self, service: &mut AppQueries) {
        if self.cause.take().is_some() {
            service.cancel_extents(&mut self.request);
        }
    }
}

impl ExtentsRequest {
    /// requests the focus rectangle in its window's coordinates (f20.005).
    pub(super) fn ask(&mut self, desk: &mut Desk) -> Answer {
        let cause = desk.new_cause();
        let accessible_object = ReferenceObject {
            sender: desk.bus.as_str(),
            path: desk.path.as_str(),
        };
        let request = &mut self.request;
        if desk
            .live
            .service()
            .start_extents(request, accessible_object)
            .is_ok()
        {
            self.source = desk.focus_address();
            self.cause = Some(cause);
            return Answer::Nothing;
        }
        say_extents(desk, None, cause)
    }

    /// collects the rectangle without blocking and says it when it arrives.
    pub(super) fn advance(&mut self, desk: &mut Desk) -> Answer {
        let Some(cause) = self.cause else {
            return Answer::Nothing;
        };
        if self.source != desk.focus_address() {
            self.cancel(desk.live.service());
            return Answer::Nothing;
        }
        let extents = match desk.live.service().advance_extents(&mut self.request) {
            Ok(Reply::Pending) => return Answer::Nothing,
            Ok(Reply::Ready(extents)) => {
                Some((extents.x, extents.y, extents.width, extents.height))
            }
            Ok(Reply::Unavailable) | Err(_) => None,
        };
        self.cause = None;
        say_extents(desk, extents, cause)
    }
}

fn say_extents(desk: &mut Desk, extents: Option<(i32, i32, i32, i32)>, cause: u32) -> Answer {
    desk.phrase.clear();
    // the fixed buffer never returns an error
    let _ = write_size_position(&mut desk.phrase, extents, desk.language);
    Answer::Phrase(cause)
}
