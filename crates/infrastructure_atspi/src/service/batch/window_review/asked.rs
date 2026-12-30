//! What the reader can know of a review that it has asked for.

use super::source_fragments;
use accessible_mirror::Mirror;
use application_layer::queries::AskedReview;
use domain::{AccessibleEvent, ObjectId, ReferenceObject, ReviewFragment};

use super::RequestWindowReview;

impl AskedReview for RequestWindowReview {
    fn anchor(&self) -> ObjectId {
        self.anchor
    }

    fn origin(&self) -> ReferenceObject<'_> {
        ReferenceObject {
            sender: &self.origin.sender,
            path: &self.origin.file_path,
        }
    }

    fn fragments(&self) -> impl Iterator<Item = ReviewFragment<'_>> {
        self.sources.iter().flat_map(source_fragments)
    }

    fn note_event(&mut self, mirror: &Mirror, event: &AccessibleEvent<'_>) -> bool {
        self.note_event(mirror, event)
    }

    fn document_fragments(&self) -> Vec<ReviewFragment<'_>> {
        self.document_fragments()
    }

    fn nearby_only(&self) -> bool {
        self.nearby_only()
    }

    fn targets_changed(&self) -> bool {
        self.targets_changed()
    }

    fn has_late_changes(&self) -> bool {
        self.has_late_changes()
    }
}
