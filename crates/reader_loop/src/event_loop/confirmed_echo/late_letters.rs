//! Orders the letters that a stopped application delivers all together, and keeps the refused ones.

use crate::LoopError;
use std::time::Instant;

use crate::event_loop::ReaderLoop;
use application_layer::waiting_speech::Scope;
use domain::ObjectAddress;

impl ReaderLoop {
    // Tell whether the letter of a key goes after the last one instead of cutting it.
    pub(in super::super) fn goes_after_last_letter(&self, cause: u32) -> bool {
        let echo = &self.writing.confirmed;
        let typed_ns = self.desk.causes.arrival_of(cause);
        echo.late.goes_after(
            typed_ns,
            (self.awaited.last_order(), Instant::now()),
            || {
                echo.last_voice
                    .is_some_and(|mark| self.voice.voice_uncut(mark))
            },
        )
    }

    // Remember the letter that was just ordered.
    pub(in super::super) fn note_letter_said(&mut self) {
        let ordered_ns = self.desk.marker.now_ns();
        self.writing
            .confirmed
            .late
            .note_said(self.awaited.last_order(), ordered_ns);
        self.writing.confirmed.last_voice = self.voice.mark_of_now();
    }

    /// Says the armed echo. Without room for it, it waits in its field until another key, while the
    /// object that wrote it can be said.
    pub(in super::super) fn say_or_keep_echo(
        &mut self,
        cause: u32,
        follows: bool,
        source: Option<&ObjectAddress>,
    ) -> Result<(), LoopError> {
        self.writing.confirmed.forget_refusal();
        let waits = |focus| self.announcement.unsaid.waits_with(focus);
        if follows && self.focus_current().is_some_and(waits) {
            // it goes after the one that already waits for its place
            self.refuse_letter();
        } else {
            self.order_echo(cause, None, follows)?;
        }
        self.keep_refused_echo(source);
        Ok(())
    }

    // Leave for later the armed echo that the voice has just refused, while its field has the focus.
    pub(in super::super) fn keep_refused_echo(&mut self, source: Option<&ObjectAddress>) {
        let is_refused = self.writing.confirmed.late.take_refusal();
        if let Some(focus) = self.focus_current().filter(|_| is_refused) {
            let mirror = self.desk.live.service_ref().mirror();
            let writer = source
                .map(ObjectAddress::as_reference)
                .and_then(|source| mirror.id_of(source.sender, source.path));
            let scope = writer.map_or(Scope::Echo(focus), |source| Scope::Written {
                focus,
                source,
            });
            self.keep_unsaid_notice(scope, self.desk.phrase.clone().as_str());
        }
    }

    // The voice has no room: the letter waits.
    pub(in super::super) const fn refuse_letter(&mut self) {
        self.writing
            .confirmed
            .late
            .refuse(self.awaited.last_order());
    }
}
