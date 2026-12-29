//! What is asked about one object and those around it.

use domain::{ObjectId, ProgressPercent, ReferenceObject, Role, TextFixed};

use super::{QueryRefusal, Reply, Search};
use accessible_mirror::{Extents, MAXIMUM_PATH};

/// Asks for the attributes of an object.
pub trait AttributeQueries {
    /// Its storage, which is used again.
    type Question: Default;

    /// Takes the attributes of an object for old ones, so whoever needs them asks again.
    fn doubt_attributes(&mut self, object: ObjectId);

    /// Takes the states of an object for old ones, so its next batch asks for them.
    fn doubt_states(&mut self, object: ObjectId);

    /// Asks for the attributes without waiting for the answer. A page that has just changed answers late,
    /// and what it inserted is lost without them.
    ///
    /// # Errors
    /// The application is not available or the request could not be issued.
    fn start_object_attributes(
        &mut self,
        request: &mut Self::Question,
        source: ReferenceObject<'_>,
    ) -> Result<(), QueryRefusal>;

    /// Collects the attributes and stores them in the mirror.
    ///
    /// # Errors
    /// The query's connection was closed.
    fn advance_object_attributes(
        &mut self,
        request: &mut Self::Question,
        source: ReferenceObject<'_>,
    ) -> Result<Reply, QueryRefusal>;

    /// Cancels the query when the document stops being active.
    fn cancel_object_attributes(&mut self, request: &mut Self::Question);
}

/// Asks for the child in a place.
pub trait ChildQueries {
    /// Its storage, which is used again.
    type Question: Default;

    /// Requests the child of a known parent.
    /// # Errors
    /// The application disappeared or the bus rejected the request.
    fn start_object_child(
        &mut self,
        request: &mut Self::Question,
        parent: ReferenceObject<'_>,
        index: i32,
    ) -> Result<(), QueryRefusal>;

    /// Copies a reference that stays within the parent's application.
    /// # Errors
    /// The connection closed during the query.
    fn advance_object_child(
        &mut self,
        request: &mut Self::Question,
        bus: &str,
        path: &mut TextFixed<MAXIMUM_PATH>,
    ) -> Result<Search, QueryRefusal>;

    /// Cancels the query of a target replaced by another shortcut.
    fn cancel_object_child(&mut self, request: &mut Self::Question);
}

/// Asks for the child that is chosen.
pub trait ChosenChildQueries {
    /// Its storage, which is used again.
    type Question: Default;

    /// Ask what a browser container outside the focus is, and for its choice if it has one of the
    /// roles.
    /// # Errors
    /// The path is too long or the provider is unavailable.
    fn start_browser_selection(
        &mut self,
        request: &mut Self::Question,
        parent: ReferenceObject<'_>,
        roles: &'static [Role],
    ) -> Result<(), QueryRefusal>;

    /// Requests the first selected child of an object with selection.
    /// # Errors
    /// The application disappeared or the bus rejected the request.
    fn start_selected_child(
        &mut self,
        request: &mut Self::Question,
        parent: ReferenceObject<'_>,
        index: i32,
    ) -> Result<(), QueryRefusal>;

    /// Copies a reference that stays within the parent's application.
    /// # Errors
    /// The connection closed during the query.
    fn advance_selected_child(
        &mut self,
        request: &mut Self::Question,
        bus: &str,
        path: &mut TextFixed<MAXIMUM_PATH>,
    ) -> Result<Search, QueryRefusal>;

    /// Cancels the query that another change made stale.
    fn cancel_selected_child(&mut self, request: &mut Self::Question);
}

/// Asks for the item of a tree that has another one inside.
pub trait ParentQueries {
    /// Its storage, which is used again.
    type Question: Default;

    /// Requests Accessible.GetRelationSet, without waiting for the reply. A previous request in the
    /// same storage is cancelled first.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    fn start_parent_logical(
        &mut self,
        request: &mut Self::Question,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<(), QueryRefusal>;

    /// Collects the parent without blocking; rejects references that do not fit completely.
    ///
    /// # Errors
    /// The connection loop was closed.
    fn advance_parent_logical<const B: usize, const R: usize>(
        &mut self,
        request: &mut Self::Question,
        bus: &mut TextFixed<B>,
        file_path: &mut TextFixed<R>,
    ) -> Result<Search, QueryRefusal>;

    /// Cancels the request and discards its later replies.
    fn cancel_parent_logical(&mut self, request: &mut Self::Question);
}

/// Asks where an object is in the screen.
pub trait ExtentsQueries {
    /// Its storage, which is used again.
    type Question: Default;

    /// Requests `Component.GetExtents` in window coordinates, without waiting for the reply.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    fn start_extents(
        &mut self,
        request: &mut Self::Question,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<(), QueryRefusal>;

    /// Collects the rectangle without blocking.
    ///
    /// # Errors
    /// The connection loop was closed.
    fn advance_extents(
        &mut self,
        request: &mut Self::Question,
    ) -> Result<Reply<Extents>, QueryRefusal>;

    /// Cancels the question and leaves out its later answers.
    fn cancel_extents(&mut self, request: &mut Self::Question);
}

/// Asks for the value of a control.
pub trait ValueQueries {
    /// Its storage, which is used again.
    type Question: Default;

    /// Starts the query without waiting; cancels any previous request in this storage.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    fn start_value_current(
        &mut self,
        request: &mut Self::Question,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<(), QueryRefusal>;

    /// Collects the reply without blocking and rejects non-finite values.
    ///
    /// # Errors
    /// The connection loop was closed.
    fn advance_value_current(
        &mut self,
        request: &mut Self::Question,
    ) -> Result<Reply<f64>, QueryRefusal>;

    /// Cancels the request and discards its later replies.
    fn cancel_value_current(&mut self, request: &mut Self::Question);
}

/// Asks how far a progress bar is.
pub trait ProgressQueries {
    /// Its storage, which is used again.
    type Question: Default;

    /// Requests in parallel the current value and the two ends of its scale.
    ///
    /// # Errors
    /// The bus rejected the request for a property.
    fn start_progress(
        &mut self,
        progress: &mut Self::Question,
        source: ReferenceObject<'_>,
    ) -> Result<(), QueryRefusal>;

    /// Calculates the percentage when the three valid replies have arrived.
    ///
    /// # Errors
    /// The connection loop was closed.
    fn advance_progress(
        &mut self,
        progress: &mut Self::Question,
    ) -> Result<Reply<ProgressPercent>, QueryRefusal>;

    /// Cancels the queries and frees their contexts.
    fn cancel_progress(&mut self, progress: &mut Self::Question);
}
