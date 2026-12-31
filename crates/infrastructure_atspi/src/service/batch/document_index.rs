//! Index structural roles in a document after its mirror has been populated.

mod groups;

use application_layer::queries::{IndexedJump, PageIndex, PageIndexQueries};
use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};
use std::ops::Range;

use accessible_mirror::{
    ApplicationId, INDEXED_ROLES, Mirror,
    navigation_target::{in_password, web_document},
    page_order::{NO_STEPS, category_index, matches_role, page_order_in},
};
use domain::{NavigationDirection, ObjectId, StructuralElement};

use self::groups::RequestedGroups;
use super::window_review::discovery::{DiscoveryScope, DocumentDiscovery};
use crate::service::ServiceMirror;

const INDEX_SLICE: usize = 256;
type OrderStep = (u32, u32);
type OrderedObjects = BTreeMap<Box<[OrderStep]>, ObjectId>;

enum IndexStage {
    Discovering(Box<DocumentDiscovery>),
    Indexing(usize),
    Complete,
    Partial,
}

/// Holds one revision of the focused web document's structural index.
pub struct DocumentIndex {
    root: ObjectId,
    application: ApplicationId,
    sender: String,
    revision: u64,
    /// The objects that had come by themselves when the index was complete.
    additions: u64,
    entries: [OrderedObjects; INDEXED_ROLES.len()],
    stage: IndexStage,
    /// Some element of the page could not be put in its place.
    has_unplaced: bool,
    groups: RequestedGroups,
}

impl DocumentIndex {
    // Traverse the document from its root with the mirror's whole budget.
    fn start_discovery(&self, mirror: &Mirror) -> Option<DocumentDiscovery> {
        let (_, file_path) = mirror.reference(self.root)?;
        DocumentDiscovery::background(
            file_path,
            DiscoveryScope::Document,
            mirror.limits().objects_per_application,
        )
    }

    // Populate a bounded range of slots from the current mirror.
    fn index_slots(&mut self, mirror: &Mirror, first: usize) {
        let limit = mirror.limits().objects_per_application;
        let end = (first + INDEX_SLICE).min(limit);
        if first == 0 {
            self.additions = mirror.structural_additions(self.application);
        }
        let mut steps = NO_STEPS;
        for view in mirror.objects_in_slots(self.application, first..end) {
            if let Some(category) = INDEXED_ROLES
                .iter()
                .position(|roles| matches_role(&view, roles))
                && web_document(mirror, view.id) == Some(self.root)
            {
                match page_order_in(mirror, view.id, self.root, &mut steps) {
                    Some(order) => {
                        self.entries[category].insert(order.into(), view.id);
                    }
                    // one that has no known place now may still be the next one
                    None => self.has_unplaced |= !in_password(mirror, view.id),
                }
            }
        }
        self.stage = if end == limit && self.has_unplaced {
            IndexStage::Partial
        } else if end == limit {
            IndexStage::Complete
        } else {
            IndexStage::Indexing(end)
        };
    }
}

impl PageIndex for DocumentIndex {
    fn tracks(&self, mirror: &Mirror, document: ObjectId) -> bool {
        self.root == document
            && mirror.collection_revision(document) == Some(self.revision)
            && (!self.complete() || mirror.structural_additions(self.application) == self.additions)
    }

    fn complete(&self) -> bool {
        matches!(self.stage, IndexStage::Complete)
    }

    fn discovered(&self) -> bool {
        !matches!(self.stage, IndexStage::Discovering(_))
    }

    fn jump(
        &self,
        mirror: &Mirror,
        document: ObjectId,
        anchor: ObjectId,
        element: StructuralElement,
        direction: NavigationDirection,
    ) -> IndexedJump {
        if !matches!(self.stage, IndexStage::Complete) || !self.tracks(mirror, document) {
            return IndexedJump::Unavailable;
        }
        let mut steps = NO_STEPS;
        let (Some(category), Some(order)) = (
            category_index(element),
            page_order_in(mirror, anchor, document, &mut steps),
        ) else {
            return IndexedJump::Unavailable;
        };
        let entries = &self.entries[category];
        let candidate = match direction {
            NavigationDirection::Next => entries
                .range::<[OrderStep], _>((Excluded(order), Unbounded))
                .next(),
            NavigationDirection::Previous => entries
                .range::<[OrderStep], _>((Unbounded, Excluded(order)))
                .next_back(),
        };
        let Some((key, &id)) = candidate else {
            return IndexedJump::Boundary;
        };
        if !mirror
            .accessible_object(id)
            .is_some_and(|view| matches_role(&view, INDEXED_ROLES[category]))
            || page_order_in(mirror, id, document, &mut steps) != Some(key.as_ref())
        {
            return IndexedJump::Unavailable;
        }
        IndexedJump::Found(id)
    }

    fn readable_children(&self, mirror: &Mirror, object: ObjectId) -> Option<Range<u32>> {
        self.readable_children(mirror, object)
    }
}

impl PageIndexQueries for ServiceMirror {
    type Index = DocumentIndex;

    fn start_document_index(&self, root: ObjectId) -> Option<DocumentIndex> {
        let mirror = self.mirror();
        let (sender, _) = mirror.reference(root)?;
        let mut index = DocumentIndex {
            root,
            application: mirror.application_of(root)?,
            sender: sender.to_owned(),
            revision: mirror.collection_revision(root)?,
            additions: 0,
            entries: std::array::from_fn(|_| BTreeMap::new()),
            stage: IndexStage::Partial,
            has_unplaced: false,
            groups: RequestedGroups::default(),
        };
        let discovery = index.start_discovery(mirror)?;
        index.stage = IndexStage::Discovering(Box::new(discovery));
        index.groups.note(0);
        Some(index)
    }

    fn advance_document_index(&mut self, index: &mut DocumentIndex) {
        match &mut index.stage {
            IndexStage::Discovering(discovery) => {
                if discovery.advance(self, &index.sender, index.root) {
                    if !discovery.is_group_read {
                        index.groups.note_failure(discovery.first_child);
                    } else if discovery.has_gap {
                        index.groups.note_gap(discovery.first_child);
                    }
                    index.stage = if discovery.partial {
                        IndexStage::Partial
                    } else {
                        IndexStage::Indexing(0)
                    };
                }
            }
            IndexStage::Indexing(first) => {
                let first = *first;
                index.index_slots(self.mirror(), first);
            }
            IndexStage::Complete | IndexStage::Partial => {}
        }
    }

    fn cancel_document_index(&mut self, mut index: DocumentIndex) {
        if let IndexStage::Discovering(discovery) = &mut index.stage {
            discovery.cancel(self);
        }
    }

    fn extend_document_index(
        &self,
        index: &mut DocumentIndex,
        object: ObjectId,
        side: Option<NavigationDirection>,
    ) -> bool {
        self.extend_document_index(index, object, side)
    }
}
