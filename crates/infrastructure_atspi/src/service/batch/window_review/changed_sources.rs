//! What an event leaves old in a view: only the text of the objects that have changed.

use accessible_mirror::{Mirror, page_order::is_inside};
use domain::{AccessibleEvent, ObjectId};

use super::targets;
use super::{RequestWindowReview, ReviewScope};

/// Texts that a whole page reads again because they changed. After them it takes what it has.
const MAXIMUM_REREADS: u8 = 64;

impl RequestWindowReview {
    // Keeps the healthy results and expires only the objects that changed.
    pub(in crate::service) fn note_event(
        &mut self,
        mirror: &Mirror,
        event: &AccessibleEvent<'_>,
    ) -> bool {
        if event.source.sender != self.origin.sender {
            return false;
        }
        let id = mirror.id_of(event.source.sender, event.source.file_path);
        // In document review the paragraph owns its static child's text.
        let id = id.map(|object| self.source_object(mirror, object));
        let changes_targets = targets::changes_review_targets(event)
            && id.is_some_and(|id| {
                self.sources.iter().any(|source| source.id == id)
                    || self.contains_review_target(mirror, id)
            });
        self.targets_changed |= changes_targets;
        if !changes_targets && !targets::changes_review_content(event) {
            return false;
        }
        if let Some(index) = self.sources.iter().position(|source| Some(source.id) == id) {
            self.read_again(index);
            return true;
        }
        let renames_target = self
            .links
            .as_mut()
            .is_some_and(|links| id.is_some_and(|id| links.forget_target(id)));
        changes_targets || renames_target
    }

    // Forget the text of an object, and also the one that is on its way.
    fn read_again(&mut self, index: usize) {
        if self.is_expanded() {
            if self.rereads == MAXIMUM_REREADS {
                return;
            }
            self.rereads += 1;
        }
        let Some(source) = self.sources.get_mut(index) else {
            return;
        };
        source.content = None;
        if let Some(active) = self.active.as_mut().filter(|active| active.id == source.id) {
            active.stale = true;
        }
        self.next_source = self.next_source.min(index);
    }

    // Follow the same parent selection used when building the review.
    fn source_object(&self, mirror: &Mirror, object: ObjectId) -> ObjectId {
        let expanded = self.is_expanded();
        if self.scope != ReviewScope::Document {
            return object;
        }
        mirror
            .accessible_object(object)
            .filter(|view| targets::repeats_parent_text(mirror, view, expanded))
            .and_then(|view| view.parent_node)
            .unwrap_or(object)
    }

    // Include changes inside nested documents in the parent review.
    fn contains_review_target(&self, mirror: &Mirror, id: ObjectId) -> bool {
        match self.scope {
            ReviewScope::Window => targets::review_root(mirror, id, self.scope) == Some(self.root),
            ReviewScope::Document => is_inside(mirror, id, self.root),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::incremental::test_suite::{review, source};
    use super::super::{ActiveReview, RequestReview};
    use super::*;
    use application_layer::queries::StateReview;
    use domain::ReferenceObject;

    // A page of three paragraphs that is reading the last one.
    fn page() -> RequestWindowReview {
        let complete = Some(StateReview::CompleteState);
        let mut page = review(
            Some(7),
            vec![source(2, complete), source(3, complete), source(4, None)],
        );
        let object = ReferenceObject {
            sender: ":1.1",
            file_path: "/4",
        };
        page.next_source = 3;
        page.active = Some(ActiveReview {
            id: page.sources[2].id,
            index: 2,
            request: Box::new(RequestReview::new_document_lines(object)),
            stale: false,
        });
        page
    }

    // Only the paragraph that changed is read again, before or after its answer.
    #[test]
    fn a_changed_paragraph_goes_back_to_its_turn() {
        let mut page = page();
        page.read_again(1);
        assert!(page.sources[0].content.is_some() && page.sources[1].content.is_none());
        assert_eq!(page.next_source, 1);
        assert!(!page.active.as_ref().unwrap().stale);
        page.read_again(2);
        assert!(page.active.as_ref().unwrap().stale);
        assert_eq!(page.next_source, 1);
    }

    // A paragraph that never stops changing does not keep the page from being read.
    #[test]
    fn a_page_reads_again_a_limited_number_of_times() {
        let mut page = page();
        page.rereads = MAXIMUM_REREADS;
        page.read_again(1);
        page.read_again(2);
        assert!(page.sources[1].content.is_some());
        assert!(!page.active.as_ref().unwrap().stale);
        assert_eq!(page.next_source, 3);
    }
}
