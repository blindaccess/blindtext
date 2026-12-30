//! What is asked to review a window or a page.

use std::ops::Range;
use std::task::Poll;

use domain::{
    AccessibleEvent, NavigationDirection, ObjectId, PageSummary, ReferenceObject, ReviewFragment,
    Role, StructuralElement,
};

use super::{IndexedJump, QueryRefusal, Reply, StateReview};
use accessible_mirror::{Mirror, page_order::CollectionOrigin};

/// What can be known of that question: reads the text of a window or of a page.
pub trait AskedReview {
    /// Identifies the object that had focus when the review was opened.
    #[must_use]
    fn anchor(&self) -> ObjectId;

    /// Identifies the original reference to confirm it is still available.
    #[must_use]
    fn origin(&self) -> ReferenceObject<'_>;

    /// Exposes the fragments with the object each offset belongs to.
    fn fragments(&self) -> impl Iterator<Item = ReviewFragment<'_>>;

    /// Keeps the healthy results and expires only the objects that changed.
    fn note_event(&mut self, mirror: &Mirror, event: &AccessibleEvent<'_>) -> bool;

    /// Expands web lines and avoids presenting an embedded object twice.
    #[must_use]
    fn document_fragments(&self) -> Vec<ReviewFragment<'_>>;

    /// Report whether this request contains only the first review slice.
    #[must_use]
    fn nearby_only(&self) -> bool;

    /// Whether the page gained or lost text objects, and not only changed the text of one.
    #[must_use]
    fn targets_changed(&self) -> bool;

    /// Whether some of its texts changed while it was read and are already old.
    #[must_use]
    fn has_late_changes(&self) -> bool;
}

/// Reads the text of a window or of a page.
pub trait ReviewQueries {
    /// Its storage, which is used again.
    type Question: AskedReview;

    /// Takes the known text objects of the window without querying the tree over the bus.
    #[must_use]
    fn request_window_review(&self, origin: ReferenceObject<'_>) -> Option<Self::Question>;

    /// Opens the review in the web document that contains the focus.
    #[must_use]
    fn request_document_review(&self, origin: ReferenceObject<'_>) -> Option<Self::Question>;

    /// Releases the query in progress that belongs to a discarded view.
    fn cancel_window_review(&mut self, request: &mut Self::Question);

    /// Refresh the review sources and rediscover a changed web tree.
    fn refresh_window_review(&mut self, request: &mut Self::Question);

    /// Collects the pending ranges without blocking the reader loop.
    fn advance_window_review(&mut self, request: &mut Self::Question) -> StateReview;

    /// Prepare around the current anchor when the focused web tree is large.
    #[must_use]
    fn request_interactive_document_review(
        &self,
        origin: ReferenceObject<'_>,
    ) -> Option<Self::Question>;

    /// Read the expanded set of sources after background discovery fills the mirror.
    #[must_use]
    fn request_expanded_document_review(
        &self,
        previous: &Self::Question,
        children: Option<Range<u32>>,
    ) -> Option<Self::Question>;

    /// Read more sources within a short background turn.
    fn advance_expanded_review(&mut self, request: &mut Self::Question) -> StateReview;
}

/// Counts what a page has.
pub trait PageSummaryQueries {
    /// Its storage, which is used again.
    type Question;

    /// Prepare discovery for the loaded web document.
    #[must_use]
    fn request_page_summary(&mut self, document: ObjectId) -> Option<Self::Question>;

    /// Count the discovered roles once metadata is ready or the deadline expires.
    fn advance_page_summary(&mut self, request: &mut Self::Question) -> Poll<PageSummary>;

    /// Release any query left in flight when focus or the page changes.
    fn cancel_page_summary(&mut self, request: &mut Self::Question);
}

/// What can be known of that question: finds the headings, links and fields of a page ahead of time.
pub trait PageIndex {
    /// Check the root and revision before retaining work or using an answer.
    #[must_use]
    fn tracks(&self, mirror: &Mirror, document: ObjectId) -> bool;

    /// Report when every object of the document was indexed.
    #[must_use]
    fn complete(&self) -> bool;

    /// Report when discovery has finished adding objects to the mirror.
    #[must_use]
    fn discovered(&self) -> bool;

    /// Find the nearest match on the requested side of the review cursor.
    #[must_use]
    fn jump(
        &self,
        mirror: &Mirror,
        document: ObjectId,
        anchor: ObjectId,
        element: StructuralElement,
        direction: NavigationDirection,
    ) -> IndexedJump;

    /// Bound the children of the root that can be read around an object without a gap.
    #[must_use]
    fn readable_children(&self, mirror: &Mirror, object: ObjectId) -> Option<Range<u32>>;
}

/// Finds the headings, links and fields of a page ahead of time.
pub trait PageIndexQueries {
    /// Its storage, which is used again.
    type Index: PageIndex;

    /// Start discovering the focused document without waiting for its provider.
    #[must_use]
    fn start_document_index(&self, root: ObjectId) -> Option<Self::Index>;

    /// Populate the mirror or advance one slice of indexing work.
    fn advance_document_index(&mut self, index: &mut Self::Index);

    /// Cancel the old traversal when its document or revision changes.
    fn cancel_document_index(&mut self, index: Self::Index);

    /// Request the group of an object, or the one next to its run on that side.
    fn extend_document_index(
        &self,
        index: &mut Self::Index,
        object: ObjectId,
        side: Option<NavigationDirection>,
    ) -> bool;
}

/// Asks a page for its objects of some roles.
pub trait CollectionQueries {
    /// Its storage, which is used again.
    type Question: Default;

    /// Asks the document for the list or its match nearest to the anchor.
    ///
    /// # Errors
    /// The bus rejected the request or the reference stopped being available.
    fn start_collection(
        &mut self,
        request: &mut Self::Question,
        document: ObjectId,
        roles: &'static [Role],
        origin: CollectionOrigin,
    ) -> Result<bool, QueryRefusal>;

    /// Collects only current objects of the queried document.
    ///
    /// # Errors
    /// The connection failed while the matches were being collected.
    fn advance_collection(
        &mut self,
        request: &mut Self::Question,
        document: ObjectId,
        roles: &'static [Role],
    ) -> Result<Reply<Vec<ObjectId>>, QueryRefusal>;

    /// Recovers a previous list if its objects keep the role and the document.
    #[must_use]
    fn cached_collection(&self, document: ObjectId, roles: &[Role]) -> Option<Vec<ObjectId>>;

    /// Releases the turn when changing document or requesting another jump.
    fn cancel_collection(&mut self, request: &mut Self::Question);
}
