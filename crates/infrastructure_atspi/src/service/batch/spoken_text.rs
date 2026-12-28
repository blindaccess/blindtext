//! A text request for the focused object (f11.012): only one in flight, without blocking the loop.
//!
//! `Text.GetStringAtOffset(offset, granularidad)` requests the character, word or line surrounding
//! the cursor. The request goes out over the same session and the same mechanism as the focus batch
//! — the application's direct connection if there is one — and is collected without waiting, on
//! each turn of the loop. The text is copied into a fixed caller buffer; what does not fit is
//! truncated at a character boundary and marked.

use std::time::Instant;

use domain::{ObjectId, TextFixed};
use infrastructure_dbus::{EndRequest, MessageText};

use crate::generated::responses::{
    read_response_org_a11y_atspi_text_get_string_at_offset,
    read_response_org_a11y_atspi_text_get_text,
};
use crate::session::{BatchInFlight, RequestBatch, SessionBus};

mod query;

use self::query::QueryText;
use super::{PATIENT_TIMEOUT, character_attributes::read_position, requests::session_for};
use crate::service::{ErrorService, ServiceMirror, connections::DirectConnectionId};

/// Text granularity requested, with the `atspi.TextGranularity` wire value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextGranularity {
    Character,
    Word,
    Sentence,
    Line,
}

impl TextGranularity {
    /// The value of the at-spi enumeration.
    #[must_use]
    pub const fn input_value(self) -> u32 {
        match self {
            Self::Character => 0,
            Self::Word => 1,
            Self::Sentence => 2,
            Self::Line => 3,
        }
    }
}

/// How the text request is going.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StateText {
    /// The request is still in flight.
    InProgress,
    /// The reply arrived and the text is in the buffer.
    Completed,
    /// The request timed out or failed: there is no text.
    Unsuccessful,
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
    /// desplazamiento donde termina.
    end_point: i32,
}

impl RequestText {
    /// Whether the last question ended without an answer.
    #[must_use]
    pub const fn is_unanswered(&self) -> bool {
        self.unanswered
    }

    /// Empty request, with its storage ready to be reused.
    #[must_use]
    pub fn new_item() -> Self {
        Self {
            batch: BatchInFlight::new_item(),
            straight: None,
            source: None,
            upper_bound: Instant::now(),
            active_state: false,
            unanswered: false,
            search_query: QueryText::Fragment(0, TextGranularity::Character),
            startup_state: 0,
            end_point: 0,
        }
    }

    /// `true` if the request is still in flight.
    #[must_use]
    pub const fn active_state(&self) -> bool {
        self.active_state
    }

    /// The place that was asked, also when the application had to say it first.
    #[must_use]
    pub const fn offset(&self) -> i32 {
        match self.search_query {
            QueryText::Fragment(offset, _)
            | QueryText::CharacterLiteral(offset)
            | QueryText::Between(offset, _) => offset,
            QueryText::AtCaret(_) | QueryText::Whole => 0,
        }
    }

    /// The place that was asked, unless the application has not said where its cursor is.
    #[must_use]
    pub const fn known_offset(&self) -> Option<i32> {
        match self.search_query {
            QueryText::AtCaret(_) => None,
            _ => Some(self.offset()),
        }
    }

    /// The range occupied by the received text, as `(start, end)`.
    #[must_use]
    pub const fn range_extent(&self) -> (i32, i32) {
        (self.startup_state, self.end_point)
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

impl ServiceMirror {
    /// Builds the text request and sends it without waiting for the reply. The request times out
    /// after seconds, not with the focus deadline: a busy application still answers later.
    ///
    /// # Errors
    /// The application is not registered, the loop was closed, or the request could not be built.
    pub fn start_text(
        &mut self,
        request: &mut RequestText,
        bus: &str,
        file_path: &str,
        offset: i32,
        granularity: TextGranularity,
    ) -> Result<(), ErrorService> {
        self.start_request_text(
            request,
            bus,
            file_path,
            QueryText::Fragment(offset, granularity),
        )
    }

    /// Asks for the text around the cursor of the application, wherever it is.
    ///
    /// # Errors
    /// The same as [`Self::start_text`].
    pub fn start_text_at_caret(
        &mut self,
        request: &mut RequestText,
        source: crate::input_event::ReferenceObject<'_>,
        granularity: TextGranularity,
    ) -> Result<(), ErrorService> {
        let search_query = QueryText::AtCaret(granularity);
        self.start_request_text(request, source.sender, source.file_path, search_query)
    }

    /// Reads a literal character with `Text.GetText`, including line breaks.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    pub fn start_character_literal(
        &mut self,
        request: &mut RequestText,
        bus: &str,
        file_path: &str,
        offset: i32,
    ) -> Result<(), ErrorService> {
        self.start_request_text(request, bus, file_path, QueryText::CharacterLiteral(offset))
    }

    /// Asks for the characters between two places.
    ///
    /// # Errors
    /// The application is not registered or the request was not sent.
    pub fn start_text_range(
        &mut self,
        request: &mut RequestText,
        source: crate::input_event::ReferenceObject<'_>,
        range: std::ops::Range<i32>,
    ) -> Result<(), ErrorService> {
        let search_query = QueryText::Between(range.start, range.end);
        self.start_request_text(request, source.sender, source.file_path, search_query)
    }

    /// Requests the full text of an accessible object.
    ///
    /// # Errors
    /// The application is not registered or the request could not be issued.
    pub fn start_whole_text(
        &mut self,
        request: &mut RequestText,
        source: crate::input_event::ReferenceObject<'_>,
    ) -> Result<(), ErrorService> {
        self.start_request_text(request, source.sender, source.file_path, QueryText::Whole)
    }

    fn start_request_text(
        &mut self,
        request: &mut RequestText,
        bus: &str,
        file_path: &str,
        search_query: QueryText,
    ) -> Result<(), ErrorService> {
        if self.mirror.application_layer(bus).is_none() {
            return Err(crate::mirror::ErrorMirror::ApplicationUnknown.into());
        }
        let straight = self.id_direct(bus);
        let session = session_for(&mut self.bus, &mut self.direct_routes, straight).ok_or(
            crate::session::ErrorSession::WithoutResponse(EndRequest::ClosedState),
        )?;
        request.search_query = search_query;
        send(session, request, bus, file_path)?;
        request.straight = straight;
        request.source = self.mirror.id_de(bus, file_path);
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

    // A reply that is too long for a direct connection fits in the one of the bus.
    fn ask_through_the_bus(&mut self, request: &mut RequestText) -> bool {
        let source = request.source.and_then(|id| self.mirror.reference(id));
        request.straight = None;
        source.is_some_and(|(bus, path)| send(&mut self.bus, request, bus, path).is_ok())
    }

    // Read the answer, if it has come. A connection of the application that ended also fails.
    fn receive_text<const N: usize>(
        &mut self,
        request: &mut RequestText,
        destination: &mut TextFixed<N>,
    ) -> Result<ReceivedText, ErrorService> {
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
                received.range_extent = copy_text(message, request.search_query, destination);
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

    /// Collects whatever is there of the request without blocking. If the reply arrived, copies the
    /// text into the caller's buffer, truncated at a character boundary if it does not fit.
    ///
    /// # Errors
    /// The connection loop was closed.
    pub fn advance_text<const N: usize>(
        &mut self,
        request: &mut RequestText,
        destination: &mut TextFixed<N>,
    ) -> Result<StateText, ErrorService> {
        let mut received = self.receive_text(request, destination)?;
        if let Some(fragment) = received.fragment {
            if self.ask_fragment(request, fragment) {
                return Ok(StateText::InProgress);
            }
            received.failed = true;
        }
        (request.startup_state, request.end_point) = received.range_extent.unwrap_or_default();
        if received.failed && request.straight.is_some() && self.ask_through_the_bus(request) {
            return Ok(StateText::InProgress);
        }
        if received.expired {
            request.active_state = false;
            request.unanswered = true;
            return Ok(StateText::Unsuccessful);
        }
        if request.batch.completed_record(1) {
            request.active_state = false;
            let states = [StateText::Unsuccessful, StateText::Completed];
            return Ok(states[usize::from(received.range_extent.is_some())]);
        }
        if Instant::now() > request.upper_bound {
            self.cancel_text(request);
            request.unanswered = true;
            return Ok(StateText::Unsuccessful);
        }
        Ok(StateText::InProgress)
    }

    /// Cancels the request if it is still in flight. Its replies, if they arrive, are discarded.
    pub fn cancel_text(&mut self, request: &mut RequestText) {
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

// Send the question. Nothing is said without its text, and the next key cancels the wait.
fn send(
    session: &mut SessionBus,
    request: &mut RequestText,
    bus: &str,
    file_path: &str,
) -> Result<(), ErrorService> {
    let (interface, member, call_arguments) = request.search_query.call();
    let requests = [RequestBatch {
        destination: Some(bus),
        file_path: file_path.as_bytes(),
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

/// Copies the reply's text into the fixed buffer and returns the range it occupies; `None` if the
/// reply does not carry a valid text.
fn copy_text<const N: usize>(
    correspondence: &MessageText<'_>,
    search_query: QueryText,
    destination: &mut TextFixed<N>,
) -> Option<(i32, i32)> {
    let mut reader = correspondence.message_body();
    let (spoken_text, startup_state, end_point) = match search_query {
        QueryText::AtCaret(_) => return None,
        QueryText::Fragment(_, _) => {
            read_response_org_a11y_atspi_text_get_string_at_offset(&mut reader).ok()?
        }
        QueryText::CharacterLiteral(offset) => {
            let (spoken_text,) = read_response_org_a11y_atspi_text_get_text(&mut reader).ok()?;
            let end_point = offset.saturating_add(i32::from(!spoken_text.is_empty()));
            (spoken_text, offset, end_point)
        }
        QueryText::Whole | QueryText::Between(..) => {
            let (spoken_text,) = read_response_org_a11y_atspi_text_get_text(&mut reader).ok()?;
            let start = search_query.start();
            let length = i32::try_from(spoken_text.chars().count()).ok()?;
            (spoken_text, start, start.checked_add(length)?)
        }
    };
    destination.clear();
    // The fixed buffer truncates at a character boundary and marks the truncation.
    let _ = std::fmt::Write::write_str(destination, spoken_text);
    Some((startup_state, end_point))
}
