//! Copies the active review unit at the user's request.

use std::error::Error;
use std::fmt::Write as _;

use domain::ClassAnnouncement;
use infrastructure_wayland::coexistence::{
    ClipboardEdit, ClipboardEditState, RequestClipboardEdit,
};
use messages::clipboard::ClipboardEditNotice;

use super::ReaderLoop;
use super::read_clipboard::preferred_provider;

pub(super) struct PendingClipboardEdit {
    request: RequestClipboardEdit,
    edit: ClipboardEdit,
    cause: u32,
    /// Another key came later, and has its own answer.
    is_superseded: bool,
}

impl ReaderLoop {
    // Keeps the current unit and waits for the manager to confirm.
    pub(in crate::screen_reader::event_loop) fn copy_reviewed_text(
        &mut self,
        edit: ClipboardEdit,
    ) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let Some(text) = self.reviewed_text().map(str::to_owned) else {
            return self.say_clipboard_edit(ClipboardEditNotice::NothingReviewed, cause);
        };
        let Some(connection) = self.coexistence.as_mut() else {
            return self.say_clipboard_edit(ClipboardEditNotice::Unavailable, cause);
        };
        if connection.editing.is_some() {
            return self.say_clipboard_edit(ClipboardEditNotice::InProgress, cause);
        }
        let Some(request) = connection
            .watcher()
            .and_then(|watcher| watcher.request_clipboard_edit(preferred_provider(), edit, text))
        else {
            return self.say_clipboard_edit(ClipboardEditNotice::Unavailable, cause);
        };
        connection.editing = Some(PendingClipboardEdit {
            request,
            edit,
            cause,
            is_superseded: false,
        });
        Ok(())
    }

    // Presents the confirmation without reading or announcing the clipboard contents.
    pub(super) fn advance_reviewed_copy(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(connection) = self.coexistence.as_mut() else {
            return Ok(());
        };
        let Some(pending) = connection.editing.as_mut() else {
            return Ok(());
        };
        let state = connection
            .link
            .as_mut()
            .map_or(ClipboardEditState::Unavailable, |link| {
                link.watcher.advance_clipboard_edit(&mut pending.request)
            });
        let notice = match (state, pending.edit) {
            (ClipboardEditState::Pending, _) => return Ok(()),
            (ClipboardEditState::Written, ClipboardEdit::Copy) => ClipboardEditNotice::Copied,
            (ClipboardEditState::Written, ClipboardEdit::Append) => ClipboardEditNotice::Appended,
            (ClipboardEditState::Unavailable, _) => ClipboardEditNotice::Unavailable,
        };
        let (cause, is_superseded) = (pending.cause, pending.is_superseded);
        connection.editing = None;
        if is_superseded {
            let text = notice.text(self.voice.language());
            return self.speak_announcement(text, ClassAnnouncement::AnnouncementPolite);
        }
        self.say_clipboard_edit(notice, cause)
    }

    // Another key goes first. The copy goes on, and is told after the answer of that key.
    pub(in crate::screen_reader::event_loop) fn note_key_after_copy(&mut self) {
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
    ) -> Result<(), Box<dyn Error>> {
        self.phrase.clear();
        let _ = self.phrase.write_str(notice.text(self.voice.language()));
        self.say_response_command(cause)
    }
}
