//! The lines of a page that is read whole, one ahead of the voice.

use std::ops::Range;

use domain::{NavigationDirection, ObjectId, ReviewCursor, ReviewRows, ReviewUnit};

use super::EndOfWait;

/// The next line, and how much of it was said.
pub struct PageLines {
    rows: ReviewRows,
    cursor: ReviewCursor,
    started: bool,
    /// The bytes of the line that its last phrase said.
    part: Range<usize>,
    /// The last phrase did not sound.
    repeat: bool,
    /// The voice could not say the last phrase, and it was given again.
    said_again: bool,
}

impl PageLines {
    /// Starts before the first line.
    #[must_use]
    pub fn starting(rows: ReviewRows) -> Self {
        Self {
            rows,
            cursor: ReviewCursor::default(),
            started: false,
            part: 0..0,
            repeat: false,
            said_again: false,
        }
    }

    /// Gives the last phrase again, because it did not sound.
    pub const fn repeat_last(&mut self) {
        self.repeat = true;
    }

    /// Gives what is left of the line, or the next one. What did not sound is given again.
    /// A line that has something private by now is given blank.
    pub fn next_text(&mut self, is_private: impl Fn(ObjectId) -> bool) -> Option<&str> {
        let line = self.cursor.read(&self.rows, ReviewUnit::Line);
        let is_said = line.is_none_or(|line| self.part.end >= line.len());
        if std::mem::take(&mut self.repeat) {
            self.part.end = self.part.start;
        } else if std::mem::replace(&mut self.started, true) && is_said {
            if !self
                .cursor
                .step(&self.rows, ReviewUnit::Line, NavigationDirection::Next)
            {
                return None;
            }
            self.part = 0..0;
        }
        self.part.start = self.part.end;
        let line = self.cursor.read(&self.rows, ReviewUnit::Line)?;
        if self.cursor.line_sources(&self.rows).any(is_private) {
            self.part = line.len()..line.len();
            return Some("");
        }
        line.get(self.part.start..)
    }

    /// Notes how much of the text went into the phrase.
    pub const fn note_part(&mut self, length: usize) {
        self.part.end = self.part.start + length;
    }

    /// Notes what became of the last phrase. Tells whether the voice has failed twice with it, and then the
    /// reading goes on without it.
    pub fn note_end(&mut self, end: EndOfWait) -> bool {
        // a notice that takes its place says nothing about the voice, so the failure still counts
        if end == EndOfWait::LeftOut {
            self.repeat = true;
            return false;
        }
        let has_failed = end == EndOfWait::Failed;
        let is_second = self.said_again && has_failed;
        self.said_again = has_failed && !is_second;
        self.repeat = self.said_again;
        is_second
    }

    /// Takes the lines of the whole page without losing the one that was being said. Tells whether it
    /// could: without that line nobody knows where to go on.
    pub fn replace_rows(&mut self, rows: ReviewRows) -> bool {
        let mut cursor = ReviewCursor::default();
        let point = self.cursor.source_position(&self.rows);
        if point.is_some_and(|point| cursor.locate_source(&rows, point)) {
            let line = cursor.read(&rows, ReviewUnit::Line);
            let before = self.cursor.read(&self.rows, ReviewUnit::Line);
            // a line that only grew goes on from the same place
            let only_grew = line
                .zip(before)
                .is_some_and(|(line, before)| line.starts_with(before));
            if !only_grew {
                self.part = 0..line.map_or(0, str::len);
            }
            self.rows = rows;
            self.cursor = cursor;
        } else if self.cursor.read(&self.rows, ReviewUnit::Line).is_none() {
            // the window had no line, so the page is read from its first one
            self.rows = rows;
            self.cursor = cursor;
            self.started = false;
            self.part = 0..0;
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod test_suite {
    use domain::{ReviewFragment, ReviewPoint};

    use super::*;

    // The lines of a page, each one in an object of its own.
    fn page(lines: &[&str]) -> PageLines {
        let fragments = lines.iter().zip(1..).map(|(text, object)| ReviewFragment {
            text,
            window_position: None,
            source: ReviewPoint {
                object: ObjectId::new(object).unwrap(),
                offset: 0,
            },
            continues_line: false,
            measure: domain::RunMeasure::default(),
        });
        PageLines::starting(ReviewRows::from_document_fragments(fragments))
    }

    // Give the next text and note how much of it went into the phrase.
    fn say(page: &mut PageLines, length: usize) -> Option<String> {
        let text = page.next_text(|_| false).map(str::to_owned)?;
        page.note_part(length.min(text.len()));
        Some(text)
    }

    // A phrase that the voice cannot say is given twice, and then the user is told.
    #[test]
    fn a_phrase_without_a_voice_is_given_again_once() {
        let mut page = page(&["uno", "dos", "tres"]);
        assert_eq!(say(&mut page, 99).as_deref(), Some("uno"));
        assert!(!page.note_end(EndOfWait::Finished));
        for tells in [false, true] {
            assert_eq!(say(&mut page, 99).as_deref(), Some("dos"));
            assert_eq!(page.note_end(EndOfWait::Failed), tells);
        }
        // the next one has its own two times
        for tells in [false, true] {
            assert_eq!(say(&mut page, 99).as_deref(), Some("tres"));
            assert_eq!(page.note_end(EndOfWait::Failed), tells);
        }
        assert_eq!(say(&mut page, 99), None);
    }

    // A notice between both failures does not give the phrase a third time.
    #[test]
    fn a_notice_does_not_hide_a_failure() {
        let mut page = page(&["uno", "dos"]);
        for (end, tells) in [
            (EndOfWait::Failed, false),
            (EndOfWait::LeftOut, false),
            (EndOfWait::Failed, true),
        ] {
            assert_eq!(say(&mut page, 99).as_deref(), Some("uno"));
            assert_eq!(page.note_end(end), tells);
        }
        assert_eq!(say(&mut page, 99).as_deref(), Some("dos"));
    }

    // A line that does not fit goes on from where its last phrase ended.
    #[test]
    fn a_long_line_is_read_to_its_end() {
        let mut page = page(&["uno dos tres", "", "fin"]);
        assert_eq!(say(&mut page, 3).as_deref(), Some("uno dos tres"));
        assert_eq!(say(&mut page, 4).as_deref(), Some(" dos tres"));
        // a notice left that phrase out, so it is said again
        page.repeat_last();
        assert_eq!(say(&mut page, 4).as_deref(), Some(" dos tres"));
        assert_eq!(say(&mut page, 99).as_deref(), Some(" tres"));
        assert_eq!(say(&mut page, 99).as_deref(), Some(""));
        assert_eq!(say(&mut page, 99).as_deref(), Some("fin"));
        assert_eq!(say(&mut page, 99), None);
    }

    // A paragraph that became a password is left out, and the reading goes on after it.
    #[test]
    fn a_line_that_became_private_is_not_given() {
        let mut page = page(&["uno", "clave", "tres"]);
        let secret = ObjectId::new(2);
        let mut said = Vec::new();
        while let Some(text) = page.next_text(|object| Some(object) == secret) {
            said.push(text.to_owned());
            let length = text.len();
            page.note_part(length);
        }
        assert_eq!(said, ["uno", "", "tres"]);
    }

    // The rest of the page comes while a line is being said by parts.
    #[test]
    fn new_lines_keep_what_was_said() {
        let mut reading = page(&["uno dos tres"]);
        say(&mut reading, 3);
        reading.replace_rows(page(&["uno dos tres", "fin"]).rows);
        assert_eq!(say(&mut reading, 99).as_deref(), Some(" dos tres"));
        assert_eq!(say(&mut reading, 99).as_deref(), Some("fin"));
        let mut reading = page(&["uno dos tres"]);
        say(&mut reading, 3);
        reading.replace_rows(page(&["otro", "fin"]).rows);
        assert_eq!(say(&mut reading, 99).as_deref(), Some("fin"));
        // the window had nothing to say, and the page has
        let mut reading = page(&[]);
        assert_eq!(say(&mut reading, 99), None);
        reading.replace_rows(page(&["uno", "dos"]).rows);
        assert_eq!(say(&mut reading, 99).as_deref(), Some("uno"));
        assert_eq!(say(&mut reading, 99).as_deref(), Some("dos"));
    }
}
