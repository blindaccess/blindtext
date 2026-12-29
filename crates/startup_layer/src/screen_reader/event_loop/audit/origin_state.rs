use domain::{ObjectId, Role, object_current};
use infrastructure_atspi::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_COMPONENT, INTERFACE_ORG_A11Y_ATSPI_TEXT,
};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::table::option_flags;
use infrastructure_atspi::mirror::{Mirror, ViewObject};
use infrastructure_atspi::navigation_target::web_document;
use infrastructure_atspi::service::{RequestWindowReview, ServiceMirror};

use super::super::reading_place::ReadingPlace;
use super::super::reverberation::focus_allows_reading;
use super::{ReaderLoop, ReviewFlat};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AuditOrigin {
    TextContent,
    Terminal,
    WebDocument,
}

impl AuditOrigin {
    // Ask for the whole page, or for the window of the object.
    pub(super) fn request(
        self,
        service: &ServiceMirror,
        accessible_object: ReferenceObject<'_>,
    ) -> Option<RequestWindowReview> {
        if self == Self::WebDocument {
            service.request_interactive_document_review(accessible_object)
        } else {
            service.request_window_review(accessible_object)
        }
    }

    // Decides which text can be reviewed from the current focus.
    pub(super) fn from_focus(
        service: &ServiceMirror,
        accessible_object: ReferenceObject<'_>,
    ) -> Option<Self> {
        let mirror = service.mirror();
        let view = mirror.accessible_object(
            mirror.id_of(accessible_object.sender, accessible_object.file_path)?,
        )?;
        match view.role {
            Role::Terminal => Self::terminal(&view),
            _ if focus_allows_reading(
                service,
                accessible_object.sender,
                accessible_object.file_path,
            ) =>
            {
                Some(Self::TextContent)
            }
            _ => Self::document(mirror, &view),
        }
    }

    // Only sources with their own text support moving the real cursor.
    pub(super) fn permits_caret(self) -> bool {
        matches!(self, Self::TextContent | Self::Terminal)
    }

    // Locates the document of a public object with current state.
    fn document(mirror: &Mirror, view: &ViewObject<'_>) -> Option<Self> {
        if matches!(
            view.role,
            Role::FieldOfPassword | Role::Unknown | Role::Invalid
        ) || view.defunct()
            || view.obsolete(option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_STATES)
            || !object_current(view.states)
        {
            return None;
        }
        web_document(mirror, view.id).map(|_| Self::WebDocument)
    }

    // The terminal needs its current text and geometry interfaces.
    fn terminal(view: &ViewObject<'_>) -> Option<Self> {
        let project_data = option_flags::OBSOLETE_STATES
            | option_flags::OBSOLETE_INTERFACES
            | option_flags::OBSOLETE_ROLE;
        (!view.defunct()
            && !view.obsolete(project_data)
            && view.interfaces.has(INTERFACE_ORG_A11Y_ATSPI_TEXT)
            && view.interfaces.has(INTERFACE_ORG_A11Y_ATSPI_COMPONENT))
        .then_some(Self::Terminal)
    }
}

impl ReviewFlat {
    // Check the web document, or the object whose window is being read.
    pub(super) fn origin_is_current(&self, service: &ServiceMirror) -> bool {
        if self.origin_state != AuditOrigin::WebDocument {
            return AuditOrigin::from_focus(service, self.request.origin())
                == Some(self.origin_state);
        }
        self.web_document
            .is_some_and(|document| web_document(service.mirror(), document) == Some(document))
    }

    // Tell whether the focus went to another application, page or window.
    fn left_behind(&self, mirror: &Mirror, focus: ObjectId) -> bool {
        let same_application = mirror
            .reference(focus)
            .is_some_and(|(sender, _)| sender == self.request.origin().sender);
        !same_application || self.place.differs(ReadingPlace::of(mirror, focus))
    }
}

impl ReaderLoop {
    // Close the review once the focus is known to be somewhere else.
    pub(in super::super) fn close_departed_review(&mut self) {
        let Some((audit, focus)) = self.commands.audit.as_ref().zip(self.focus_current()) else {
            return;
        };
        if audit.left_behind(self.live.service_ref().mirror(), focus) {
            self.discard_audit();
        }
    }
}
