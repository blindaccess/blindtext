//! A text request for the focused object (f11.012): only one in flight, without blocking the loop.
//!
//! `Text.GetStringAtOffset(offset, granularity)` requests the character, word or line surrounding
//! the cursor. The request goes out over the same session and the same mechanism as the focus batch
//! — the application's direct connection if there is one — and is collected without waiting, on
//! each turn of the loop. The text is copied into a fixed caller buffer; what does not fit is
//! truncated at a character boundary and marked.

use application_layer::queries::{AskedText, QueryRefusal, Reply, TextQueries};
use std::time::Instant;

use domain::{ObjectId, TextFixed, TextGranularity};
use infrastructure_dbus::EndRequest;

use crate::session::{BatchInFlight, RequestBatch, SessionBus};

mod copying;
mod query;

use self::copying::copy_text;
use self::query::QueryText;
use super::selection_text::walk::width;
use super::{PATIENT_TIMEOUT, character_attributes::read_position, requests::session_for};
use crate::service::{ServiceMirror, connections::DirectConnectionId};

/// The value of the at-spi enumeration.
const fn wire_value(granularity: TextGranularity) -> u32 {
    match granularity {
        TextGranularity::Character => 0,
        TextGranularity::Word => 1,
        TextGranularity::Sentence => 2,
        TextGranularity::Line => 3,
    }
}

/// A text request in flight. The last movement wins: whoever requests again cancels the previous
/// one before building their own. The same object is reused movement to movement, so requesting
/// does not reserve memory after the first one.
pub struct RequestText {
    batch: BatchInFlight,
    /// Identity of the direct connection used, if any.
    straight: Option<DirectConnectionId>,
    /// The object that was asked, to ask it again through the bus.
    source: Option<ObjectId>,
    upper_bound: Instant,
    active_state: bool,
    /// The time passed without an answer, which is not a refusal.
    unanswered: bool,
    search_query: QueryText,
    /// Offset where the received text begins.
    startup_state: i32,
    /// offset where it ends.
    end_point: i32,
    /// The application counts the characters outside the basic plane, such as an emoji, as two.
    is_wide: bool,
}

impl Default for RequestText {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestText {
    /// Empty request, with its storage ready to be reused.
    #[must_use]
    pub fn new() -> Self {
        Self {
            batch: BatchInFlight::new(),
            straight: None,
            source: None,
            upper_bound: Instant::now(),
            active_state: false,
            unanswered: false,
            search_query: QueryText::Fragment(0, TextGranularity::Character),
            startup_state: 0,
            end_point: 0,
            is_wide: false,
        }
    }

    /// Whether the application counts some characters of the received text as two places. The text that was kept
    /// may be only its beginning.
    #[must_use]
    pub const fn is_wide(&self) -> bool {
        self.is_wide
    }
}

/// What the answers of a turn brought.
#[derive(Default)]
struct ReceivedText {
    /// The limits of the text, if it came.
    range_extent: Option<(i32, i32)>,
    /// What to ask now that the place of the cursor is known.
    fragment: Option<QueryText>,
    failed: bool,
    /// Its time was over in the connection.
    expired: bool,
}

impl ReceivedText {
    // What the only answer of a question means. One that cannot be read is not an answer, and the
    // application may give a better one.
    const fn end(&self, request: &mut RequestText) -> Reply {
        request.active_state = false;
        request.unanswered = self.range_extent.is_none() && !self.failed;
        if self.range_extent.is_some() {
            Reply::Ready(())
        } else {
            Reply::Unavailable
        }
    }
}

impl AskedText for RequestText {
    fn is_unanswered(&self) -> bool {
        self.unanswered
    }

    fn places_of(&self, text: &str) -> usize {
        text.chars().map(|it| width(it, self.is_wide)).sum()
    }

    fn active_state(&self) -> bool {
        self.active_state
    }

    fn offset(&self) -> i32 {
        match self.search_query {
            QueryText::Fragment(offset, _)
            | QueryText::CharacterLiteral(offset)
            | QueryText::Between(offset, _) => offset,
            QueryText::AtCaret(_) | QueryText::Whole => 0,
        }
    }

    fn known_offset(&self) -> Option<i32> {
        match self.search_query {
            QueryText::AtCaret(_) => None,
            _ => Some(self.offset()),
        }
    }

    fn range_extent(&self) -> (i32, i32) {
        (self.startup_state, self.end_point)
    }
}

impl TextQueries for ServiceMirror {
    type Question = RequestText;

    fn start_text(
        &mut self,
        request: &mut RequestText,
        bus: &str,
        file_path: &str,
        offset: i32,
        granularity: TextGranularity,
    ) -> Result<(), QueryRefusal> {
        self.start_request_text(
            request,
            bus,
            file_path,
            QueryText::Fragment(offset, granularity),
        )
    }

    fn start_text_at_caret(
        &mut self,
        request: &mut RequestText,
        source: domain::ReferenceObject<'_>,
        granularity: TextGranularity,
    ) -> Result<(), QueryRefusal> {
        let search_query = QueryText::AtCaret(granularity);
        self.start_request_text(request, source.sender, source.path, search_query)
    }

    fn start_character_literal(
        &mut self,
        request: &mut RequestText,
        bus: &str,
        file_path: &str,
        offset: i32,
    ) -> Result<(), QueryRefusal> {
        self.start_request_text(request, bus, file_path, QueryText::CharacterLiteral(offset))
    }

    fn start_text_range(
        &mut self,
        request: &mut RequestText,
        source: domain::ReferenceObject<'_>,
        range: std::ops::Range<i32>,
    ) -> Result<(), QueryRefusal> {
        let search_query = QueryText::Between(range.start, range.end);
        self.start_request_text(request, source.sender, source.path, search_query)
    }

    fn start_whole_text(
        &mut self,
        request: &mut RequestText,
        source: domain::ReferenceObject<'_>,
    ) -> Result<(), QueryRefusal> {
        self.start_request_text(request, source.sender, source.path, QueryText::Whole)
    }

    fn advance_text<const N: usize>(
        &mut self,
        request: &mut RequestText,
        destination: &mut TextFixed<N>,
    ) -> Result<Reply, QueryRefusal> {
        let mut received = self.receive_text(request, destination)?;
        if let Some(fragment) = received.fragment {
            if self.ask_fragment(request, fragment) {
                return Ok(Reply::Pending);
            }
            received.failed = true;
        }
        (request.startup_state, request.end_point) = received.range_extent.unwrap_or_default();
        if received.failed && request.straight.is_some() {
            return Ok(self.ask_through_the_bus(request));
        }
        if received.expired {
            request.active_state = false;
            request.unanswered = true;
            return Ok(Reply::Unavailable);
        }
        if request.batch.completed_record(1) {
            return Ok(received.end(request));
        }
        if Instant::now() > request.upper_bound {
            self.cancel_text(request);
            request.unanswered = true;
            return Ok(Reply::Unavailable);
        }
        Ok(Reply::Pending)
    }

    fn cancel_text(&mut self, request: &mut RequestText) {
        if !request.active_state {
            return;
        }
        request.active_state = false;
        if let Some(session) = session_for(&mut self.bus, &mut self.direct_routes, request.straight)
        {
            session.cancel_batch(&mut request.batch);
        }
    }
}

impl ServiceMirror {
    fn start_request_text(
        &mut self,
        request: &mut RequestText,
        bus: &str,
        file_path: &str,
        search_query: QueryText,
    ) -> Result<(), QueryRefusal> {
        if self.mirror.application_layer(bus).is_none() {
            return Err(accessible_mirror::ErrorMirror::ApplicationUnknown.into());
        }
        // the question before may still hold its place in the connection
        self.cancel_text(request);
        let straight = self.id_direct(bus);
        let session = session_for(&mut self.bus, &mut self.direct_routes, straight).ok_or(
            crate::session::ErrorSession::WithoutResponse(EndRequest::ClosedState),
        )?;
        request.search_query = search_query;
        send(session, request, bus, file_path)?;
        request.straight = straight;
        request.source = self.mirror.id_of(bus, file_path);
        Ok(())
    }

    // Continue with the fragment once the application has said where its cursor is.
    fn ask_fragment(&mut self, request: &mut RequestText, search_query: QueryText) -> bool {
        request.search_query = search_query;
        let source = request.source.and_then(|id| self.mirror.reference(id));
        let session = session_for(&mut self.bus, &mut self.direct_routes, request.straight);
        source
            .zip(session)
            .is_some_and(|((bus, path), session)| send(session, request, bus, path).is_ok())
    }

    // A reply that is too long for a direct connection fits in the one of the bus. Without the object the
    // question ends here: its number belongs to its connection, and in the bus it is the one of another.
    fn ask_through_the_bus(&mut self, request: &mut RequestText) -> Reply {
        let source = request.source.and_then(|id| self.mirror.reference(id));
        let Some((bus, path)) = source else {
            self.cancel_text(request);
            request.unanswered = false;
            return Reply::Unavailable;
        };
        request.straight = None;
        if send(&mut self.bus, request, bus, path).is_ok() {
            return Reply::Pending;
        }
        // the bus may only have had no room, so it can be asked again
        request.active_state = false;
        request.unanswered = true;
        Reply::Unavailable
    }

    // Read the answer, if it has come. A connection of the application that ended also fails.
    fn receive_text<const N: usize>(
        &mut self,
        request: &mut RequestText,
        destination: &mut TextFixed<N>,
    ) -> Result<ReceivedText, QueryRefusal> {
        let mut received = ReceivedText::default();
        let straight = request.straight;
        let Some(session) = session_for(&mut self.bus, &mut self.direct_routes, straight) else {
            received.failed = true;
            return Ok(received);
        };
        let progress = session.collect_batch(&mut request.batch, |_, end_point, message| {
            let (EndRequest::Response, Ok(message)) = (end_point, message) else {
                return;
            };
            if let QueryText::AtCaret(granularity) = request.search_query {
                received.fragment =
                    read_position(message).map(|offset| QueryText::Fragment(offset, granularity));
            } else {
                let copied = copy_text(message, request.search_query, destination);
                received.range_extent = copied.map(|(range_extent, _)| range_extent);
                request.is_wide = copied.is_some_and(|(_, is_wide)| is_wide);
            }
        });
        received.expired = matches!(&progress, Ok(progress) if progress.expired_items > 0);
        received.failed = match progress {
            Ok(progress) => progress.failed_items > 0,
            Err(_) if straight.is_some() => true,
            Err(error) => return Err(error.into()),
        };
        Ok(received)
    }
}

// Send the question. Nothing is said without its text, and the next key cancels the wait.
fn send(
    session: &mut SessionBus,
    request: &mut RequestText,
    bus: &str,
    path: &str,
) -> Result<(), QueryRefusal> {
    let (interface, member, call_arguments) = request.search_query.call();
    let requests = [RequestBatch {
        destination: Some(bus),
        file_path: path.as_bytes(),
        interface,
        member,
        call_arguments,
    }];
    session.open_batch(&mut request.batch, &requests, PATIENT_TIMEOUT)?;
    if request.batch.delivered_items() == 0 {
        return Err(crate::session::ErrorSession::WithoutResponse(EndRequest::Denied).into());
    }
    request.upper_bound = Instant::now() + PATIENT_TIMEOUT;
    request.active_state = true;
    request.unanswered = false;
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use domain::ReferenceObject;

    use super::*;
    use crate::service::scripted::{APPLICATION, reader_with};

    // The application goes away with its connection. Its question does not go on in the bus, where its
    // number may be the one of the question to another application.
    #[test]
    fn a_question_ends_with_the_connection_of_its_application() {
        let (_bus, mut service) = reader_with(|_, _| {});
        service.mirror.edit(APPLICATION, "/text").unwrap();
        let source = ReferenceObject {
            sender: APPLICATION,
            path: "/text",
        };
        let (mut request, mut text) = (RequestText::new(), TextFixed::<64>::new());
        service.start_whole_text(&mut request, source).unwrap();
        assert!(request.straight.is_some());
        let reply = service.advance_text(&mut request, &mut text);
        assert_eq!(reply.unwrap(), Reply::Pending);
        service.withdraw_application(APPLICATION);
        let reply = service.advance_text(&mut request, &mut text);
        assert_eq!(reply.unwrap(), Reply::Unavailable);
        assert!(!request.active_state() && !request.is_unanswered());
    }
}
