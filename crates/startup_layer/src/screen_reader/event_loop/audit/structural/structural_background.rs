//! Build the focused document's index after the reader handles interactive work.

use std::error::Error;
use std::ops::Range;
use std::time::{Duration, Instant};

use domain::{NavigationDirection, ObjectId, StructuralElement};
use infrastructure_atspi::navigation_target::web_document;
use infrastructure_atspi::service::{DocumentIndex, IndexedJump};
use messages::web::structural_boundary;

use super::ReaderLoop;

const REBUILD_DELAY: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(super) struct StructuralBackground {
    index: Option<DocumentIndex>,
    retry_after: Option<Instant>,
}

impl ReaderLoop {
    // Check whether the active mirror has finished background discovery.
    pub(in crate::screen_reader::event_loop) fn document_discovered(
        &self,
        document: ObjectId,
    ) -> bool {
        let mirror = self.live.service_ref().mirror();
        self.commands
            .structure
            .background
            .index
            .as_ref()
            .is_some_and(|index| index.tracks(mirror, document) && index.discovered())
    }

    // Check whether a missing match proves that the document has none.
    pub(super) fn document_indexed(&self, document: ObjectId) -> bool {
        let mirror = self.live.service_ref().mirror();
        self.commands
            .structure
            .background
            .index
            .as_ref()
            .is_some_and(|index| index.tracks(mirror, document) && index.complete())
    }

    // Bound the part of a very wide document that has no missing lines.
    pub(in super::super) fn readable_children(&self, object: ObjectId) -> Option<Range<u32>> {
        let index = self.commands.structure.background.index.as_ref()?;
        index.readable_children(self.live.service_ref().mirror(), object)
    }

    // Fetch another group only for the active review document.
    pub(in super::super) fn extend_review_document(
        &mut self,
        document: ObjectId,
        object: ObjectId,
        side: Option<NavigationDirection>,
    ) -> bool {
        let service = self.live.service_ref();
        self.commands
            .structure
            .background
            .index
            .as_mut()
            .is_some_and(|index| {
                index.tracks(service.mirror(), document)
                    && service.extend_document_index(index, object, side)
            })
    }

    // Yield discovery to focus and refresh only the current document.
    pub(in super::super::super) fn advance_structural_background(&mut self) {
        let mirror = self.live.service_ref().mirror();
        let document = self
            .focus_current()
            .and_then(|focus| web_document(mirror, focus));
        let background = &mut self.commands.structure.background;
        if background
            .index
            .as_ref()
            .is_some_and(|index| document.is_none_or(|document| !index.tracks(mirror, document)))
        {
            self.cancel_structural_background();
            self.commands.structure.background.retry_after = Some(Instant::now() + REBUILD_DELAY);
            return;
        }
        let Some(document) = document else {
            return;
        };
        if self.details.pending.is_some()
            || background
                .retry_after
                .is_some_and(|time| Instant::now() < time)
        {
            return;
        }
        let service = self.live.service();
        background.retry_after = None;
        if let Some(index) = background.index.as_mut() {
            service.advance_document_index(index);
        } else {
            background.index = service.start_document_index(document);
        }
    }

    // Release background queries when their document leaves the foreground.
    pub(in super::super::super) fn cancel_structural_background(&mut self) {
        let background = &mut self.commands.structure.background;
        if let Some(index) = background.index.take() {
            self.live.service().cancel_document_index(index);
        }
    }

    // Present indexed jumps directly without a provider request.
    pub(super) fn try_indexed_jump(
        &mut self,
        element: StructuralElement,
        anchor: ObjectId,
        direction: NavigationDirection,
    ) -> Option<Result<(), Box<dyn Error>>> {
        let root = self.commands.structure.scope?;
        let index = self.commands.structure.background.index.as_ref()?;
        let service = self.live.service_ref();
        let jump = index.jump(service.mirror(), root, anchor, element, direction);
        if matches!(jump, IndexedJump::Unavailable) {
            return None;
        }
        self.cancel_structural_query();
        let cause = self.audit_cause();
        Some(match jump {
            IndexedJump::Found(object) => self.say_structural_item(object, None, cause),
            IndexedJump::Boundary => {
                self.announce_audit_state(structural_boundary(self.voice.language()), cause)
            }
            IndexedJump::Unavailable => return None,
        })
    }
}
