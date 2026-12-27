//! Limits structural navigation to the focused modal.

use domain::ObjectId;
use infrastructure_atspi::navigation_target::{find_document, web_modal};

use super::ReaderLoop;

impl ReaderLoop {
    // Scope structural commands to the modal that contains real focus.
    pub(super) fn active_structural_document(&self) -> Option<ObjectId> {
        if !self.commands.web_navigation.requested() {
            return None;
        }
        let document = self.commands.audit.as_ref()?.web_document?;
        let mirror = self.live.service_ref().mirror();
        let modal = self
            .focus_current()
            .and_then(|focus| web_modal(mirror, focus, document));
        Some(modal.unwrap_or(document))
    }

    // Discard state that belonged to the previous scope.
    pub(super) fn sync_structural_scope(&mut self) {
        let scope = self.active_structural_document();
        if self.commands.structure.scope != scope {
            self.discard_structure();
            self.commands.structure.scope = scope;
        }
    }

    // Start from real focus when the old review cursor is outside the modal.
    pub(super) fn structural_anchor(&self, object: ObjectId) -> ObjectId {
        let Some(root) = self.commands.structure.scope else {
            return object;
        };
        let mirror = self.live.service_ref().mirror();
        if self
            .commands
            .audit
            .as_ref()
            .and_then(|audit| audit.web_document)
            == Some(root)
            || find_document(mirror, object, |view| view.id == root).is_some()
        {
            return object;
        }
        self.focus_current().unwrap_or(root)
    }
}
