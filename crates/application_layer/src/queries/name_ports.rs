//! What is asked to name an object by others.

use domain::{ReferenceObject, TextFixed};

use super::{AccessibleNotice, QueryRefusal, Reply};

/// What can be known of that question: asks for the name of an object.
pub trait AskedName {
    /// Indicates whether a request is in flight.
    #[must_use]
    fn active_state(&self) -> bool;
}

/// Asks for the name of an object.
pub trait NameQueries {
    /// Its storage, which is used again.
    type Question: Default + AskedName;

    /// Requests the name of an object, without waiting for the reply. A private one has none, and
    /// its role is asked before if it is not known. A previous request in the same storage is
    /// cancelled first.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    fn start_name_related(
        &mut self,
        request: &mut Self::Question,
        bus: &str,
        file_path: &str,
    ) -> Result<(), QueryRefusal>;

    /// Takes the name that the mirror already has of a public object, and notes whose it is.
    #[must_use]
    fn known_name_related<const N: usize>(
        &mut self,
        request: &mut Self::Question,
        source: ReferenceObject<'_>,
        destination: &mut TextFixed<N>,
    ) -> bool;

    /// Whether the object of the last name is still public, and it can be said.
    #[must_use]
    fn is_related_public(&self, request: &Self::Question) -> bool;

    /// Collects the name without blocking; the buffer truncates at character boundaries.
    ///
    /// # Errors
    /// The connection loop was closed.
    fn advance_name_related<const N: usize>(
        &mut self,
        request: &mut Self::Question,
        destination: &mut TextFixed<N>,
    ) -> Result<Reply, QueryRefusal>;

    /// Cancels the request and discards its later replies.
    fn cancel_name_related(&mut self, request: &mut Self::Question);
}

/// Asks for the label in a place of a window.
pub trait LabelQueries {
    /// Its storage, which is used again.
    type Question: Default;

    /// Asks for the label in this place among the children of a window.
    ///
    /// # Errors
    /// The application left or the bus rejected the request.
    fn start_label_at(
        &mut self,
        label: &mut Self::Question,
        window: ReferenceObject<'_>,
        place: i32,
    ) -> Result<(), QueryRefusal>;

    /// Copies its name. Anything that is not a label has none.
    ///
    /// # Errors
    /// The connection was closed.
    fn advance_label_at<const N: usize>(
        &mut self,
        label: &mut Self::Question,
        name: &mut TextFixed<N>,
    ) -> Result<Reply, QueryRefusal>;

    /// Whether the object that gave the last name is still public, and it can be said.
    #[must_use]
    fn is_label_public(&self, label: &Self::Question) -> bool;

    /// Drops the question when the focus leaves.
    fn cancel_label_at(&mut self, label: &mut Self::Question);
}

/// What can be known of that question: asks for the labels that a row shows.
pub trait AskedRowLabels {
    /// How many answers have come, which tells whether the application goes on answering.
    #[must_use]
    fn answers(&self) -> u32;
}

/// Asks for the labels that a row shows.
pub trait RowLabelQueries {
    /// Its storage, which is used again.
    type Question: Default + AskedRowLabels;

    /// Ask for the children of a row without a name.
    ///
    /// # Errors
    /// The application left or the bus rejected the request.
    fn start_row_labels(
        &mut self,
        pending: &mut Self::Question,
        row: ReferenceObject<'_>,
    ) -> Result<bool, QueryRefusal>;

    /// Collect one reply and send the next request. Returns whether the walk ended.
    ///
    /// # Errors
    /// The bus closed or rejected the next request.
    fn advance_row_labels<const N: usize>(
        &mut self,
        pending: &mut Self::Question,
        text: &mut TextFixed<N>,
    ) -> Result<bool, QueryRefusal>;

    /// Tells whether any part that was read may have taken a private role since it was asked.
    #[must_use]
    fn row_became_private(&self, pending: &Self::Question) -> bool;

    /// Drop the walk when another object takes the focus.
    fn cancel_row_labels(&mut self, pending: &mut Self::Question);
}

/// What can be known of that question: asks for the whole text of a notice.
pub trait AskedNotice {
    /// Indicates whether the request is waiting for a reply, or for its place.
    #[must_use]
    fn active_state(&self) -> bool;

    /// Recognizes the source of a request in flight.
    #[must_use]
    fn matches(&self, source: ReferenceObject<'_>) -> bool;

    /// Whether a notice comes from this application.
    #[must_use]
    fn is_from(&self, sender: &str) -> bool;

    /// Whether the notice may have words that were not read.
    #[must_use]
    fn is_cut(&self) -> bool;
}

/// Asks for the whole text of a notice.
pub trait NoticeQueries {
    /// Its storage, which is used again.
    type Question: Default + AskedNotice;

    /// Validate the notice role before reading its text.
    ///
    /// # Errors
    /// The reference does not fit or the bus rejected the request.
    fn start_notification(
        &mut self,
        pending: &mut Self::Question,
        source: ReferenceObject<'_>,
        notice: AccessibleNotice,
    ) -> Result<(), QueryRefusal>;

    /// Collects a reply and opens the next request, until the text is complete.
    ///
    /// # Errors
    /// The bus closed or rejected the next request.
    fn advance_notification<const N: usize>(
        &mut self,
        pending: &mut Self::Question,
        text: &mut TextFixed<N>,
    ) -> Result<bool, QueryRefusal>;

    /// Cancels the request when the bus is lost.
    fn cancel_notification(&mut self, pending: &mut Self::Question);
}
