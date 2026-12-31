//! What "say all" does with each text that it receives.
//!
//! A sentence may be longer than a phrase. It is then said by parts that end in a whole word, and
//! the reading goes on from the place where each one was cut.

use crate::LoopError;
use application_layer::{
    continuous_reading::{EndOfWait, Heard, Received, ReceivedText, TextQuestion, write_part},
    queries::{AskedText, TextQueries},
    voice_port::{TurnOfReading, VoiceMark},
    waiting_speech::Scope,
};
use std::fmt::Write as _;

use domain::{ClassAnnouncement, TextGranularity};
use messages::command_notice::CommandNotice;

use super::super::ReaderLoop;
use super::FirstPart;

/// A text of the reading that had no room in the voice, and the mark of the voice at that time.
pub(in super::super) struct RefusedText {
    phrase: Box<str>,
    mark: VoiceMark,
}

impl ReaderLoop {
    /// Asks for the next text of a reading: the rest of a long sentence, or a new one.
    pub(in super::super) fn request_text_say_all(&mut self, granularity: TextGranularity) {
        if self.commands.say_all.is_none() || self.cursor_text.in_progress.is_some() {
            return;
        }
        if !self.reading_source_allowed() {
            self.cut_say_all();
            return;
        }
        let Some(say) = self.commands.say_all.as_mut() else {
            return;
        };
        let cause = self.desk.causes.of_source(self.desk.marker.now_ns());
        self.cursor_text.cause = cause;
        let service = self.desk.live.service();
        let request = &mut self.cursor_text.request;
        let question = say.course.text.ask(granularity);
        let source = say.course.object().as_reference();
        let (sender, path) = (source.sender, source.path);
        let outcome = match question {
            TextQuestion::Between(range) => service.start_text_range(request, source, range),
            TextQuestion::AtCursor(unit) => service.start_text_at_caret(request, source, unit),
            TextQuestion::At(place, TextGranularity::Character) => {
                service.start_character_literal(request, sender, path, place)
            }
            TextQuestion::At(place, unit) => service.start_text(request, sender, path, place, unit),
        };
        if outcome.is_ok() {
            self.cursor_text.say_everything = true;
            // the reading knows the place
            self.cursor_text.in_progress = Some((cause, granularity, 0));
        } else {
            self.counters.texts_failed += 1;
            self.break_say_all();
        }
    }

    /// Continues reading after receiving a line or its check.
    pub(in super::super) fn say_all_text_received(
        &mut self,
        granularity: TextGranularity,
    ) -> Result<(), LoopError> {
        let style = (self.desk.language, self.programming_say_all());
        let Some(say) = self.commands.say_all.as_mut() else {
            return Ok(());
        };
        let request = &self.cursor_text.request;
        let (start, end) = request.range_extent();
        let received = say.course.text.receive(&ReceivedText {
            text: self.cursor_text.buffer.as_str(),
            asked: request.offset(),
            start,
            end,
            is_trimmed: self.cursor_text.buffer.trimmed(),
            unit: granularity,
        });
        let piece = match received {
            Received::Piece(piece) => piece,
            Received::Nothing(step) => {
                self.take_reading_step(step);
                return Ok(());
            }
        };
        self.desk.phrase.clear();
        let part = write_part(&mut self.desk.phrase, piece.text, style)?;
        let inside = if piece.is_whole(part.len()) {
            None
        } else {
            Some(i32::try_from(request.places_of(part)).unwrap_or(i32::MAX))
        };
        say.course.text.go_on(&piece, inside);
        self.queue_reading_part()
    }

    // Tell that the voice left a part out, so that nobody takes the text for whole.
    pub(in super::super) fn tell_unsaid_part(&mut self) -> Result<(), LoopError> {
        let notice = CommandNotice::UnsaidPart.text(self.desk.language);
        let scope = Scope::of_application(self.desk.bus.as_str());
        self.speak_in(scope, notice, ClassAnnouncement::AnnouncementPolite)?;
        Ok(())
    }

    // Tell whether the last part has to be given again: a notice left it out, or the voice failed once with it.
    // One that sounded is kept, to go back from it.
    pub(in super::super) fn repeats_part(&mut self, end: EndOfWait) -> Result<bool, LoopError> {
        let Some(say) = self.commands.say_all.as_mut() else {
            return Ok(false);
        };
        let (start, _) = self.cursor_text.request.range_extent();
        let heard = say.course.note_end(end, start);
        if heard == Heard::NeverSaid {
            self.tell_unsaid_part()?;
        }
        Ok(heard == Heard::Again)
    }

    // Queue what was written, or go on at once if it has no sound.
    fn queue_reading_part(&mut self) -> Result<(), LoopError> {
        if self.desk.phrase.as_str().trim().is_empty() {
            self.request_after_of_text();
            return Ok(());
        }
        let turn = self.enqueue_reading_line(self.cursor_text.cause)?;
        let Some(say) = self.commands.say_all.as_mut() else {
            return Ok(());
        };
        match turn {
            TurnOfReading::Taken(order) => {
                self.commands.first_part = FirstPart::NotAwaited;
                say.waiting_order = Some(order);
            }
            TurnOfReading::Refused(mark) => {
                self.counters.rejections_queue += 1;
                say.refused = Some(RefusedText {
                    phrase: self.desk.phrase.as_str().into(),
                    mark,
                });
            }
            TurnOfReading::Ended => self.commands.say_all = None,
        }
        Ok(())
    }

    // Offer again what had no room, unless something has cut the voice meanwhile.
    pub(in super::super) fn offer_again(&mut self, refused: &RefusedText) -> Result<(), LoopError> {
        if !self.voice.voice_uncut(refused.mark) {
            self.commands.say_all = None;
            return Ok(());
        }
        // the text may have become a password while it waited
        if !self.reading_source_allowed() {
            self.cut_say_all();
            return Ok(());
        }
        self.desk.phrase.clear();
        let _ = self.desk.phrase.write_str(&refused.phrase);
        self.queue_reading_part()
    }

    /// Goes on without the text that was asked, if there is another way to read.
    pub(in super::super) fn say_all_failed(&mut self, granularity: TextGranularity) {
        let request = &self.cursor_text.request;
        let (cursor, has_answered) = (request.known_offset(), !request.is_unanswered());
        let Some(say) = self.commands.say_all.as_mut() else {
            return;
        };
        let step = say.course.text.fail(granularity, cursor, has_answered);
        self.take_reading_step(step);
    }
}
