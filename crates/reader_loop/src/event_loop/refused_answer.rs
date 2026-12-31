//! The last answer, while the voice has no room for it.
//!
//! The voice is cut before an answer, but its worker may still have the queue full. The answer waits
//! then, and is given as soon as there is room, unless something else was said or asked meanwhile.

use crate::LoopError;
use application_layer::voice_port::VoiceMark;
use std::fmt::Write as _;
use std::time::Instant;

use domain::{ObjectAddress, TextGranularity};
use messages::command_notice::CommandNotice;

use super::ReaderLoop;
use super::audit::RestOfUnit;

/// An answer that had no room, and what was true at that time.
pub(super) struct RefusedAnswer {
    phrase: Box<str>,
    cause: u32,
    /// The unit and the place of a text that the cursor asked.
    text: Option<(TextGranularity, i32)>,
    /// It goes after what was said of the way to it, without cutting it.
    is_after_context: bool,
    /// The end of a reviewed unit, which only makes sense after its start.
    pub(super) rest: Option<RestOfUnit>,
    mark: VoiceMark,
    focus: Option<ObjectAddress>,
    /// Its window was active, and an answer about it is not said after it is left.
    was_active: bool,
    /// The focus was already private, so it is not what makes the answer secret.
    was_private: bool,
    /// The last thing that the voice took.
    last_order: Instant,
}

impl ReaderLoop {
    // Keep the assembled answer. The mark is the one of the voice before it was refused.
    pub(super) fn keep_refused_answer(
        &mut self,
        cause: u32,
        text: Option<(TextGranularity, i32)>,
        mark: Option<VoiceMark>,
    ) {
        self.announcement.refused = mark.map(|mark| RefusedAnswer {
            phrase: self.desk.phrase.as_str().into(),
            cause,
            text,
            is_after_context: false,
            rest: None,
            mark,
            focus: self.desk.focus_address(),
            was_active: self.focus_current().is_some(),
            was_private: self.is_focus_private(),
            last_order: self.awaited.last_order(),
        });
    }

    // The answer that was just kept goes on after its context.
    pub(super) const fn keep_after_context(&mut self) {
        if let Some(answer) = &mut self.announcement.refused {
            answer.is_after_context = true;
        }
    }

    // Tell whether nothing was said, asked or cut since the answer was refused, in the same focus.
    fn is_answer_current(&self, answer: &RefusedAnswer) -> bool {
        self.retry.pending().is_none()
            && self.awaited.last_order() == answer.last_order
            && (answer.text.is_none() || self.is_asked_text_free())
            && self.voice.voice_uncut(answer.mark)
            && self.desk.focus_address() == answer.focus
            && (!answer.was_active || self.focus_current().is_some())
    }

    // Tell whether no other text was asked since, and the one of the answer can still be said.
    fn is_asked_text_free(&self) -> bool {
        self.cursor_text.in_progress.is_none() && self.asked_text_allowed()
    }

    // Give the answer again if it is still the last thing that the user asked.
    pub(super) fn offer_refused_answer(&mut self) -> Result<(), LoopError> {
        let Some(answer) = self.announcement.refused.take() else {
            return Ok(());
        };
        if !self.is_answer_current(&answer) {
            return Ok(());
        }
        // the text of a field that became a password while the answer waited
        if !answer.was_private && self.is_focus_private() {
            return self.say_command_notice(CommandNotice::Unavailable);
        }
        self.desk.phrase.clear();
        let _ = self.desk.phrase.write_str(&answer.phrase);
        // the only answer that can wait in a sleeping application is the one that tells that it sleeps
        let sleeping = self.voice.is_asleep();
        self.voice.sleep(false);
        let outcome = match answer.text {
            Some((granularity, place)) if answer.is_after_context => {
                self.add_text_to_context(answer.cause, granularity, place)
            }
            Some((granularity, place)) => self.say_asked_text(answer.cause, granularity, place),
            None => self.say_after_cut(answer.cause),
        };
        self.voice.sleep(sleeping);
        outcome?;
        answer
            .rest
            .map_or(Ok(()), |rest| self.say_rest_after_answer(rest))
    }
}
