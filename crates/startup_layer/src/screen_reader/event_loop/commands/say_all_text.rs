//! What "say all" does with each text that it receives.
//!
//! A sentence may be longer than a phrase. It is then said by parts that end in a whole word, and
//! the reading goes on from the place where each one was cut.

use std::error::Error;
use std::fmt::Write as _;

use application_layer::continuous_reading::{
    EndOfWait, Heard, Received, ReceivedText, TextQuestion, write_part,
};
use application_layer::waiting_speech::Scope;
use domain::{ClassAnnouncement, TextGranularity};
use infrastructure_audio::MarkAudio;
use messages::command_notice::CommandNotice;

use super::super::super::speech_output::TurnOfReading;
use super::super::ReaderLoop;
use super::FirstPart;

/// A text of the reading that had no room in the voice, and the mark of the voice at that time.
pub(in super::super) struct RefusedText {
    phrase: Box<str>,
    mark: MarkAudio,
}

impl ReaderLoop {
    /// Asks for the next text of a reading: the rest of a long sentence, or a new one.
    pub(in super::super) fn request_text_say_all(&mut self, granularity: TextGranularity) {
        if self.commands.say_all.is_none() || self.spoken_text.in_progress.is_some() {
            return;
        }
        if !self.reading_source_allowed() {
            self.cut_say_all();
            return;
        }
        let Some(say) = self.commands.say_all.as_mut() else {
            return;
        };
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        self.spoken_text.cause = cause;
        let service = self.live.service();
        let request = &mut self.spoken_text.request;
        let question = say.course.text.ask(granularity);
        let source = say.course.object().as_reference();
        let (sender, path) = (source.sender, source.file_path);
        let outcome = match question {
            TextQuestion::Between(range) => service.start_text_range(request, source, range),
            TextQuestion::AtCursor(unit) => service.start_text_at_caret(request, source, unit),
            TextQuestion::At(place, TextGranularity::Character) => {
                service.start_character_literal(request, sender, path, place)
            }
            TextQuestion::At(place, unit) => service.start_text(request, sender, path, place, unit),
        };
        if outcome.is_ok() {
            self.spoken_text.say_everything = true;
            // the reading knows the place
            self.spoken_text.in_progress = Some((cause, granularity, 0));
        } else {
            self.counters.texts_failed += 1;
            self.break_say_all();
        }
    }

    /// Continues reading after receiving a line or its check.
    pub(in super::super) fn say_all_text_received(
        &mut self,
        granularity: TextGranularity,
    ) -> Result<(), Box<dyn Error>> {
        let style = (self.voice.language(), self.programming_say_all());
        let Some(say) = self.commands.say_all.as_mut() else {
            return Ok(());
        };
        let request = &self.spoken_text.request;
        let (start, end) = request.range_extent();
        let received = say.course.text.receive(&ReceivedText {
            text: self.spoken_text.buffer.as_str(),
            asked: request.offset(),
            start,
            end,
            is_trimmed: self.spoken_text.buffer.trimmed(),
            unit: granularity,
        });
        let piece = match received {
            Received::Piece(piece) => piece,
            Received::Nothing(step) => {
                self.take_reading_step(step);
                return Ok(());
            }
        };
        self.phrase.clear();
        let part = write_part(&mut self.phrase, piece.text, style)?;
        let inside = if piece.is_whole(part.len()) {
            None
        } else {
            Some(i32::try_from(request.places_of(part))?)
        };
        say.course.text.go_on(&piece, inside);
        self.queue_reading_part()
    }

    // Tell that the voice left a part out, so that nobody takes the text for whole.
    pub(in super::super) fn tell_unsaid_part(&mut self) -> Result<(), Box<dyn Error>> {
        let notice = CommandNotice::UnsaidPart.text(self.voice.language());
        let scope = Scope::of_application(self.bus.as_str());
        self.speak_in(scope, notice, ClassAnnouncement::AnnouncementPolite)?;
        Ok(())
    }

    // Tell whether the last part has to be given again: a notice left it out, or the voice failed once with it.
    // One that sounded is kept, to go back from it.
    pub(in super::super) fn repeats_part(
        &mut self,
        end: EndOfWait,
    ) -> Result<bool, Box<dyn Error>> {
        let Some(say) = self.commands.say_all.as_mut() else {
            return Ok(false);
        };
        let (start, _) = self.spoken_text.request.range_extent();
        let heard = say.course.note_end(end, start);
        if heard == Heard::NeverSaid {
            self.tell_unsaid_part()?;
        }
        Ok(heard == Heard::Again)
    }

    // Queue what was written, or go on at once if it has no sound.
    fn queue_reading_part(&mut self) -> Result<(), Box<dyn Error>> {
        if self.phrase.as_str().trim().is_empty() {
            self.request_after_of_text();
            return Ok(());
        }
        let turn = self.enqueue_reading_line(self.spoken_text.cause)?;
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
                    phrase: self.phrase.as_str().into(),
                    mark,
                });
            }
            TurnOfReading::Ended => self.commands.say_all = None,
        }
        Ok(())
    }

    // Offer again what had no room, unless something has cut the voice meanwhile.
    pub(in super::super) fn offer_again(
        &mut self,
        refused: &RefusedText,
    ) -> Result<(), Box<dyn Error>> {
        if !self.voice.voice_uncut(&refused.mark) {
            self.commands.say_all = None;
            return Ok(());
        }
        // the text may have become a password while it waited
        if !self.reading_source_allowed() {
            self.cut_say_all();
            return Ok(());
        }
        self.phrase.clear();
        let _ = self.phrase.write_str(&refused.phrase);
        self.queue_reading_part()
    }

    /// Goes on without the text that was asked, if there is another way to read.
    pub(in super::super) fn say_all_failed(&mut self, granularity: TextGranularity) {
        let request = &self.spoken_text.request;
        let (cursor, has_answered) = (request.known_offset(), !request.is_unanswered());
        let Some(say) = self.commands.say_all.as_mut() else {
            return;
        };
        let step = say.course.text.fail(granularity, cursor, has_answered);
        self.take_reading_step(step);
    }
}
