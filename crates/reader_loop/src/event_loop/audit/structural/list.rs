//! The list of the elements of a page, which has the arrows while it is open.

use accessible_mirror::page_order::CollectionOrigin;
use domain::{GroupPosition, NavigationDirection, ObjectId, StructuralElement};
use messages::web::structural_list_closed;

use super::{Answer, Desk, Review};

// Keeps the matches of the list that has the arrows.
pub(super) struct StructuralList {
    pub(super) objects: Vec<ObjectId>,
    pub(super) selected: usize,
    pub(super) document: ObjectId,
    pub(super) revision: Option<u64>,
    /// The page has no other elements of this kind.
    pub(super) complete: bool,
}

impl StructuralList {
    // Translates the zero-based selection into a spoken position, if the total is known.
    pub(super) fn position(&self) -> Option<GroupPosition> {
        if !self.complete {
            return None;
        }
        GroupPosition::from_index(
            u32::try_from(self.selected).ok()?,
            u32::try_from(self.objects.len()).ok()?,
        )
    }
}

impl Review {
    // Opens a list of the last type browsed or confirms the list's selection.
    pub(super) fn toggle_structural_list(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        default: StructuralElement,
    ) -> Answer {
        self.sync_structural_scope(desk, focus);
        if self.structure.list.take().is_some() {
            self.cancel_structural_visit(desk);
            let cause = desk.new_cause();
            return desk.say(structural_list_closed(desk.language), cause);
        }
        let element = self.structure.element.unwrap_or(default);
        self.query_structure(desk, focus, element, CollectionOrigin::Root)
    }

    // Advances within the list keeping the choice when reaching the end.
    pub(super) fn move_structural_selection(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        direction: NavigationDirection,
    ) -> Answer {
        let was_open = self.structure.list_open();
        self.sync_structural_scope(desk, focus);
        let cause = desk.new_cause();
        let Some(list) = self.structure.list.as_mut() else {
            // a dialog that has just opened or closed takes the list with it
            return if was_open {
                desk.say(structural_list_closed(desk.language), cause)
            } else {
                Answer::Nothing
            };
        };
        let mirror = desk.live.service_ref().mirror();
        if list.revision != mirror.collection_revision(list.document) {
            self.structure.list = None;
            self.cancel_structural_visit(desk);
            return desk.say(structural_list_closed(desk.language), cause);
        }
        let total = list.objects.len();
        list.selected = match direction {
            NavigationDirection::Previous => list.selected.saturating_sub(1),
            NavigationDirection::Next => list.selected.saturating_add(1).min(total - 1),
        };
        let object = list.objects[list.selected];
        let position = list.position();
        self.say_structural_item(desk, focus, object, position, cause)
    }

    // Tell whether the elements of the page are still those of the list.
    pub(super) fn is_structural_list_current(&self, desk: &Desk) -> bool {
        let mirror = desk.live.service_ref().mirror();
        let list = self.structure.list.as_ref();
        list.is_some_and(|list| list.revision == mirror.collection_revision(list.document))
    }
}
