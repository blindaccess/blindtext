//! Reads the clipboard text only when requested with the keyboard.

use crate::LoopError;
use domain::TextFixed;
use messages::clipboard::{ClipboardText, write_clipboard};

use super::ReaderLoop;
use application_layer::{
    reading_place::FocusSite,
    session_bus::{CLIPBOARD_TEXT, ClipboardAnswer, ClipboardQuestion},
};

#[derive(Clone, Copy)]
enum ReadUse {
    Speak,
    ReviewQuery,
}

/// What a read is for, where it was asked, and the cause of the key that started it.
#[derive(Clone, Copy)]
pub(super) struct PendingRead {
    cause: u32,
    use_for: ReadUse,
    site: FocusSite,
}

impl ReaderLoop {
    /// Requests the text from the session's clipboard manager.
    pub(in crate::event_loop) fn read_clipboard(&mut self) -> Result<(), LoopError> {
        self.start_read_clipboard(ReadUse::Speak)
    }

    // Requests the review term through the same manager connection.
    pub(in crate::event_loop) fn request_review_query(&mut self) -> Result<(), LoopError> {
        self.start_read_clipboard(ReadUse::ReviewQuery)
    }

    // Starts a read for the command that requested it.
    fn start_read_clipboard(&mut self, use_for: ReadUse) -> Result<(), LoopError> {
        let cause = self.desk.causes.of_source(self.desk.marker.now_ns());
        let site = self.site_of_focus();
        let pending = PendingRead {
            cause,
            use_for,
            site,
        };
        if let Some(connection) = &mut self.coexistence
            && let Some(clipboard) = connection.clipboard()
            && clipboard.ask(ClipboardQuestion::Contents)
        {
            connection.reading = Some(pending);
            return Ok(());
        }
        self.finish_read_clipboard(pending, None)
    }

    /// Cancels a read that a later key made obsolete.
    pub(in crate::event_loop) fn cancel_read_clipboard(&mut self) {
        if let Some(connection) = &mut self.coexistence
            && connection.reading.take().is_some()
            && let Some(clipboard) = connection.clipboard()
        {
            clipboard.forget(ClipboardQuestion::Contents);
        }
    }

    /// Presents the manager's reply once it arrives, unless the user has gone to another window.
    pub(super) fn advance_read_clipboard(&mut self) -> Result<(), LoopError> {
        let reading = self.coexistence.as_ref().and_then(|it| it.reading);
        if reading.is_some_and(|pending| self.site_of_focus().is_another(&pending.site)) {
            self.cancel_read_clipboard();
            return Ok(());
        }
        let Some(connection) = &mut self.coexistence else {
            return Ok(());
        };
        let Some(pending) = connection.reading else {
            return Ok(());
        };
        let mut content = TextFixed::new();
        let answer = connection
            .clipboard()
            .map_or(ClipboardAnswer::Unavailable, |clipboard| {
                clipboard.answer(ClipboardQuestion::Contents, &mut content)
            });
        if answer == ClipboardAnswer::Waiting {
            return Ok(());
        }
        connection.reading = None;
        self.finish_read_clipboard(
            pending,
            (answer == ClipboardAnswer::Ready).then_some(&content),
        )
    }

    // An incomplete query serves to hear the prefix, without using it as a term.
    fn finish_read_clipboard(
        &mut self,
        pending: PendingRead,
        content: Option<&TextFixed<CLIPBOARD_TEXT>>,
    ) -> Result<(), LoopError> {
        if matches!(pending.use_for, ReadUse::ReviewQuery) {
            let whole = content.filter(|content| !content.trimmed());
            let text = whole.map(TextFixed::as_str);
            let review = &mut self.commands.review;
            let answer = review.accept_review_query(&mut self.desk, text, pending.cause);
            return self.give(answer);
        }
        let text = content.map_or(ClipboardText::Unavailable, |content| {
            ClipboardText::Available {
                content: content.as_str(),
                shortened: content.trimmed(),
            }
        });
        self.desk.phrase.clear();
        let _ = write_clipboard(&mut self.desk.phrase, text, self.desk.language);
        self.say_response_command(pending.cause)
    }
}
