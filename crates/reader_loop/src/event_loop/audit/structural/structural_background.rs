//! Build the focused document's index after the reader handles interactive work.

use std::ops::Range;
use std::time::{Duration, Instant};

use crate::applications::DocumentIndex;
use accessible_mirror::navigation_target::web_document;
use application_layer::queries::{IndexedJump, PageIndex, PageIndexQueries};
use domain::{NavigationDirection, ObjectId, StructuralElement};
use messages::web::structural_boundary;

use super::{Answer, Desk, Review};

const REBUILD_DELAY: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(super) struct StructuralBackground {
    index: Option<DocumentIndex>,
    retry_after: Option<Instant>,
}

impl Review {
    // Check whether the active mirror has finished background discovery.
    pub(in crate::event_loop) fn document_discovered(
        &self,
        desk: &Desk,
        document: ObjectId,
    ) -> bool {
        let mirror = desk.live.service_ref().mirror();
        self.structure
            .background
            .index
            .as_ref()
            .is_some_and(|index| index.tracks(mirror, document) && index.discovered())
    }

    // Check whether a missing match proves that the document, or a dialog of it, has none. The index is of
    // the whole page.
    pub(super) fn document_indexed(&self, desk: &Desk, scope: ObjectId) -> bool {
        let mirror = desk.live.service_ref().mirror();
        let document = web_document(mirror, scope).unwrap_or(scope);
        self.structure
            .background
            .index
            .as_ref()
            .is_some_and(|index| index.tracks(mirror, document) && index.complete())
    }

    // Bound the part of a very wide document that has no missing lines.
    pub(in super::super) fn readable_children(
        &self,
        desk: &Desk,
        object: ObjectId,
    ) -> Option<Range<u32>> {
        let index = self.structure.background.index.as_ref()?;
        index.readable_children(desk.live.service_ref().mirror(), object)
    }

    // Fetch another group only for the active review document.
    pub(in super::super) fn extend_review_document(
        &mut self,
        desk: &mut Desk,
        document: ObjectId,
        object: ObjectId,
        side: Option<NavigationDirection>,
    ) -> bool {
        let service = desk.live.service_ref();
        self.structure
            .background
            .index
            .as_mut()
            .is_some_and(|index| {
                index.tracks(service.mirror(), document)
                    && service.extend_document_index(index, object, side)
            })
    }

    // Yield discovery to focus and refresh only the current document.
    pub(in super::super::super) fn advance_structural_background(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        is_free: bool,
    ) {
        let mirror = desk.live.service_ref().mirror();
        let document = focus.and_then(|focus| web_document(mirror, focus));
        let background = &mut self.structure.background;
        if background
            .index
            .as_ref()
            .is_some_and(|index| document.is_none_or(|document| !index.tracks(mirror, document)))
        {
            self.cancel_structural_background(desk);
            self.structure.background.retry_after = Some(Instant::now() + REBUILD_DELAY);
            return;
        }
        let Some(document) = document else {
            return;
        };
        if !is_free
            || background
                .retry_after
                .is_some_and(|time| Instant::now() < time)
        {
            return;
        }
        let service = desk.live.service();
        background.retry_after = None;
        if let Some(index) = background.index.as_mut() {
            service.advance_document_index(index);
        } else {
            background.index = service.start_document_index(document);
        }
    }

    // Release background queries when their document leaves the foreground.
    pub(in super::super::super) fn cancel_structural_background(&mut self, desk: &mut Desk) {
        let background = &mut self.structure.background;
        if let Some(index) = background.index.take() {
            desk.live.service().cancel_document_index(index);
        }
    }

    // Present indexed jumps directly without a provider request.
    pub(super) fn try_indexed_jump(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        element: StructuralElement,
        anchor: ObjectId,
        direction: NavigationDirection,
    ) -> Option<Answer> {
        let root = self.structure.scope?;
        let index = self.structure.background.index.as_ref()?;
        let service = desk.live.service_ref();
        let jump = index.jump(service.mirror(), root, anchor, element, direction);
        if matches!(jump, IndexedJump::Unavailable) {
            return None;
        }
        self.cancel_structural_query(desk);
        let cause = desk.new_cause();
        Some(match jump {
            IndexedJump::Found(object) => {
                self.say_structural_item(desk, focus, object, None, cause)
            }
            IndexedJump::Boundary => desk.say(structural_boundary(desk.language), cause),
            IndexedJump::Unavailable => return None,
        })
    }
}
