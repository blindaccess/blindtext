//! The phrase that says the text received for a place of the cursor.

use std::fmt::{self, Write as _};

use domain::{StyleUppercase, TextGranularity};
use messages::indentation::{write_code_line_with_indentation, write_line_with_indentation};
use messages::language::SessionLanguage;
use messages::screen_reader::{ReaderAnnouncement, text_cut};
use messages::{write_capital_word, write_character_in, write_code_text, write_text_profile};

use super::super::ReaderLoop;
use application_layer::{
    cut_text::write_or_notice, known_objects::web_metadata::is_code_editor, queries::AskedText,
    voice_port::Tone,
};

// Writes one character, with the word for a capital letter first when the user chose it.
pub(in super::super) fn write_letter(
    out: &mut impl fmt::Write,
    character: char,
    capitals: StyleUppercase,
    language: SessionLanguage,
) -> fmt::Result {
    if character.is_uppercase() && capitals == StyleUppercase::Word {
        write_capital_word(out, language)?;
    }
    write_character_in(out, character, language)
}

impl ReaderLoop {
    /// Arms in the fixed buffer what is to be said about the received text; `false` if there is
    /// nothing to say.
    ///
    /// For the line: if the range returned by the toolkit does not contain the cursor, the cursor's
    /// line is the empty one between the two: GTK returns the next line when the cursor ended up on
    /// a blank line.
    pub(super) fn assemble_phrase_text(
        &mut self,
        granularity: TextGranularity,
        displacement: i32,
    ) -> bool {
        self.desk.phrase.clear();
        let programming = self.programming_text();
        let spoken_text = self.cursor_text.buffer.as_str();
        let written = match granularity {
            TextGranularity::Character => match spoken_text.chars().next() {
                Some(character) => {
                    let (capitals, language) = (self.cursor_text.capitals, self.desk.language);
                    let written =
                        write_letter(&mut self.desk.phrase, character, capitals, language);
                    if self.desk.phrase.is_empty() {
                        let _ = self
                            .desk
                            .phrase
                            .write_str(messages::control_character(language));
                    }
                    written.is_ok()
                }
                // The place after the last character: End and the last Right arrow stop there.
                None => self.write_blank().is_ok(),
            },
            TextGranularity::Word | TextGranularity::Sentence if spoken_text.trim().is_empty() => {
                self.write_blank().is_ok()
            }
            TextGranularity::Word | TextGranularity::Sentence => {
                let language = self.desk.language;
                write_or_notice(
                    &mut self.desk.phrase,
                    (spoken_text.trim(), self.cursor_text.buffer.trimmed()),
                    text_cut(language),
                    |phrase, part| {
                        if programming {
                            write_code_text(phrase, part, language)
                        } else {
                            phrase.write_str(part)
                        }
                    },
                )
                .is_ok()
            }
            TextGranularity::Line => self.write_line(displacement, programming).is_ok(),
        };
        written && !self.desk.phrase.is_empty()
    }

    // Say that there is nothing to read in this place, or that it comes after more blanks than fit.
    fn write_blank(&mut self) -> fmt::Result {
        if self.cursor_text.buffer.trimmed() {
            return self.desk.phrase.write_str(text_cut(self.desk.language));
        }
        let blank = ReaderAnnouncement::Blank.text(self.desk.language);
        self.desk.phrase.write_str(blank)
    }

    // Plays the capital tone before a capital letter read alone, when the user chose it.
    pub(in super::super) fn arm_capital_tone(&mut self, letter: Option<char>) {
        if self.cursor_text.capitals == StyleUppercase::Tone
            && letter.is_some_and(char::is_uppercase)
        {
            self.voice.play(Tone::Capital);
        }
    }

    // The programming profile applies only to the active code editor.
    pub(in super::super) fn programming_text(&self) -> bool {
        self.cursor_text.programming_profile
            && self
                .focus_current()
                .is_some_and(|object| is_code_editor(self.desk.live.service_ref().mirror(), object))
    }

    // Speak a provider line with the selected formatting and indentation.
    fn write_line(&mut self, displacement: i32, programming: bool) -> fmt::Result {
        let (startup_state, end_point) = self.cursor_text.request.range_extent();
        let text_line = self
            .cursor_text
            .buffer
            .as_str()
            .trim_end_matches(['\n', '\r']);
        // Blanks have no sound, and only the indentation says how many there are.
        let blank = if self.cursor_text.indentation {
            text_line.is_empty()
        } else {
            text_line.trim().is_empty()
        };
        if !(startup_state..=end_point).contains(&displacement) {
            let blank = ReaderAnnouncement::Blank.text(self.desk.language);
            return self.desk.phrase.write_str(blank);
        }
        if blank {
            return self.write_blank();
        }
        let language = self.desk.language;
        let has_indentation = self.cursor_text.indentation;
        write_or_notice(
            &mut self.desk.phrase,
            (text_line, self.cursor_text.buffer.trimmed()),
            text_cut(language),
            |phrase, part| match (programming, has_indentation) {
                (true, true) => write_code_line_with_indentation(phrase, part, language),
                (false, true) => write_line_with_indentation(phrase, part, language),
                (_, false) => write_text_profile(phrase, part, language, programming),
            },
        )
    }
}
