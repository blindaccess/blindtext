//! What is asked to know the object that has the focus.

use accessible_mirror::MAXIMUM_PATH;
use std::time::Duration;

use domain::{ReferenceObject, TextFixed};

use super::{
    QueryRefusal, ReviewFocusCall, ReviewFocusReply, Search, StateBatchFocus, StateFocusRescued,
};

/// Asks at once for all that is needed to present an object.
pub trait CardQueries {
    /// Its storage, which is used again.
    type CardQuestion: Default;

    /// Builds the focus batch for the object and sends the first round without waiting for replies.
    /// The batch advances with [`advance_batch_focus`](Self::advance_batch_focus), which does not
    /// block, and can be cancelled with [`cancel_batch_focus`](Self::cancel_batch_focus).
    ///
    /// # Errors
    /// The application is not registered, or the first send failed.
    fn start_batch_focus(
        &mut self,
        bus: &str,
        file_path: &str,
    ) -> Result<Self::CardQuestion, QueryRefusal>;

    /// Leaves a used batch ready for another object, keeping its storage: does not reserve memory.
    /// It is the way to serve consecutive focuses without reserving per focus (f11.031).
    ///
    /// The first round is sent at once: the deadline runs from here, and it can expire before the
    /// next turn of a loop that sleeps. If it cannot be sent, the next advance reports it.
    ///
    /// # Errors
    /// The application is not registered.
    fn restart_batch_focus(
        &mut self,
        batch: &mut Self::CardQuestion,
        bus: &str,
        file_path: &str,
    ) -> Result<(), QueryRefusal>;

    /// Ask at once about an object of a busy application, which answers when it can.
    ///
    /// # Errors
    /// The application is not registered, or the first request could not be sent.
    fn send_patient_focus(
        &mut self,
        batch: &mut Self::CardQuestion,
        bus: &str,
        file_path: &str,
    ) -> Result<StateBatchFocus, QueryRefusal>;

    /// Advances the focus batch without blocking: sends what fits, collects what arrived, and opens
    /// the next round when the previous one has finished. Applies the replies to the mirror.
    ///
    /// # Errors
    /// The connection loop was closed or a request could not be built.
    fn advance_batch_focus(
        &mut self,
        batch: &mut Self::CardQuestion,
    ) -> Result<StateBatchFocus, QueryRefusal>;

    /// Asks to cancel the batch's requests still in flight. Their results are discarded.
    fn cancel_batch_focus(&mut self, batch: &mut Self::CardQuestion);
}

/// Looks for the focus in the window that is active.
pub trait FocusSearchQueries {
    /// Its storage, which is used again.
    type Question: Default;

    /// Starts at the application root and replaces any earlier search.
    ///
    /// # Errors
    /// The application left.
    fn start_focus_search(
        &mut self,
        search: &mut Self::Question,
        bus: &str,
    ) -> Result<(), QueryRefusal>;

    /// Advances without waiting and copies the reference once it is found.
    ///
    /// # Errors
    /// The connection closed during the search.
    fn advance_focus_search(
        &mut self,
        search: &mut Self::Question,
        found: &mut TextFixed<MAXIMUM_PATH>,
    ) -> Result<Search, QueryRefusal>;

    /// Cancels the request in flight and forgets the pending nodes.
    fn cancel_focus_search(&mut self, search: &mut Self::Question);
}

/// Asks an object whether it really has the focus.
pub trait FocusConfirmationQueries {
    /// Its storage, which is used again.
    type Question: Default;

    /// Starts the state query without waiting.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    fn start_focus_rescued(
        &mut self,
        request: &mut Self::Question,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<(), QueryRefusal>;

    /// Collects the reply and stores the states if they are valid.
    ///
    /// `accessible_object` must be the same one the request was started with.
    ///
    /// # Errors
    /// The connection closed or the object could not be stored in the mirror.
    fn advance_focus_rescued(
        &mut self,
        request: &mut Self::Question,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<StateFocusRescued, QueryRefusal>;

    /// Wait for a reply during startup, but no longer than this.
    #[must_use]
    fn wait_focus_rescued(&mut self, request: &Self::Question, patience: Duration) -> bool;

    /// Cancels the request and discards its later replies.
    fn cancel_focus_rescued(&mut self, request: &mut Self::Question);
}

/// Moves the focus and the cursor to what is reviewed.
pub trait ReviewFocusQueries {
    /// Its storage, which is used again.
    type Question: Default;

    /// Starts the operation without waiting for the reply.
    /// # Errors
    /// The provider disappeared or the connection rejected the call.
    fn start_review_focus(
        &mut self,
        request: &mut Self::Question,
        source: ReferenceObject<'_>,
        call: ReviewFocusCall,
    ) -> Result<(), QueryRefusal>;

    /// Collects the result without blocking the reader loop.
    /// # Errors
    /// The connection failed while waiting for the provider.
    fn advance_review_focus(
        &mut self,
        request: &mut Self::Question,
    ) -> Result<ReviewFocusReply, QueryRefusal>;

    /// Cancels a pending reply when closing or changing review.
    fn cancel_review_focus(&mut self, request: &mut Self::Question);
}
