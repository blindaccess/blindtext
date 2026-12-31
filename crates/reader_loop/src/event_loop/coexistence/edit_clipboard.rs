//! Copies the active review unit at the user's request.

use crate::LoopError;
use std::fmt::Write as _;

use application_layer::session_bus::{ClipboardEdit, ClipboardWriting};
use domain::ClassAnnouncement;
use messages::clipboard::ClipboardEditNotice;

use super::ReaderLoop;

pub(super) struct PendingEdit {
    edit: ClipboardEdit,
    cause: u32,
    /// Another key came later, and has its own answer.
    is_superseded: bool,
}

impl ReaderLoop {
    // Keeps the current unit and waits for the manager to confirm.
    pub(in crate::event_loop) fn copy_reviewed_text(
        &mut self,
        edit: ClipboardEdit,
    ) -> Result<(), LoopError> {
        let cause = self.desk.causes.of_source(self.desk.marker.now_ns());
        let Some(text) = self
            .commands
            .review
            .reviewed_text(&self.desk)
            .map(str::to_owned)
        else {
            return self.say_clipboard_edit(ClipboardEditNotice::NothingReviewed, cause);
        };
        let Some(connection) = self.coexistence.as_mut() else {
            return self.say_clipboard_edit(ClipboardEditNotice::Unavailable, cause);
        };
        if connection.editing.is_some() {
            return self.say_clipboard_edit(ClipboardEditNotice::InProgress, cause);
        }
        let is_asked = connection
            .clipboard()
            .is_some_and(|clipboard| clipboard.write(edit, text));
        if !is_asked {
            return self.say_clipboard_edit(ClipboardEditNotice::Unavailable, cause);
        }
        connection.editing = Some(PendingEdit {
            edit,
            cause,
            is_superseded: false,
        });
        Ok(())
    }

    // Presents the confirmation without reading or announcing the clipboard contents.
    pub(super) fn advance_reviewed_copy(&mut self) -> Result<(), LoopError> {
        let Some(connection) = self.coexistence.as_mut() else {
            return Ok(());
        };
        if connection.editing.is_none() {
            return Ok(());
        }
        let state = connection
            .clipboard()
            .map_or(ClipboardWriting::Unavailable, |clipboard| {
                clipboard.writing()
            });
        if state == ClipboardWriting::Pending {
            return Ok(());
        }
        let Some(pending) = connection.editing.take() else {
            return Ok(());
        };
        let notice = match (state, pending.edit) {
            (ClipboardWriting::Written, ClipboardEdit::Copy) => ClipboardEditNotice::Copied,
            (ClipboardWriting::Written, ClipboardEdit::Append) => ClipboardEditNotice::Appended,
            _ => ClipboardEditNotice::Unavailable,
        };
        if pending.is_superseded {
            let text = notice.text(self.desk.language);
            return self.speak_announcement(text, ClassAnnouncement::AnnouncementPolite);
        }
        self.say_clipboard_edit(notice, pending.cause)
    }

    // Another key goes first. The copy goes on, and is told after the answer of that key.
    pub(in crate::event_loop) fn note_key_after_copy(&mut self) {
        let pending = self.coexistence.as_mut();
        if let Some(pending) = pending.and_then(|connection| connection.editing.as_mut()) {
            pending.is_superseded = true;
        }
    }

    // Presents the writing state in the session language.
    fn say_clipboard_edit(
        &mut self,
        notice: ClipboardEditNotice,
        cause: u32,
    ) -> Result<(), LoopError> {
        self.desk.phrase.clear();
        let _ = self.desk.phrase.write_str(notice.text(self.desk.language));
        self.say_response_command(cause)
    }
}
