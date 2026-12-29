//! What the user writes and what the reader says of it: the letters, the echo and the edits.

use std::sync::Arc;

use application_layer::text_edits::TextEdits;
use domain::EchoMode;

use super::confirmed_echo::ConfirmedEcho;
use crate::screen_reader::frame_state::NoticeFrame;

/// The state of the writing, which no other part of the loop keeps.
pub(super) struct Writing {
    /// What the user wants to hear of each key.
    pub(super) mode: EchoMode,
    /// The notice of the first audible frame of the echo.
    pub(super) notice: Arc<NoticeFrame>,
    pub(super) confirmed: ConfirmedEcho,
    pub(super) edits: TextEdits,
}

impl Writing {
    // Start without echo, until the configuration comes.
    pub(super) fn new() -> Self {
        Self {
            mode: EchoMode::No,
            notice: Arc::new(NoticeFrame::default()),
            confirmed: ConfirmedEcho::new(),
            edits: TextEdits::default(),
        }
    }
}
