//! What is asked about links and actions.

use std::task::Poll;

use domain::{ObjectId, ReferenceObject, TextFixed};

use super::{AvailableAction, IndexLink, ObjectActions, QueryRefusal, Reply};

/// What can be known of that question: asks for the name of the link where the user is.
pub trait AskedLink {
    /// Whether an unsuccessful request would end in the same way if it were repeated. One without an
    /// answer in its time may still have it.
    #[must_use]
    fn is_final(&self) -> bool;

    /// Anchor path of a finished request.
    #[must_use]
    fn path_anchor(&self) -> &str;
}

/// Asks for the name of the link where the user is.
pub trait LinkQueries {
    /// Its storage, which is used again.
    type Question: Default + AskedLink;

    /// Requests the link in the hypertext, replacing the previous request.
    ///
    /// # Errors
    /// The emitter is not registered or the query could not be sent.
    fn start_link(
        &mut self,
        request: &mut Self::Question,
        origin_state: ReferenceObject<'_>,
        item_index: IndexLink,
    ) -> Result<(), QueryRefusal>;

    /// Requests only the link's object: it finishes with its path in [`RequestLink::path_anchor`].
    ///
    /// # Errors
    /// The emitter is not registered or the query could not be sent.
    fn start_link_object(
        &mut self,
        request: &mut Self::Question,
        origin_state: ReferenceObject<'_>,
        item_index: IndexLink,
    ) -> Result<(), QueryRefusal>;

    /// Whether the object of a finished request is still public, and its name can be said.
    #[must_use]
    fn is_link_public(&self, request: &Self::Question) -> bool;

    /// Advances one step. Only queries references returned by the source application.
    ///
    /// # Errors
    /// The connection failed while sending or collecting a query.
    fn advance_link<const N: usize>(
        &mut self,
        request: &mut Self::Question,
        object_name: &mut TextFixed<N>,
    ) -> Result<Reply, QueryRefusal>;

    /// Frees the request and discards its late replies.
    fn cancel_link(&mut self, request: &mut Self::Question);
}

/// What can be known of that question: asks where a link or a page goes.
pub trait AskedAddress {
    /// Indicates whether a request is in flight.
    #[must_use]
    fn active_state(&self) -> bool;
}

/// Asks where a link or a page goes.
pub trait AddressQueries {
    /// Its storage, which is used again.
    type Question: Default + AskedAddress;

    /// Request the current web document address asynchronously.
    #[must_use]
    fn start_document_uri(&mut self, request: &mut Self::Question, document: ObjectId) -> bool;

    /// Requests `Hyperlink.GetURI(0)` from the link object, without waiting for the reply. A
    /// previous request in the same storage is cancelled first.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    fn start_uri(
        &mut self,
        request: &mut Self::Question,
        bus: &str,
        file_path: &str,
    ) -> Result<(), QueryRefusal>;

    /// Collects the target without blocking; the buffer truncates at character boundaries.
    ///
    /// # Errors
    /// The connection loop was closed.
    fn advance_uri<const N: usize>(
        &mut self,
        request: &mut Self::Question,
        destination: &mut TextFixed<N>,
    ) -> Result<Reply, QueryRefusal>;

    /// Cancels the request and discards its later replies.
    fn cancel_uri(&mut self, request: &mut Self::Question);
}

/// Asks whether a link was already visited.
pub trait VisitedLinkQueries {
    /// Its storage, which is used again.
    type Question: Default;

    /// Refresh a Chromium link whose history state can lag in the mirror.
    #[must_use]
    fn start_visited_link(&mut self, request: &mut Self::Question, link: ObjectId) -> bool;

    /// Return the visited bit or defer to the mirror if it is unavailable.
    fn advance_visited_link(&mut self, request: &mut Self::Question) -> Poll<Option<bool>>;

    /// Drop the query when navigation leaves the link.
    fn cancel_visited_link(&mut self, request: &mut Self::Question);
}

/// What can be known of that question: asks for the actions of an object, and carries one out.
pub trait AskedActions {
    /// Indicates whether a request is in flight.
    #[must_use]
    fn active_state(&self) -> bool;
}

/// Asks for the actions of an object, and carries one out.
pub trait ActionQueries {
    /// Its storage, which is used again.
    type Question: Default + AskedActions;

    /// Requests `Action.GetActions` from the object.
    ///
    /// # Errors
    /// The application is not registered or the bus rejected the request.
    fn start_actions(
        &mut self,
        request: &mut Self::Question,
        source: ReferenceObject<'_>,
    ) -> Result<(), QueryRefusal>;

    /// Collects the list, keeping the provider's exact indices.
    ///
    /// # Errors
    /// The connection loop was closed.
    fn advance_actions(
        &mut self,
        request: &mut Self::Question,
        source: ReferenceObject<'_>,
        destination: &mut ObjectActions,
    ) -> Result<Reply, QueryRefusal>;

    /// Sends `Action.DoAction` for an action returned by the object.
    ///
    /// # Errors
    /// The application is not registered or the bus rejected the request.
    fn start_action_execution(
        &mut self,
        request: &mut Self::Question,
        source: ReferenceObject<'_>,
        action: AvailableAction,
    ) -> Result<(), QueryRefusal>;

    /// Collects the result of the execution.
    ///
    /// # Errors
    /// The connection loop was closed.
    fn advance_action_execution(
        &mut self,
        request: &mut Self::Question,
    ) -> Result<Reply, QueryRefusal>;

    /// Cancels the request and discards its later replies.
    fn cancel_actions(&mut self, request: &mut Self::Question);
}
