use crate::applications::AppQueries;
use crate::applications::RequestWindowReview;
use accessible_mirror::{
    Mirror, ViewObject, interfaces::Interface, navigation_target::web_document, option_flags,
};
use domain::{ObjectId, ReferenceObject, Role, object_current};

use super::super::desk::Desk;
use super::{Review, ReviewFlat};
use application_layer::{
    known_objects::text_field::allows_reading,
    queries::{AskedReview, ReviewQueries},
    reading_place::ReadingPlace,
};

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
        service: &AppQueries,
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
        service: &AppQueries,
        accessible_object: ReferenceObject<'_>,
    ) -> Option<Self> {
        let mirror = service.mirror();
        let view = mirror
            .accessible_object(mirror.id_of(accessible_object.sender, accessible_object.path)?)?;
        match view.role {
            Role::Terminal => Self::terminal(&view),
            _ if allows_reading(mirror, accessible_object.sender, accessible_object.path) => {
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
            && view.interfaces.has(Interface::Text)
            && view.interfaces.has(Interface::Component))
        .then_some(Self::Terminal)
    }
}

impl ReviewFlat {
    // Check the web document, or the object whose window is being read.
    pub(super) fn origin_is_current(&self, service: &AppQueries) -> bool {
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

impl Review {
    // Close the review once the focus is known to be somewhere else.
    pub(in super::super) fn close_departed_review(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
    ) {
        let Some((audit, focus)) = self.view.as_ref().zip(focus) else {
            return;
        };
        if audit.left_behind(desk.live.service_ref().mirror(), focus) {
            self.discard_audit(desk);
        }
    }
}
