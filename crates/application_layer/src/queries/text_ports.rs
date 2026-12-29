//! What is asked about the text of an object.

use std::ops::Range;
use std::time::Instant;

use domain::{DirectionStream, RangeText, ReferenceObject, TextFixed, TextGranularity};

use super::{
    QueryRefusal, QuerySelectionText, Reply, Search, SegmentFormat, SelectionDifference,
    StateSelectionText,
};

/// What can be known of that question: asks for a piece of the text of an object.
pub trait AskedText {
    /// Whether the last question ended without an answer.
    #[must_use]
    fn is_unanswered(&self) -> bool;

    /// The places that a part of the received text takes in the application.
    #[must_use]
    fn places_of(&self, text: &str) -> usize;

    /// `true` if the request is still in flight.
    #[must_use]
    fn active_state(&self) -> bool;

    /// The place that was asked, also when the application had to say it first.
    #[must_use]
    fn offset(&self) -> i32;

    /// The place that was asked, unless the application has not said where its cursor is.
    #[must_use]
    fn known_offset(&self) -> Option<i32>;

    /// The range occupied by the received text, as `(start, end)`.
    #[must_use]
    fn range_extent(&self) -> (i32, i32);
}

/// Asks for a piece of the text of an object.
pub trait TextQueries {
    /// Its storage, which is used again.
    type Question: Default + AskedText;

    /// Builds the text request and sends it without waiting for the reply. The request times out
    /// after seconds, not with the focus deadline: a busy application still answers later.
    ///
    /// # Errors
    /// The application is not registered, the loop was closed, or the request could not be built.
    fn start_text(
        &mut self,
        request: &mut Self::Question,
        bus: &str,
        file_path: &str,
        offset: i32,
        granularity: TextGranularity,
    ) -> Result<(), QueryRefusal>;

    /// Asks for the text around the cursor of the application, wherever it is.
    ///
    /// # Errors
    /// The same as [`Self::start_text`].
    fn start_text_at_caret(
        &mut self,
        request: &mut Self::Question,
        source: ReferenceObject<'_>,
        granularity: TextGranularity,
    ) -> Result<(), QueryRefusal>;

    /// Reads a literal character with `Text.GetText`, including line breaks.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    fn start_character_literal(
        &mut self,
        request: &mut Self::Question,
        bus: &str,
        file_path: &str,
        offset: i32,
    ) -> Result<(), QueryRefusal>;

    /// Asks for the characters between two places.
    ///
    /// # Errors
    /// The application is not registered or the request was not sent.
    fn start_text_range(
        &mut self,
        request: &mut Self::Question,
        source: ReferenceObject<'_>,
        range: Range<i32>,
    ) -> Result<(), QueryRefusal>;

    /// Requests the full text of an accessible object.
    ///
    /// # Errors
    /// The application is not registered or the request could not be issued.
    fn start_whole_text(
        &mut self,
        request: &mut Self::Question,
        source: ReferenceObject<'_>,
    ) -> Result<(), QueryRefusal>;

    /// Collects whatever is there of the request without blocking. If the reply arrived, copies the
    /// text into the caller's buffer, truncated at a character boundary if it does not fit.
    ///
    /// # Errors
    /// The connection loop was closed.
    fn advance_text<const N: usize>(
        &mut self,
        request: &mut Self::Question,
        destination: &mut TextFixed<N>,
    ) -> Result<Reply, QueryRefusal>;

    /// Cancels the request if it is still in flight. Its replies, if they arrive, are discarded.
    fn cancel_text(&mut self, request: &mut Self::Question);
}

/// What can be known of that question: asks for what is selected in an object.
pub trait AskedSelection {
    /// Whether the last text is only a part of what was asked.
    #[must_use]
    fn is_short(&self) -> bool;

    /// What changed since the remembered selection, if the last answer read objects.
    #[must_use]
    fn difference(&self) -> Option<SelectionDifference>;

    /// When the reading of the objects of a selection ends, if it is going on.
    #[must_use]
    fn deadline(&self) -> Option<Instant>;

    /// Compares the next selection with the one that was just read.
    fn remember(&mut self);

    /// Compares the next selection with this range of the focus, which has no objects.
    fn compare_with(&mut self, range: Option<RangeText>);

    /// Whether the remembered selection goes into objects.
    #[must_use]
    fn is_inside(&self) -> bool;

    /// Characters of the remembered selection, if all of it could be read.
    #[must_use]
    fn known_total(&self) -> Option<usize>;

    /// Forgets the remembered selection.
    fn forget(&mut self);
}

/// Asks for what is selected in an object.
pub trait SelectionQueries {
    /// Its storage, which is used again.
    type Question: Default + AskedSelection;

    /// Starts the query without blocking.
    ///
    /// # Errors
    /// The range does not fit in AT-SPI or the query could not be sent.
    fn start_selection_text(
        &mut self,
        request: &mut Self::Question,
        accessible_object: ReferenceObject<'_>,
        search_query: QuerySelectionText,
    ) -> Result<(), QueryRefusal>;

    /// Collects the reply. Writes the content into a caller buffer.
    ///
    /// # Errors
    /// The D-Bus loop was closed.
    fn advance_selection_text<const N: usize>(
        &mut self,
        request: &mut Self::Question,
        spoken_text: &mut TextFixed<N>,
    ) -> Result<StateSelectionText, QueryRefusal>;

    /// Discards the reply of a previous focus or selection.
    fn cancel_selection_text(&mut self, request: &mut Self::Question);

    /// Whether the text of an object can have others inside it, as in an editor or a page.
    #[must_use]
    fn has_text_of_objects(&self, bus: &str, file_path: &str) -> bool;
}

/// What can be known of that question: asks how a text looks.
pub trait AskedFormat {
    /// Take segment.
    fn take_segment(&mut self) -> Option<SegmentFormat>;
}

/// Asks how a text looks.
pub trait FormatQueries {
    /// Its storage, which is used again.
    type Question: Default + AskedFormat;

    /// # Errors
    /// The provider is not available or the query could not be sent.
    fn start_attributes_character(
        &mut self,
        request: &mut Self::Question,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<(), QueryRefusal>;

    /// # Errors
    /// The query channel was closed or the request for the segment could not be sent.
    fn advance_attributes_character(
        &mut self,
        request: &mut Self::Question,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<Reply, QueryRefusal>;

    /// # Errors
    /// The provider is not available or the query could not be sent.
    fn start_segment_attributes(
        &mut self,
        request: &mut Self::Question,
        accessible_object: ReferenceObject<'_>,
        item_position: i32,
    ) -> Result<(), QueryRefusal>;

    /// Cancel attributes character.
    fn cancel_attributes_character(&mut self, request: &mut Self::Question);
}

/// Asks for the object where the text goes on.
pub trait FlowQueries {
    /// Its storage, which is used again.
    type Question: Default;

    /// Requests the relations without waiting for the reply, cancelling the previous request.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    fn start_stream(
        &mut self,
        request: &mut Self::Question,
        accessible_object: ReferenceObject<'_>,
        bearing: DirectionStream,
    ) -> Result<(), QueryRefusal>;

    /// Collects without blocking the first valid reference in reply order. Rejects a reference that
    /// does not fit completely in the buffers.
    ///
    /// # Errors
    /// The connection loop was closed.
    fn advance_stream<const B: usize, const R: usize>(
        &mut self,
        request: &mut Self::Question,
        bus: &mut TextFixed<B>,
        file_path: &mut TextFixed<R>,
    ) -> Result<Search, QueryRefusal>;

    /// Confirms that the queried object declares the origin among its `StreamFrom` references.
    ///
    /// # Errors
    /// The connection loop was closed.
    fn confirm_stream_from(
        &mut self,
        request: &mut Self::Question,
        origin_state: ReferenceObject<'_>,
    ) -> Result<Search, QueryRefusal>;

    /// Confirms that the queried object declares `LabelOf` toward the target.
    ///
    /// # Errors
    /// The connection loop was closed.
    fn confirm_label_of(
        &mut self,
        request: &mut Self::Question,
        destination: ReferenceObject<'_>,
    ) -> Result<Search, QueryRefusal>;

    /// Cancels the request and discards later replies.
    fn cancel_stream(&mut self, request: &mut Self::Question);
}
