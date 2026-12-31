//! Limits structural navigation to the focused modal.

use accessible_mirror::navigation_target::{find_document, web_modal};
use domain::ObjectId;

use super::{Desk, Review};

impl Review {
    // Scope structural commands to the modal that contains real focus.
    pub(super) fn active_structural_document(
        &self,
        desk: &Desk,
        focus: Option<ObjectId>,
    ) -> Option<ObjectId> {
        if !self.web.requested() {
            return None;
        }
        let document = self.view.as_ref()?.web_document?;
        let mirror = desk.live.service_ref().mirror();
        let modal = focus.and_then(|focus| web_modal(mirror, focus, document));
        Some(modal.unwrap_or(document))
    }

    // Discard state that belonged to the previous scope.
    pub(super) fn sync_structural_scope(&mut self, desk: &mut Desk, focus: Option<ObjectId>) {
        let scope = self.active_structural_document(desk, focus);
        if self.structure.scope != scope {
            self.discard_structure(desk);
            self.structure.scope = scope;
        }
    }

    // Tell whether an object is not any more in the dialog that limits the navigation.
    pub(super) fn has_left_modal(&self, desk: &Desk, object: ObjectId, scope: ObjectId) -> bool {
        let audit = self.view.as_ref();
        let is_page = audit.and_then(|audit| audit.web_document) == Some(scope);
        let mirror = desk.live.service_ref().mirror();
        !is_page && find_document(mirror, object, |view| view.id == scope).is_none()
    }

    // Start from real focus when the old review cursor is outside the modal.
    pub(super) fn structural_anchor(
        &self,
        desk: &Desk,
        focus: Option<ObjectId>,
        object: ObjectId,
    ) -> ObjectId {
        let Some(root) = self.structure.scope else {
            return object;
        };
        let mirror = desk.live.service_ref().mirror();
        if self.view.as_ref().and_then(|audit| audit.web_document) == Some(root)
            || find_document(mirror, object, |view| view.id == root).is_some()
        {
            return object;
        }
        focus.unwrap_or(root)
    }
}
