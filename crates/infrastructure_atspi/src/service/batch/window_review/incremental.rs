//! Prepare nearby review lines before reading the expanded document.

use std::collections::BTreeMap;
use std::ops::Range;
use std::time::{Duration, Instant};

use accessible_mirror::{
    Mirror,
    page_order::{NO_STEPS, is_inside, page_order_in},
};
use domain::{ObjectId, ReferenceObject, Role, object_current};

use super::embedded::DocumentLinks;
use super::targets;
use super::{RequestWindowReview, ReviewScope, WindowReviewSource};
use crate::review_content::{reuse_completed_sources, reviewable_document_text};
use crate::service::ServiceMirror;
use application_layer::queries::{ReviewQueries, StateReview};

const NEARBY_SOURCES: usize = 6;
const EXPANDED_REVIEW_SLICE: Duration = Duration::from_micros(500);
type NearSources = BTreeMap<Box<[(u32, u32)]>, ObjectId>;

// Distinguish ordinary review, initial nearby lines, and the expanded document.
#[derive(Clone, Copy)]
pub(super) enum DocumentExtent {
    Standard,
    Nearby,
    Expanded {
        limit: usize,
        children: Option<(u32, u32)>,
    },
}

impl DocumentExtent {
    // Bound the source list by the kind of review being prepared.
    pub(super) const fn source_limit(self) -> usize {
        match self {
            Self::Standard | Self::Nearby => targets::MAXIMUM_REVIEW_SOURCES,
            Self::Expanded { limit, .. } => limit,
        }
    }

    // Keep out the lines beyond a part of the page that was not read.
    pub(super) fn includes(self, order: &[(u32, u32)]) -> bool {
        let Self::Expanded {
            children: Some((first, end)),
            ..
        } = self
        else {
            return true;
        };
        order
            .first()
            .is_none_or(|(index, _)| (first..end).contains(index))
    }
}

impl RequestWindowReview {
    /// Report whether this request contains only the first review slice.
    #[must_use]
    pub(in crate::service) const fn nearby_only(&self) -> bool {
        matches!(self.extent, DocumentExtent::Nearby)
    }
}

impl ServiceMirror {
    /// Prepare around the current anchor when the focused web tree is large.
    #[must_use]
    pub(in crate::service) fn request_interactive_document_review(
        &self,
        origin: ReferenceObject<'_>,
    ) -> Option<RequestWindowReview> {
        let mut request = self.request_document_review(origin)?;
        let mirror = self.mirror();
        let root = mirror.accessible_object(request.root)?;
        let resembles_large_tree = root.amount_children.is_some_and(|count| {
            usize::try_from(count).is_ok_and(|count| count > targets::MAXIMUM_REVIEW_SOURCES)
        }) || request.sources.len() == targets::MAXIMUM_REVIEW_SOURCES;
        if resembles_large_tree {
            let nearby = nearby_sources(mirror, &request);
            if !nearby.is_empty() {
                request.sources = nearby;
                request.discovery = None;
                request.extent = DocumentExtent::Nearby;
            }
        }
        Some(request)
    }

    /// Read the expanded set of sources after background discovery fills the mirror.
    #[must_use]
    pub(in crate::service) fn request_expanded_document_review(
        &self,
        previous: &RequestWindowReview,
        children: Option<Range<u32>>,
    ) -> Option<RequestWindowReview> {
        let extent = DocumentExtent::Expanded {
            limit: self.mirror().limits().objects_per_application,
            children: children.map(|children| (children.start, children.end)),
        };
        let (_, origin) = previous.live_origin(self.mirror());
        let origin = ReferenceObject {
            sender: &origin.sender,
            path: &origin.path,
        };
        let mut request = self.request_review_scope(origin, ReviewScope::Document, extent)?;
        reuse_document_sources(previous, &mut request);
        Some(request)
    }

    /// Read more sources within a short background turn.
    pub(in crate::service) fn advance_expanded_review(
        &mut self,
        request: &mut RequestWindowReview,
    ) -> StateReview {
        let slice = Instant::now() + EXPANDED_REVIEW_SLICE;
        while Instant::now() < request.deadline.min(slice) {
            if request.active.is_none() && !self.start_next_review(request) {
                if !self.advance_document_links(request) {
                    return StateReview::InProgress;
                }
                return self.finish_expanded_review(request);
            }
            if self.advance_review_source(request) == StateReview::InProgress {
                return StateReview::InProgress;
            }
        }
        if Instant::now() < request.deadline {
            return StateReview::InProgress;
        }
        // the objects inside the text that nobody reached are missing from it
        let mirror = self.mirror();
        request.partial |= match &request.links {
            Some(links) => links.has_waiting(),
            None => DocumentLinks::new(mirror, &request.sources, true).has_waiting(),
        };
        self.finish_expanded_review(request)
    }

    // Close outstanding work and publish the prepared text.
    fn finish_expanded_review(&mut self, request: &mut RequestWindowReview) -> StateReview {
        self.cancel_window_review(request);
        request.in_progress = false;
        request.status()
    }
}

// Retain complete, immutable ranges belonging to this same document revision.
fn reuse_document_sources(previous: &RequestWindowReview, request: &mut RequestWindowReview) {
    if previous.scope != ReviewScope::Document
        || previous.root != request.root
        || previous.collection_revision.is_none()
        || previous.collection_revision != request.collection_revision
        || previous.targets_changed
        || previous.in_progress
    {
        return;
    }
    request.next_source = reuse_completed_sources(&previous.sources, &mut request.sources);
}

// Keep the nearest reviewable objects on each side of the cursor.
fn nearby_sources(mirror: &Mirror, request: &RequestWindowReview) -> Vec<WindowReviewSource> {
    let mut root_steps = NO_STEPS;
    let Some(anchor_order) = page_order_in(mirror, request.anchor, request.root, &mut root_steps)
    else {
        return Vec::new();
    };
    let Some(application) = mirror.application_of(request.anchor) else {
        return Vec::new();
    };
    let mut before = NearSources::new();
    let mut after = NearSources::new();
    let mut steps = NO_STEPS;
    for view in mirror
        .objects_of(application)
        .filter(|view| reviewable_document_text(view, false))
    {
        if view.role == Role::DocumentWeb
            || !object_current(view.states)
            || !is_inside(mirror, view.id, request.root)
            || targets::repeats_parent_text(mirror, &view, false)
        {
            continue;
        }
        if let Some(order) = page_order_in(mirror, view.id, request.root, &mut steps) {
            if order < anchor_order {
                keep_nearby(&mut before, order, view.id, true);
            } else {
                keep_nearby(&mut after, order, view.id, false);
            }
        }
    }
    before
        .into_values()
        .chain(after.into_values())
        .map(|id| WindowReviewSource { id, content: None })
        .collect()
}

// Limit allocation and retain the end closest to the anchor.
fn keep_nearby(sources: &mut NearSources, order: &[(u32, u32)], id: ObjectId, before: bool) {
    if sources.len() < NEARBY_SOURCES {
        sources.insert(order.into(), id);
        return;
    }
    if before {
        if sources
            .first_key_value()
            .is_some_and(|(key, _)| key.as_ref() < order)
        {
            sources.pop_first();
            sources.insert(order.into(), id);
        }
    } else if sources
        .last_key_value()
        .is_some_and(|(key, _)| key.as_ref() > order)
    {
        sources.pop_last();
        sources.insert(order.into(), id);
    }
}

#[cfg(test)]
pub(super) mod test_suite {
    use std::sync::Arc;

    use super::super::origin::AnchorCheck;
    use super::*;
    use crate::access_path::AccessibleObject;
    use crate::review_content::WindowReviewContent;

    // Build a completed or queued review without opening any provider connection.
    pub(in super::super) fn review(
        collection_revision: Option<u64>,
        sources: Vec<WindowReviewSource>,
    ) -> RequestWindowReview {
        let root = ObjectId::new(1).unwrap();
        RequestWindowReview {
            origin: AccessibleObject {
                sender: ":1.1".to_owned(),
                path: "/org/a11y/atspi/accessible/root".to_owned(),
            },
            anchor: root,
            anchor_check: AnchorCheck::Done,
            root,
            collection_revision,
            scope: ReviewScope::Document,
            sources,
            next_source: 0,
            extent: DocumentExtent::Expanded {
                limit: 64,
                children: None,
            },
            discovery: None,
            links: None,
            active: None,
            deadline: Instant::now(),
            targets_changed: false,
            partial: false,
            in_progress: false,
            rereads: 0,
            changed_late: Vec::new(),
            awakening: super::super::Awakening::default(),
        }
    }

    // A complete source has immutable ranges; partial or invalidated sources require a query.
    pub(in super::super) fn source(id: u32, status: Option<StateReview>) -> WindowReviewSource {
        WindowReviewSource {
            id: ObjectId::new(id).unwrap(),
            content: status.map(|status| {
                Arc::new(WindowReviewContent {
                    fragments: Vec::new(),
                    x: None,
                    status,
                })
            }),
        }
    }

    // The new group skips the completed prefix and keeps the old review readable.
    #[test]
    fn expansion_reuses_only_complete_ranges_in_same_revision() {
        let previous = review(
            Some(7),
            vec![
                source(2, Some(StateReview::CompleteState)),
                source(3, Some(StateReview::Partial)),
                source(4, None),
            ],
        );
        let mut next = review(
            Some(7),
            vec![
                source(2, None),
                source(3, None),
                source(4, None),
                source(5, None),
            ],
        );
        reuse_document_sources(&previous, &mut next);
        assert!(Arc::ptr_eq(
            previous.sources[0].content.as_ref().unwrap(),
            next.sources[0].content.as_ref().unwrap()
        ));
        assert_eq!(next.next_source, 1);
        assert!(
            next.sources[1..]
                .iter()
                .all(|source| source.content.is_none())
        );
    }

    // Never carry text across a changed or unidentified document revision.
    #[test]
    fn changed_revision_rebuilds_all_review_sources() {
        let previous = review(Some(7), vec![source(2, Some(StateReview::CompleteState))]);
        for collection_revision in [Some(8), None] {
            let mut next = review(collection_revision, vec![source(2, None)]);
            reuse_document_sources(&previous, &mut next);
            assert!(next.sources[0].content.is_none());
            assert_eq!(next.next_source, 0);
        }
    }

    // A target invalidation prevents the uncommitted expansion from inheriting old content.
    #[test]
    fn target_invalidation_prevents_review_reuse() {
        let mut previous = review(Some(7), vec![source(2, Some(StateReview::CompleteState))]);
        previous.targets_changed = true;
        let mut next = review(Some(7), vec![source(2, None)]);
        reuse_document_sources(&previous, &mut next);
        assert!(next.sources[0].content.is_none());
    }
}
