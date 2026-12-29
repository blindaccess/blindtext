//! What "say all" does with each text that it receives.
//!
//! A sentence may be longer than a phrase. It is then said by parts that end in a whole word, and
//! the reading goes on from the place where each one was cut.

use std::error::Error;
use std::fmt::{self, Write as _};

use domain::{ClassAnnouncement, TextFixed, whole_words};
use infrastructure_atspi::service::TextGranularity;
use infrastructure_audio::MarkAudio;
use messages::command_notice::CommandNotice;
use messages::language::SessionLanguage;
use messages::write_text_profile;

use super::super::super::speech_output::{EndOfWait, TurnOfReading};
use super::super::source_items::unsaid::Scope;
use super::super::{CAPACITY_TEXT, ReaderLoop};
use super::{AT_CURSOR, FirstPart, SayAll};

/// How a text is written: its language, and whether it is code.
type Style = (SessionLanguage, bool);

/// A text of the reading that had no room in the voice, and the mark of the voice at that time.
pub(in super::super) struct RefusedText {
    phrase: Box<str>,
    mark: MarkAudio,
}

// Add as much of a text as fits in the phrase, in whole words, and give what was written: nothing
// if the phrase was already full.
pub(in super::super) fn write_part<'a>(
    phrase: &mut TextFixed<CAPACITY_TEXT>,
    text: &'a str,
    (language, programming): Style,
) -> Result<&'a str, fmt::Error> {
    let before = *phrase;
    let mut part = text;
    loop {
        *phrase = before;
        write_text_profile(phrase, part, language, programming)?;
        let half = whole_words(&part[..part.floor_char_boundary(part.len() / 2)]);
        if !phrase.trimmed() {
            return Ok(part);
        }
        if half.is_empty() {
            *phrase = before;
            return Ok(half);
        }
        part = half;
    }
}

// Skip the separator that a sentence left out. A line may have none, so its next character is asked.
fn place_after(end: i32, text: &str, granularity: TextGranularity) -> i32 {
    let has_separator = text.ends_with(char::is_whitespace);
    let skips = !has_separator && granularity != TextGranularity::Line;
    end.saturating_add(i32::from(skips))
}

impl SayAll {
    // Go on inside a long sentence, or after the end of one that was said whole.
    fn advance(&mut self, next: i32, end: Option<i32>) {
        self.following = next;
        self.rest = end;
        self.sentence_end = end.or(self.sentence_end);
    }

    // Ask the line of the cursor. Only without its place the reading starts at the beginning.
    fn start_again(&mut self, cursor: Option<i32>) {
        self.following = cursor.unwrap_or(0);
        if cursor.is_some() {
            self.granularity = TextGranularity::Line;
        }
    }
}

impl ReaderLoop {
    /// Asks for the next text of a reading: the rest of a long sentence, or a new one.
    pub(in super::super) fn request_text_say_all(&mut self, granularity: TextGranularity) {
        let Some(say) = self.commands.say_all.as_ref() else {
            return;
        };
        let source = say.traversal.current_item().reference();
        if self.spoken_text.in_progress.is_some() {
            return;
        }
        if !self.reading_source_allowed() {
            self.cut_say_all();
            return;
        }
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        self.spoken_text.cause = cause;
        let service = self.live.service();
        let request = &mut self.spoken_text.request;
        let displacement = say.following;
        let outcome = match (say.rest, granularity) {
            (Some(end), _) => service.start_text_range(request, source, displacement..end),
            _ if displacement == AT_CURSOR => {
                service.start_text_at_caret(request, source, granularity)
            }
            (None, TextGranularity::Character) => service.start_character_literal(
                request,
                source.sender,
                source.file_path,
                displacement,
            ),
            (None, _) => service.start_text(
                request,
                source.sender,
                source.file_path,
                displacement,
                granularity,
            ),
        };
        if outcome.is_ok() {
            self.spoken_text.say_everything = true;
            self.spoken_text.in_progress = Some((cause, granularity, displacement));
            if let Some(say) = self.commands.say_all.as_mut() {
                say.asked_rest = say.rest;
            }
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
        say.asked_again = false;
        let displacement = say.place(&self.spoken_text.request);
        say.following = displacement;
        let (start, received_end) = self.spoken_text.request.range_extent();
        let end_point = say.rest.unwrap_or(received_end);
        let spoken_text = self.spoken_text.buffer.as_str();
        let text_line = spoken_text.trim_end_matches(['\n', '\r']);
        if granularity == TextGranularity::Character
            || text_line.is_empty()
            || received_end <= displacement
        {
            self.continue_after_of_empty(granularity);
            return Ok(());
        }
        let is_cut = self.spoken_text.buffer.trimmed() || received_end < end_point;
        let whole = if is_cut {
            whole_words(text_line)
        } else {
            text_line
        };
        self.phrase.clear();
        let part = write_part(&mut self.phrase, whole, style)?;
        if is_cut || part.len() < text_line.len() {
            let length = i32::try_from(self.spoken_text.request.places_of(part))?;
            say.advance(start.saturating_add(length), Some(end_point));
        } else {
            let following = place_after(end_point, spoken_text, granularity);
            say.advance(following.max(displacement.saturating_add(1)), None);
        }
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
        let has_failed = end == EndOfWait::Failed;
        if end == EndOfWait::LeftOut || has_failed && !std::mem::replace(&mut say.said_again, true)
        {
            return Ok(true);
        }
        say.said_again = false;
        if has_failed {
            self.tell_unsaid_part()?;
            return Ok(false);
        }
        let (start, _) = self.spoken_text.request.range_extent();
        let is_part = say.asked_rest.is_some();
        say.sounded
            .note(say.traversal.current_item(), start, is_part);
        Ok(false)
    }

    // Read again a text that a notice left out before it sounded, now after that notice.
    pub(in super::super) fn repeat_left_out(&mut self) {
        if let Some(say) = self.commands.say_all.as_mut() {
            let (start, _) = self.spoken_text.request.range_extent();
            say.advance(start, say.asked_rest);
        }
        self.request_line_say_all();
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
        self.phrase.clear();
        let _ = self.phrase.write_str(&refused.phrase);
        self.queue_reading_part()
    }

    /// a say-all request failed: without sentences it falls back to lines; without a character it
    /// moves on to the next object; otherwise it cuts.
    pub(in super::super) fn say_all_failed(&mut self, granularity: TextGranularity) {
        let known = self.spoken_text.request.known_offset();
        match (granularity, self.commands.say_all.as_mut()) {
            // The rest of a sentence is asked once more, and is never skipped in silence.
            (_, Some(say)) if say.rest.is_some() && !say.asked_again => {
                say.asked_again = true;
                self.request_line_say_all();
            }
            (_, Some(say)) if say.rest.is_some() => self.break_say_all(),
            (_, Some(say)) if say.following == AT_CURSOR => {
                say.start_again(known);
                self.request_line_say_all();
            }
            (TextGranularity::Sentence, Some(say)) => {
                say.granularity = TextGranularity::Line;
                self.request_line_say_all();
            }
            (TextGranularity::Character, _) => self.leave_checked_object(),
            _ => self.break_say_all(),
        }
    }

    // Go on after an object whose next character does not come. Without an answer nobody knows
    // whether that was its end.
    fn leave_checked_object(&mut self) {
        if self.spoken_text.request.is_unanswered() {
            self.break_say_all();
        } else {
            self.request_next_object();
        }
    }

    // Go on after a sentence that was read by parts, when nothing more comes from it.
    fn leave_long_sentence(&mut self) {
        if let Some(say) = self.commands.say_all.as_mut()
            && let Some(end) = say.rest.take()
        {
            say.following = end;
        }
        self.request_after_of_text();
    }

    // After an empty text, decide between a blank line and the end.
    pub(in super::super) fn continue_after_of_empty(&mut self, granularity: TextGranularity) {
        let Some(say) = self.commands.say_all.as_mut() else {
            return;
        };
        if say.rest.is_some() {
            self.leave_long_sentence();
            return;
        }
        if granularity == TextGranularity::Sentence {
            // an empty sentence: the line decides between a blank line and the end
            say.granularity = TextGranularity::Line;
            self.request_line_say_all();
            return;
        }
        let (_, end_point) = self.spoken_text.request.range_extent();
        let displacement = say.following;
        if end_point <= displacement {
            // The character at the boundary distinguishes an empty line from the end.
            if granularity == TextGranularity::Line && end_point == displacement {
                self.request_text_say_all(TextGranularity::Character);
            } else {
                self.request_next_object();
            }
            return;
        }
        let Some(following) = displacement.checked_add(1) else {
            self.request_next_object();
            return;
        };
        say.following = end_point.max(following);
        self.request_line_say_all();
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // The line [0, 3) of "abcXdef" is followed by a line with only the letter at 3.
    #[test]
    fn a_line_without_separator_loses_no_letter() {
        assert_eq!(place_after(3, "abc", TextGranularity::Line), 3);
        assert_eq!(place_after(4, "abc\n", TextGranularity::Line), 4);
        assert_eq!(place_after(4, "One.", TextGranularity::Sentence), 5);
        assert_eq!(place_after(5, "One.\n", TextGranularity::Sentence), 5);
        // the space already came, so the next sentence may be the only letter after it
        assert_eq!(place_after(5, "One. ", TextGranularity::Sentence), 5);
    }

    // Numbers grow when they are written as words, so the part shrinks until it fits.
    #[test]
    fn a_part_always_fits_in_the_phrase() {
        let style = (SessionLanguage::Spanish, false);
        let mut phrase = TextFixed::new_item();
        let short = "Una oración corta.";
        assert_eq!(write_part(&mut phrase, short, style), Ok(short));
        assert_eq!(phrase.as_str(), short);
        // what the phrase already has stays before it
        let numbers = "7654321 ".repeat(400);
        let part = write_part(&mut phrase, &numbers, style).unwrap();
        assert!(phrase.as_str().starts_with(short));
        assert!(!phrase.trimmed() && !part.is_empty() && part.len() < numbers.len());
        assert!(part.split(' ').all(|number| number == "7654321"));
        // nothing is taken as said when there is no room for it
        phrase.clear();
        let _ = phrase.write_str(&"a".repeat(CAPACITY_TEXT));
        for text in ["10", "1", "ñandú"] {
            assert_eq!(write_part(&mut phrase, text, style), Ok(""));
            assert!(phrase.as_str().ends_with('a'));
        }
        let mut read = 0;
        while read < numbers.trim_end().len() {
            phrase.clear();
            let part = write_part(&mut phrase, &numbers[read..], style).unwrap();
            assert!(!phrase.trimmed());
            read += part.len();
        }
    }
}
