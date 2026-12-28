//! Writes the reviewed unit and its context changes.

use std::error::Error;
use std::fmt::Write as _;

use domain::{ReviewCursor, ReviewUnit, TextFixed};
use infrastructure_audio::MarkAudio;
use messages::clipboard::text_shortened;
use messages::language::SessionLanguage;
use messages::screen_reader::{ReviewNotice, audit_boundary};
use messages::speak_focus::CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS;

use super::super::super::speech_output::{self, TurnOfReading};
use super::super::CAPACITY_TEXT;
use super::super::commands::write_part;
use super::web_context::WebContextOrigin;
use super::{AuditResponse, ReaderLoop, ReviewAction, ReviewFlat, action};

/// What the change of context can take of a phrase, so that the reviewed text always has room.
const CAPACITY_CONTEXT: usize = CAPACITY_TEXT / 2;

/// The end of the reviewed unit that is still to be said.
pub(in super::super) struct RestOfUnit {
    unit: ReviewUnit,
    bytes: usize,
    cause: u32,
    /// The mark of the voice when it had no room.
    refused: Option<MarkAudio>,
}

// Add where the cursor is now, and say so if it did not fit.
fn write_context(
    phrase: &mut TextFixed<CAPACITY_TEXT>,
    mut context: TextFixed<CAPACITY_CONTEXT>,
    language: SessionLanguage,
) -> std::fmt::Result {
    context.drop_cut_word();
    phrase.write_str(context.as_str())?;
    if context.trimmed() {
        write!(phrase, "{} ", text_shortened(language))?;
    }
    Ok(())
}

impl ReviewFlat {
    // An edge is not the end while more lines are on their way.
    fn edge_notice(&self, language: SessionLanguage) -> &'static str {
        if self.expanding() {
            ReviewNotice::InProgress.text(language)
        } else {
            audit_boundary(language)
        }
    }

    // The web document and the object under a cursor.
    fn web_origin(&self, cursor: &ReviewCursor) -> Option<WebContextOrigin> {
        Some(WebContextOrigin {
            document: self.web_document?,
            object: cursor.source_position(&self.rows)?.object,
        })
    }
}

impl ReaderLoop {
    // Moves the cursor when appropriate and reads the visible unit.
    pub(super) fn say_review(
        &mut self,
        response: AuditResponse,
        notice: Option<&str>,
    ) -> Result<(), Box<dyn Error>> {
        let Some(audit) = self.commands.audit.as_mut() else {
            return Ok(());
        };
        let Some(action) = response.action() else {
            return Ok(());
        };
        let language = self.voice.language();
        if action
            .direction
            .is_some_and(|direction| !audit.cursor.step(&audit.rows, action.unit, direction))
        {
            let notice = audit.edge_notice(language);
            return self.announce_audit_state(notice, response.cause());
        }
        if audit.cursor.read(&audit.rows, action.unit).is_none() {
            return Ok(());
        }
        audit.rows.rest(&mut audit.cursor, action.unit);
        audit.last_unit = action.unit;
        self.phrase.clear();
        if let Some(notice) = notice {
            let _ = write!(self.phrase, "{notice} ");
        }
        self.write_web_transition()?;
        let (letter, left_out) = self.write_reviewed_unit(action.unit)?;
        self.voice.cut_off()?;
        self.arm_capital_tone(letter);
        self.say_after_cut(response.cause())?;
        self.say_rest_after_answer(RestOfUnit {
            unit: action.unit,
            bytes: left_out,
            cause: response.cause(),
            refused: None,
        })?;
        self.anticipate_review_line(action);
        Ok(())
    }

    // Say what the cursor of a page entered or left.
    fn write_web_transition(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(audit) = self.commands.audit.as_mut() else {
            return Ok(());
        };
        if let Some(origin) = audit.web_origin(&audit.cursor) {
            let language = self.voice.language();
            let mirror = self.live.service_ref().mirror();
            let mut context = TextFixed::<CAPACITY_CONTEXT>::new_item();
            audit
                .web_context
                .write_transition(&mut context, mirror, origin, language)?;
            write_context(&mut self.phrase, context, language)?;
        }
        Ok(())
    }

    // Add the unit under the cursor, and give its only letter and the bytes that did not fit.
    fn write_reviewed_unit(
        &mut self,
        unit: ReviewUnit,
    ) -> Result<(Option<char>, usize), Box<dyn Error>> {
        let language = self.voice.language();
        let audit = self.commands.audit.as_ref();
        let text = audit.and_then(|audit| audit.cursor.read(&audit.rows, unit));
        let text = text.unwrap_or_default();
        let line = audit.and_then(|audit| audit.cursor.read(&audit.rows, ReviewUnit::Line));
        if text.is_empty() && line.is_some_and(|line| !line.trim().is_empty()) {
            // the cursor waits after the last letter, and the line is not blank
            self.phrase
                .write_str(messages::screen_reader::review_line_end(language))?;
            return Ok((None, 0));
        }
        let before = self.phrase;
        let capitals = self.spoken_text.capitals;
        action::write_unit(&mut self.phrase, text, (unit, capitals), language);
        // The numbers of a long line may grow until it does not fit.
        let mut left_out = 0;
        if self.phrase.trimmed() {
            self.phrase = before;
            let line = text.trim();
            left_out = line.len() - write_part(&mut self.phrase, line, (language, false))?.len();
        }
        Ok((action::single_character(text, unit), left_out))
    }

    // Say the end of a unit, or leave it with its start if the voice had no room for that one.
    pub(in super::super) fn say_rest_after_answer(
        &mut self,
        rest: RestOfUnit,
    ) -> Result<(), Box<dyn Error>> {
        if let Some(start) = &mut self.announcement.refused {
            start.rest = Some(rest);
            return Ok(());
        }
        self.say_rest_of_unit(rest)
    }

    // Queue the end of the unit that did not fit in the phrases before. What the voice has no room
    // for is offered again later.
    fn say_rest_of_unit(&mut self, mut rest: RestOfUnit) -> Result<(), Box<dyn Error>> {
        let style = (self.voice.language(), false);
        while rest.bytes > 0 {
            let Some(audit) = self.commands.audit.as_mut() else {
                return Ok(());
            };
            let text = audit.cursor.read(&audit.rows, rest.unit);
            let text = text.unwrap_or_default().trim();
            let Some(end) = text.get(text.len().saturating_sub(rest.bytes)..) else {
                return Ok(());
            };
            let length = end.len();
            self.phrase.clear();
            let part = write_part(&mut self.phrase, end, style)?.len();
            match self.enqueue_reading_line(rest.cause)? {
                TurnOfReading::Taken(_) if part > 0 => rest.bytes = length - part,
                TurnOfReading::Refused(mark) => {
                    rest.refused = Some(mark);
                    if let Some(audit) = self.commands.audit.as_mut() {
                        audit.rest_of_unit = Some(rest);
                    }
                    return Ok(());
                }
                _ => return Ok(()),
            }
        }
        Ok(())
    }

    // Go on with the end of the reviewed unit while nothing cuts the voice.
    pub(super) fn advance_rest_of_unit(&mut self) -> Result<(), Box<dyn Error>> {
        let audit = self.commands.audit.as_mut();
        let Some(mut rest) = audit.and_then(|audit| audit.rest_of_unit.take()) else {
            return Ok(());
        };
        let mark = rest.refused.take();
        if mark.is_some_and(|mark| self.voice.voice_uncut(&mark)) {
            self.say_rest_of_unit(rest)?;
        }
        Ok(())
    }

    // Prepare the line that the same key would read next, while this one sounds.
    fn anticipate_review_line(&mut self, action: ReviewAction) {
        let (Some(audit), ReviewUnit::Line, Some(direction)) =
            (self.commands.audit.as_ref(), action.unit, action.direction)
        else {
            return;
        };
        let mut cursor = audit.cursor.clone();
        if !cursor.step(&audit.rows, action.unit, direction) {
            return;
        }
        let Some(text) = cursor.read(&audit.rows, action.unit) else {
            return;
        };
        let language = self.voice.language();
        let mut phrase = TextFixed::<CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS>::new_item();
        if let Some(origin) = audit.web_origin(&cursor) {
            let mirror = self.live.service_ref().mirror();
            if audit
                .web_context
                .write_change(&mut phrase, mirror, origin, language)
                .is_err()
            {
                return;
            }
        }
        let capitals = self.spoken_text.capitals;
        action::write_unit(&mut phrase, text, (action.unit, capitals), language);
        speech_output::anticipate(&mut self.voice, phrase.as_str());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A list with an endless name leaves room for the line that is read in it.
    #[test]
    fn a_long_context_does_not_take_the_place_of_the_text() {
        let mut context = TextFixed::new_item();
        let _ = context.write_str(&"name ".repeat(CAPACITY_TEXT));
        let mut phrase = TextFixed::new_item();
        write_context(&mut phrase, context, SessionLanguage::English).unwrap();
        assert!(phrase.as_str().ends_with("name. Text shortened. "));
        let part = write_part(&mut phrase, "10", (SessionLanguage::English, false));
        assert_eq!(part, Ok("10"));
        assert!(phrase.as_str().ends_with(". 10"));
    }
}
