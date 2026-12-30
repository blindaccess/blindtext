//! What an event leaves old in a view: only the text of the objects that have changed.

use accessible_mirror::{Mirror, page_order::is_inside};
use domain::{AccessibleEvent, ObjectId};

use super::targets;
use super::{DocumentExtent, RequestWindowReview, ReviewScope};

/// Texts that a whole page reads again because they changed, before it can be read. After them it takes what it
/// has, and the changes wait for the next question of the user.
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
        let id = mirror.id_of(event.source.sender, event.source.path);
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
        let Some(source) = self.sources.get_mut(index) else {
            return;
        };
        if self.in_progress && matches!(self.extent, DocumentExtent::Expanded { .. }) {
            if self.rereads == MAXIMUM_REREADS {
                if !self.changed_late.contains(&source.id) {
                    self.changed_late.push(source.id);
                }
                return;
            }
            self.rereads += 1;
        }
        source.content = None;
        if let Some(active) = self.active.as_mut().filter(|active| active.id == source.id) {
            active.stale = true;
        }
        self.next_source = self.next_source.min(index);
    }

    // The user asks again: what changed late is read now, and there are readings for more changes.
    pub(super) fn renew_rereads(&mut self) {
        self.rereads = 0;
        for changed in std::mem::take(&mut self.changed_late) {
            let source = self.sources.iter_mut().find(|source| source.id == changed);
            if let Some(source) = source {
                source.content = None;
            }
        }
    }

    // Tell whether something of what was read is already known to be old.
    pub(super) const fn has_late_changes(&self) -> bool {
        !self.changed_late.is_empty()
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
            path: "/4",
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

    // A paragraph that never stops changing does not keep the page from being read, and its last change
    // is read when the user asks again.
    #[test]
    fn a_page_reads_again_a_limited_number_of_times() {
        let mut page = page();
        page.in_progress = true;
        page.rereads = MAXIMUM_REREADS;
        for index in [1, 1, 2] {
            page.read_again(index);
        }
        assert!(page.sources[1].content.is_some());
        assert!(!page.active.as_ref().unwrap().stale);
        assert_eq!(page.next_source, 3);
        assert!(page.has_late_changes() && page.changed_late.len() == 2);
        page.renew_rereads();
        assert!(page.sources[0].content.is_some() && page.sources[1].content.is_none());
        assert!(!page.has_late_changes() && page.rereads == 0);
    }

    // Once the page can be read, a change always makes its text old, however many there were before.
    #[test]
    fn a_page_that_was_read_forgets_every_text_that_changes() {
        let mut page = page();
        page.active = None;
        for _ in 0..=MAXIMUM_REREADS {
            page.sources[0] = source(2, Some(StateReview::CompleteState));
            page.read_again(0);
            assert!(page.sources[0].content.is_none());
        }
        page.read_again(1);
        assert!(page.sources[1].content.is_none() && !page.has_late_changes());
    }
}
