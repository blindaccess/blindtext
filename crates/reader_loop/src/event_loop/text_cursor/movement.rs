//! The last movement of the cursor in a batch, and the text that it is in.

use application_layer::{cursor_moves::CursorMovement, queries::EventBatch};
use domain::{Happening, ObjectAddress, ReferenceObject};
use messages::command_notice::CommandNotice;

use super::super::ReaderLoop;
use super::inner_source::event_in_focus;
use crate::LoopError;

/// Whose text the cursor is in.
struct CursorPlace {
    /// The object inside the focus, if it is not the focus itself.
    inner: Option<ObjectAddress>,
    /// The path of its object is short enough to ask for its text.
    is_reachable: bool,
}

impl ReaderLoop {
    /// The last `object:text-caret-moved` of the batch in the focus, with who sent it.
    fn take_cursor(&self) -> Option<(CursorMovement, CursorPlace)> {
        let mut last_entry = None;
        let mirror = self.desk.live.service_ref().mirror();
        let focus = ReferenceObject {
            sender: self.desk.bus.as_str(),
            path: self.desk.path.as_str(),
        };
        for (event, hour) in self.events.told() {
            let Happening::Caret(displacement @ 0..) = event.what else {
                continue;
            };
            if !event_in_focus(mirror, focus, &event) {
                continue;
            }
            let object = event.source;
            let movement = CursorMovement {
                hour,
                arrival_ns: self.desk.marker.nanos_of(hour),
                displacement,
                is_system: event.is_system,
            };
            let is_focus = object.path == focus.path;
            let inner = ObjectAddress::from_reference(object).filter(|_| !is_focus);
            let place = CursorPlace {
                is_reachable: is_focus || inner.is_some(),
                inner,
            };
            last_entry = Some((movement, place));
        }
        last_entry
    }

    /// handles the batch's last cursor movement for the current focus.
    pub(in super::super) fn handle_cursor_of_the_batch(&mut self) -> Result<(), LoopError> {
        self.invalidate_format_of_the_batch()?;
        self.handle_selection_of_the_batch();
        self.check_known_selection();
        let Some((movement, place)) = self.take_cursor() else {
            return Ok(());
        };
        if !place.is_reachable {
            return self.leave_unreachable_text(movement);
        }
        self.note_text_source(place.inner.as_ref());
        self.cursor_text.cursor = Some(movement.displacement);
        self.cursor_text.moves.note(movement);
        Ok(())
    }

    // The place is of a text that cannot be asked, and the same place of the focus is another one.
    fn leave_unreachable_text(&mut self, movement: CursorMovement) -> Result<(), LoopError> {
        self.cancel_text_cursor();
        self.cursor_text.cursor = None;
        if self
            .cursor_text
            .moves
            .leave_unreachable(movement.arrival_ns)
        {
            return self.say_command_notice(CommandNotice::Unavailable);
        }
        Ok(())
    }
}
