//! Names a list row after the labels it shows when the application leaves it unnamed.

use std::time::{Duration, Instant};

use domain::{AccessibleObject, Role};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::service::{RequestRowLabels, ServiceMirror};

use super::table_row::{RowCell, TableRowName};
use super::{TextContent, without_text};

/// Time that each answer gives for the next one, and the longest of a whole row.
const PATIENCE: Duration = Duration::from_millis(150);
const LONGEST_NAME: Duration = Duration::from_millis(800);

pub(super) struct RowName {
    request: RequestRowLabels,
    /// The cells of a list that is a table.
    table_row: TableRowName,
    pending: bool,
    deadline: Instant,
    limit: Instant,
}

impl RowName {
    pub(super) fn new_item() -> Self {
        Self {
            request: RequestRowLabels::new_item(),
            table_row: TableRowName::new_item(),
            pending: false,
            deadline: Instant::now(),
            limit: Instant::now(),
        }
    }

    // When to stop waiting for the name, if it is on its way.
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.pending.then_some(self.deadline)
    }

    // Ask for the row content without waiting for it.
    pub(super) fn launch(&mut self, service: &mut ServiceMirror, row: ReferenceObject<'_>) {
        self.cancel(service);
        self.pending = service
            .start_row_labels(&mut self.request, row)
            .unwrap_or(false);
        self.give_time();
    }

    // Ask for the cells beside the one that has the focus.
    pub(super) fn launch_cell(&mut self, service: &mut ServiceMirror, place: &RowCell) {
        self.cancel(service);
        self.pending = self.table_row.launch(service, place);
        self.give_time();
    }

    fn give_time(&mut self) {
        let now = Instant::now();
        (self.deadline, self.limit) = (now + PATIENCE, now + LONGEST_NAME);
    }

    // Add each label to the name as it arrives.
    pub(super) fn move_ahead(&mut self, service: &mut ServiceMirror, name: &mut TextContent) {
        if !self.pending {
            return;
        }
        let answers = self.answers();
        let is_whole = if self.table_row.is_reading() {
            self.table_row.move_ahead(service, name)
        } else {
            service
                .advance_row_labels(&mut self.request, name)
                .unwrap_or(true)
        };
        self.pending = !is_whole;
        if self.answers() != answers {
            self.deadline = self.limit.min(Instant::now() + PATIENCE);
        }
    }

    pub(super) fn cancel(&mut self, service: &mut ServiceMirror) {
        if self.pending {
            service.cancel_row_labels(&mut self.request);
            self.table_row.cancel(service);
            self.pending = false;
        }
    }

    fn answers(&self) -> u32 {
        self.request
            .answers()
            .wrapping_add(self.table_row.answers())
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
