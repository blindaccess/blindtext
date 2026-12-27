//! Reads the clipboard text only when requested with the keyboard.

use std::error::Error;

use infrastructure_wayland::coexistence::{ClipboardProvider, RequestClipboard, StateClipboard};
use messages::clipboard::{ClipboardText, write_clipboard};

use super::ReaderLoop;

#[derive(Clone, Copy)]
enum ReadUse {
    Speak,
    ReviewQuery,
}

/// Read request and the cause of the key that started it.
pub(super) struct PendingClipboard {
    request: RequestClipboard,
    cause: u32,
    fallback: Option<ClipboardProvider>,
    use_for: ReadUse,
}

impl ReaderLoop {
    /// Requests the text from the session's clipboard manager.
    pub(in crate::screen_reader::event_loop) fn read_clipboard(
        &mut self,
    ) -> Result<(), Box<dyn Error>> {
        self.start_read_clipboard(ReadUse::Speak)
    }

    // Requests the review term through the same manager connection.
    pub(in crate::screen_reader::event_loop) fn request_review_query(
        &mut self,
    ) -> Result<(), Box<dyn Error>> {
        self.start_read_clipboard(ReadUse::ReviewQuery)
    }

    // Starts a read for the command that requested it.
    fn start_read_clipboard(&mut self, use_for: ReadUse) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let provider = preferred_provider();
        if let Some(connection) = &mut self.coexistence
            && let Some(watcher) = connection.watcher()
            && let Some(request) = watcher.request_read_clipboard(provider)
        {
            connection.reading = Some(PendingClipboard {
                request,
                cause,
                fallback: Some(provider.alternate()),
                use_for,
            });
            return Ok(());
        }
        self.finish_read_clipboard(use_for, None, false, cause)
    }

    /// Cancels a read that a later key made obsolete.
    pub(in crate::screen_reader::event_loop) fn cancel_read_clipboard(&mut self) {
        if let Some(connection) = &mut self.coexistence
            && let Some(pending) = connection.reading.take()
            && let Some(watcher) = connection.watcher()
        {
            watcher.cancel_clipboard(&pending.request);
        }
    }

    /// Presents the manager's reply once it arrives.
    pub(super) fn advance_read_clipboard(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(connection) = &mut self.coexistence else {
            return Ok(());
        };
        let Some(pending) = connection.reading.as_mut() else {
            return Ok(());
        };
        let link = &mut connection.link;
        let status = link.as_mut().map_or(StateClipboard::Unsuccessful, |link| {
            link.watcher.advance_clipboard(&mut pending.request)
        });
        if status == StateClipboard::ProviderUnavailable
            && let Some(link) = link
            && let Some(fallback) = pending.fallback.take()
            && let Some(request) = link.watcher.request_read_clipboard(fallback)
        {
            pending.request = request;
            return Ok(());
        }
        if status == StateClipboard::InProgress {
            return Ok(());
        }
        let Some(pending) = connection.reading.take() else {
            return Ok(());
        };
        let content = (status == StateClipboard::ReadValue).then(|| pending.request.spoken_text());
        self.finish_read_clipboard(
            pending.use_for,
            content,
            pending.request.shortened(),
            pending.cause,
        )
    }

    // An incomplete query serves to hear the prefix, without using it as a term.
    fn finish_read_clipboard(
        &mut self,
        use_for: ReadUse,
        content: Option<&str>,
        shortened: bool,
        cause: u32,
    ) -> Result<(), Box<dyn Error>> {
        if matches!(use_for, ReadUse::ReviewQuery) {
            return self.accept_review_query(content.filter(|_| !shortened), cause);
        }
        let text = content.map_or(ClipboardText::Unavailable, |content| {
            ClipboardText::Available { content, shortened }
        });
        self.phrase.clear();
        let _ = write_clipboard(&mut self.phrase, text, self.voice.language());
        self.say_response_command(cause)
    }
}

// Plasma queries Klipper first. The other desktops start with GPaste.
pub(super) fn preferred_provider() -> ClipboardProvider {
    let plasma = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| {
        desktop
            .split(':')
            .any(|name| name.eq_ignore_ascii_case("KDE"))
    });
    if plasma {
        ClipboardProvider::Klipper
    } else {
        ClipboardProvider::GPaste
    }
}
