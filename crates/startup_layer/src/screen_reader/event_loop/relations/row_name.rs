//! Names a list row after the labels it shows when the application leaves it unnamed.

use domain::{AccessibleObject, Role};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::service::{RequestRowLabels, ServiceMirror};

use super::{TextContent, without_text};

pub(super) struct RowName {
    request: RequestRowLabels,
    pending: bool,
}

impl RowName {
    pub(super) fn new_item() -> Self {
        Self {
            request: RequestRowLabels::new_item(),
            pending: false,
        }
    }

    // Ask for the row content without waiting for it.
    pub(super) fn launch(&mut self, service: &mut ServiceMirror, row: ReferenceObject<'_>) {
        self.pending = service
            .start_row_labels(&mut self.request, row)
            .unwrap_or(false);
    }

    // Add each label to the name as it arrives.
    pub(super) fn move_ahead(&mut self, service: &mut ServiceMirror, name: &mut TextContent) {
        if self.pending
            && service
                .advance_row_labels(&mut self.request, name)
                .unwrap_or(true)
        {
            self.pending = false;
        }
    }

    pub(super) fn cancel(&mut self, service: &mut ServiceMirror) {
        if self.pending {
            service.cancel_row_labels(&mut self.request);
            self.pending = false;
        }
    }

    pub(super) const fn pending(&self) -> bool {
        self.pending
    }
}

// Recognize a row whose text can only come from its content.
pub(in crate::screen_reader::event_loop) fn is_unnamed_row(object: &AccessibleObject<'_>) -> bool {
    object.role == Role::ElementOfList
        && object.amount_children != Some(0)
        && without_text(object.object_name)
}
