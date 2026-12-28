mod changed_sources;
pub(super) mod discovery;
mod embedded;
mod fragments;
mod incremental;
mod origin;
mod summary;
pub(super) mod targets;

pub use summary::RequestPageSummary;

use std::sync::Arc;
use std::time::{Duration, Instant};

use domain::{ObjectId, ReviewCoordinates, ReviewFragment, ReviewPoint};

use self::discovery::{DiscoveryScope, DocumentDiscovery};
use self::embedded::DocumentLinks;
use self::incremental::DocumentExtent;
use self::origin::AnchorCheck;
use super::audit::{Awakening, ReviewScope};
use super::selection_text::walk::counts_in_utf16;
use super::{RequestReview, StateReview};
use crate::access_path::AccessibleObject;
use crate::input_event::ReferenceObject;
use crate::mirror::Mirror;
use crate::review_content::{WindowReviewContent, WindowReviewSource};
use crate::service::ServiceMirror;

const REVIEW_WINDOW_TIMEOUT: Duration = Duration::from_secs(1);
const EXPANDED_REVIEW_TIMEOUT: Duration = Duration::from_secs(90);

// Keeps a view of the window with the text grouped by object.
pub struct RequestWindowReview {
    origin: AccessibleObject,
    anchor: ObjectId,
    anchor_check: AnchorCheck,
    root: ObjectId,
    collection_revision: Option<u64>,
    scope: ReviewScope,
    sources: Vec<WindowReviewSource>,
    next_source: usize,
    extent: DocumentExtent,
    discovery: Option<Box<DocumentDiscovery>>,
    links: Option<Box<DocumentLinks>>,
    active: Option<ActiveReview>,
    deadline: Instant,
    targets_changed: bool,
    partial: bool,
    in_progress: bool,
    rereads: u8,
    awakening: Awakening,
}

// Associates the query in flight with a current mirror identifier.
struct ActiveReview {
    id: ObjectId,
    index: usize,
    request: Box<RequestReview>,
    stale: bool,
}

impl RequestWindowReview {
    // Keep the active slot fast and recover its index after target refresh.
    fn source_for_active(&mut self, active: &ActiveReview) -> Option<&mut WindowReviewSource> {
        let index = if self
            .sources
            .get(active.index)
            .is_some_and(|source| source.id == active.id)
        {
            active.index
        } else {
            self.sources
                .iter()
                .position(|source| source.id == active.id)?
        };
        self.sources.get_mut(index)
    }

    // Start discovery from the document on the original provider.
    fn new_document_discovery(&self, mirror: &Mirror) -> Option<Box<DocumentDiscovery>> {
        let (sender, file_path) = mirror.reference(self.root)?;
        if sender != self.origin.sender {
            return None;
        }
        DocumentDiscovery::new(file_path, DiscoveryScope::DocumentWithFrames).map(Box::new)
    }

    // Identifies the object that had focus when the review was opened.
    #[must_use]
    pub fn anchor(&self) -> ObjectId {
        self.anchor
    }

    // Identifies the original reference to confirm it is still available.
    #[must_use]
    pub fn origin(&self) -> ReferenceObject<'_> {
        ReferenceObject {
            sender: &self.origin.sender,
            file_path: &self.origin.file_path,
        }
    }

    // Exposes the fragments with the object each offset belongs to.
    pub fn fragments(&self) -> impl Iterator<Item = ReviewFragment<'_>> {
        self.sources.iter().flat_map(source_fragments)
    }

    const fn is_expanded(&self) -> bool {
        matches!(self.extent, DocumentExtent::Expanded { .. })
    }

    // Determines whether a complete, partial, or empty view was obtained due to a failure.
    fn status(&self) -> StateReview {
        let mut incomplete =
            self.partial || self.links.as_ref().is_some_and(|links| links.unfinished);
        let mut has_text = false;
        for source in &self.sources {
            let Some(content) = &source.content else {
                incomplete = true;
                continue;
            };
            incomplete |= content.status != StateReview::CompleteState;
            has_text |= !content.fragments.is_empty();
        }
        match (incomplete, has_text) {
            (false, _) => StateReview::CompleteState,
            (true, true) => StateReview::Partial,
            (true, false) => StateReview::FailedAttempt,
        }
    }
}

// Associates the span with the object and the offset that the provider reported.
fn source_fragments(source: &WindowReviewSource) -> impl Iterator<Item = ReviewFragment<'_>> {
    measured_fragments(source).map(|(fragment, _)| fragment)
}

// The same spans, with whether the provider counts some of their characters as two.
fn measured_fragments(
    source: &WindowReviewSource,
) -> impl Iterator<Item = (ReviewFragment<'_>, bool)> {
    source.content.iter().flat_map(move |content| {
        content.fragments.iter().map(|fragment| {
            let span = ReviewFragment {
                text: fragment.spoken_text.as_str(),
                window_position: content
                    .x
                    .zip(fragment.strip_off)
                    .map(|(x, band)| ReviewCoordinates { x, y: band.y }),
                source: ReviewPoint {
                    object: source.id,
                    offset: fragment.range_extent.startup_state(),
                },
                continues_line: false,
            };
            let is_wide = counts_in_utf16(span.text, fragment.range_extent.sequence_length());
            (span, is_wide)
        })
    })
}

impl ServiceMirror {
    // Takes the known text objects of the window without querying the tree over the bus.
    #[must_use]
    pub fn request_window_review(
        &self,
        origin: ReferenceObject<'_>,
    ) -> Option<RequestWindowReview> {
        self.request_review_scope(origin, ReviewScope::Window, DocumentExtent::Standard)
    }

    // Opens the review in the web document that contains the focus.
    #[must_use]
    pub fn request_document_review(
        &self,
        origin: ReferenceObject<'_>,
    ) -> Option<RequestWindowReview> {
        self.request_review_scope(origin, ReviewScope::Document, DocumentExtent::Standard)
    }

    // Prepare the requested extent directly and retain the original anchor.
    fn request_review_scope(
        &self,
        origin: ReferenceObject<'_>,
        scope: ReviewScope,
        extent: DocumentExtent,
    ) -> Option<RequestWindowReview> {
        let anchor = self.mirror.id_de(origin.sender, origin.file_path)?;
        let root = match scope {
            ReviewScope::Window => {
                targets::review_root(&self.mirror, anchor, scope).unwrap_or(anchor)
            }
            ReviewScope::Document => targets::review_root(&self.mirror, anchor, scope)?,
        };
        let expanded = matches!(extent, DocumentExtent::Expanded { .. });
        let timeout = if expanded {
            EXPANDED_REVIEW_TIMEOUT
        } else {
            REVIEW_WINDOW_TIMEOUT
        };
        let mut request = RequestWindowReview {
            origin: AccessibleObject {
                sender: origin.sender.to_owned(),
                file_path: origin.file_path.to_owned(),
            },
            anchor,
            anchor_check: AnchorCheck::Pending,
            root,
            collection_revision: self.mirror.collection_revision(root),
            scope,
            sources: Vec::new(),
            next_source: 0,
            extent,
            discovery: None,
            links: None,
            active: None,
            deadline: Instant::now() + timeout,
            targets_changed: true,
            partial: false,
            in_progress: true,
            rereads: 0,
            awakening: Awakening::default(),
        };
        targets::refresh_review_targets(&self.mirror, &mut request);
        if matches!(scope, ReviewScope::Document) && !expanded {
            request.discovery = request.new_document_discovery(&self.mirror);
        }
        Some(request)
    }

    // Releases the query in progress that belongs to a discarded view.
    pub fn cancel_window_review(&mut self, request: &mut RequestWindowReview) {
        if let Some(mut discovery) = request.discovery.take() {
            discovery.cancel(self);
        }
        if let Some(links) = request.links.as_mut() {
            links.cancel(self);
        }
        self.cancel_anchor_check(request);
        self.cancel_active_review(request);
    }

    // Releases the pending text without discarding the document traversal.
    fn cancel_active_review(&mut self, request: &mut RequestWindowReview) {
        if let Some(mut active) = request.active.take() {
            self.cancel_review(&mut active.request);
        }
    }

    // Refresh the review sources and rediscover a changed web tree.
    pub fn refresh_window_review(&mut self, request: &mut RequestWindowReview) {
        if let Some(mut links) = request.links.take() {
            links.cancel(self);
        }
        (request.anchor, request.origin) = request.live_origin(&self.mirror);
        if !request.in_progress {
            request.deadline = Instant::now() + REVIEW_WINDOW_TIMEOUT;
            request.in_progress = true;
        }
        if request.targets_changed && request.scope == ReviewScope::Document {
            if let Some(mut discovery) = request.discovery.take() {
                discovery.cancel(self);
            }
            request.discovery = request.new_document_discovery(&self.mirror);
        }
        targets::refresh_review_targets(&self.mirror, request);
        request.next_source = 0;
        request.anchor_check.start_again();
        if request.active.as_ref().is_some_and(|active| {
            active.stale || !request.sources.iter().any(|source| source.id == active.id)
        }) {
            self.cancel_active_review(request);
        }
    }

    // Collects the pending ranges without blocking the reader loop.
    pub fn advance_window_review(&mut self, request: &mut RequestWindowReview) -> StateReview {
        if !self.confirm_anchor(request) || !self.advance_document_discovery(request) {
            return StateReview::InProgress;
        }
        while Instant::now() < request.deadline {
            if request.active.is_none() && !self.start_next_review(request) {
                break;
            }
            if self.advance_review_source(request) == StateReview::InProgress {
                return StateReview::InProgress;
            }
        }
        if request.scope == ReviewScope::Document && !self.advance_document_links(request) {
            return StateReview::InProgress;
        }
        self.cancel_window_review(request);
        request.in_progress = false;
        request.status()
    }

    // Resolves the embedded objects once the lines are obtained.
    fn advance_document_links(&mut self, request: &mut RequestWindowReview) -> bool {
        let links = request.links.get_or_insert_with(|| {
            let expanded = matches!(request.extent, DocumentExtent::Expanded { .. });
            Box::new(DocumentLinks::new(&self.mirror, &request.sources, expanded))
        });
        links.advance(self, request.deadline)
    }

    // Adds to the reading set the nodes the provider replied with.
    fn advance_document_discovery(&mut self, request: &mut RequestWindowReview) -> bool {
        let Some(discovery) = request.discovery.as_mut() else {
            return true;
        };
        if !discovery.advance(self, &request.origin.sender, request.root) {
            return false;
        }
        let partial = discovery.partial;
        request.discovery = None;
        request.targets_changed = true;
        targets::refresh_review_targets(&self.mirror, request);
        request.next_source = 0;
        request.partial |= partial;
        true
    }

    // Requests the next object whose text is missing or has gone stale.
    fn start_next_review(&self, request: &mut RequestWindowReview) -> bool {
        while let Some(source) = request.sources.get_mut(request.next_source) {
            request.next_source += 1;
            if source.content.is_some() {
                continue;
            }
            if let Some((sender, file_path)) = self.mirror.reference(source.id) {
                let object = ReferenceObject { sender, file_path };
                let mut text = match request.scope {
                    ReviewScope::Window => RequestReview::new_item(object),
                    ReviewScope::Document => RequestReview::new_document_lines(object),
                };
                text.awakening = request.awakening;
                request.active = Some(ActiveReview {
                    id: source.id,
                    index: request.next_source - 1,
                    request: Box::new(text),
                    stale: false,
                });
                return true;
            }
            source.content = Some(Arc::new(WindowReviewContent {
                fragments: Vec::new(),
                x: None,
                status: StateReview::FailedAttempt,
            }));
        }
        false
    }

    // Incorporates a result while keeping the fragments of the other objects.
    fn advance_review_source(&mut self, request: &mut RequestWindowReview) -> StateReview {
        let Some(active) = request.active.as_mut() else {
            return StateReview::FailedAttempt;
        };
        let status = self
            .advance_review(&mut active.request)
            .unwrap_or(StateReview::FailedAttempt);
        request.awakening = active.request.awakening;
        // A text that changed after it was asked is asked again in its turn.
        if status != StateReview::InProgress
            && let Some(mut active) = request.active.take().filter(|active| !active.stale)
            && let Some(source) = request.source_for_active(&active)
        {
            source.content = Some(Arc::new(WindowReviewContent {
                fragments: active.request.take_fragments(),
                x: self.mirror.extents(source.id).map(|extents| extents.x),
                status,
            }));
            let (id, content) = (source.id, source.content.clone());
            if let Some(links) = request.links.as_mut() {
                links.read_again(&self.mirror, &WindowReviewSource { id, content });
            }
        }
        status
    }
}
