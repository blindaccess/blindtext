//! Index structural roles in a document after its mirror has been populated.

mod groups;

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};

use domain::{NavigationDirection, ObjectId, Role, StructuralElement};

use self::groups::RequestedGroups;
use super::collection::matches_role;
use super::window_review::discovery::{DiscoveryScope, DocumentDiscovery};
use super::window_review::targets::document_order_in;
use crate::mirror::{ApplicationId, Mirror};
use crate::navigation_target::{HEIGHT_MAXIMUM, web_document};
use crate::service::ServiceMirror;

const INDEX_SLICE: usize = 256;
type OrderStep = (u32, u32);
type OrderedObjects = BTreeMap<Box<[OrderStep]>, ObjectId>;

// Map each supported category to its own ordered entries.
const CATEGORIES: [&[Role]; 4] = [
    &[Role::Title],
    &[Role::Link],
    &[
        Role::FieldOfText,
        Role::FrameCombined,
        Role::ControlButton,
        Role::CheckboxOfVerification,
        Role::ButtonOfOption,
        Role::FieldNumeric,
    ],
    &[Role::Grid, Role::TableInTree],
];

// Use the same role sets for provider requests and the local index.
#[must_use]
pub const fn structural_roles(element: StructuralElement) -> Option<&'static [Role]> {
    let Some(category) = category_index(element) else {
        return None;
    };
    Some(CATEGORIES[category])
}

/// Compares where two objects are in a document. One without a known place goes last.
#[must_use]
pub fn compare_places(
    mirror: &Mirror,
    document: ObjectId,
    (first, second): (Option<ObjectId>, Option<ObjectId>),
) -> Ordering {
    let (mut one, mut two) = ([(0, 0); HEIGHT_MAXIMUM], [(0, 0); HEIGHT_MAXIMUM]);
    let first = first.and_then(|id| document_order_in(mirror, id, document, &mut one));
    let second = second.and_then(|id| document_order_in(mirror, id, document, &mut two));
    match (first, second) {
        (Some(first), Some(second)) => first.cmp(second),
        _ => second.is_some().cmp(&first.is_some()),
    }
}

// Select a category without examining unrelated roles.
const fn category_index(element: StructuralElement) -> Option<usize> {
    Some(match element {
        StructuralElement::Title => 0,
        StructuralElement::Link => 1,
        StructuralElement::FieldOfForm => 2,
        StructuralElement::Grid => 3,
        _ => return None,
    })
}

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
    entries: [OrderedObjects; CATEGORIES.len()],
    stage: IndexStage,
    groups: RequestedGroups,
}

/// A local jump may hit a boundary or need the provider's current tree.
pub enum IndexedJump {
    Unavailable,
    Boundary,
    Found(ObjectId),
}

/// Whether the objects of a role are among the destinations of an index.
pub(crate) fn is_indexed(role: Role) -> bool {
    CATEGORIES.iter().any(|roles| roles.contains(&role))
}

impl DocumentIndex {
    /// Check the root and revision before retaining work or using an answer.
    #[must_use]
    pub fn tracks(&self, mirror: &Mirror, document: ObjectId) -> bool {
        self.root == document
            && mirror.collection_revision(document) == Some(self.revision)
            && (!self.complete() || mirror.structural_additions(self.application) == self.additions)
    }

    /// Report when every object of the document was indexed.
    #[must_use]
    pub fn complete(&self) -> bool {
        matches!(self.stage, IndexStage::Complete)
    }

    /// Report when discovery has finished adding objects to the mirror.
    #[must_use]
    pub fn discovered(&self) -> bool {
        !matches!(self.stage, IndexStage::Discovering(_))
    }

    /// Find the nearest match on the requested side of the review cursor.
    #[must_use]
    pub fn jump(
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
        let mut steps = [(0, 0); HEIGHT_MAXIMUM];
        let (Some(category), Some(order)) = (
            category_index(element),
            document_order_in(mirror, anchor, document, &mut steps),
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
            .is_some_and(|view| matches_role(&view, CATEGORIES[category]))
            || document_order_in(mirror, id, document, &mut steps) != Some(key.as_ref())
        {
            return IndexedJump::Unavailable;
        }
        IndexedJump::Found(id)
    }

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
        let mut steps = [(0, 0); HEIGHT_MAXIMUM];
        for view in mirror.objects_in_slots(self.application, first..end) {
            if let Some(category) = CATEGORIES
                .iter()
                .position(|roles| matches_role(&view, roles))
                && web_document(mirror, view.id) == Some(self.root)
                && let Some(order) = document_order_in(mirror, view.id, self.root, &mut steps)
            {
                self.entries[category].insert(order.into(), view.id);
            }
        }
        self.stage = if end == limit {
            IndexStage::Complete
        } else {
            IndexStage::Indexing(end)
        };
    }
}

impl ServiceMirror {
    /// Start discovering the focused document without waiting for its provider.
    #[must_use]
    pub fn start_document_index(&self, root: ObjectId) -> Option<DocumentIndex> {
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
            groups: RequestedGroups::default(),
        };
        let discovery = index.start_discovery(mirror)?;
        index.stage = IndexStage::Discovering(Box::new(discovery));
        index.groups.note(0);
        Some(index)
    }

    /// Populate the mirror or advance one slice of indexing work.
    pub fn advance_document_index(&mut self, index: &mut DocumentIndex) {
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

    /// Cancel the old traversal when its document or revision changes.
    pub fn cancel_document_index(&mut self, mut index: DocumentIndex) {
        if let IndexStage::Discovering(discovery) = &mut index.stage {
            discovery.cancel(self);
        }
    }
}
