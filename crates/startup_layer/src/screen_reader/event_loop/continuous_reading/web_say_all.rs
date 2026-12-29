//! Read a loaded document one prepared row at a time.

use std::error::Error;
use std::ops::Range;
use std::time::{Duration, Instant};

use domain::{NavigationDirection, ObjectId, ReviewCursor, ReviewRows, ReviewUnit};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::navigation_target::web_document;
use infrastructure_atspi::service::{RequestWindowReview, StateReview};
use infrastructure_audio::MarkAudio;

use super::super::commands::{FirstPart, write_part};
use super::ReaderLoop;
use super::{EndOfWait, EventOrderSpeech, OrderOfReading, TurnOfReading};

// Keep the request and its speech attached to the loaded document.
pub(in super::super) struct WebSayAll {
    document: ObjectId,
    stage: WebReadingStage,
}

// Fetch the document or queue rows as their preceding order starts.
enum WebReadingStage {
    Preparing(Box<RequestWindowReview>),
    Speaking(WebReadingRows),
}

// Track the next row and the order that can release it.
struct WebReadingRows {
    rows: ReviewRows,
    cursor: ReviewCursor,
    started: bool,
    /// The bytes of the line that its last phrase said.
    part: Range<usize>,
    /// A notice left out the last phrase before it sounded.
    repeat: bool,
    /// The voice could not say the last phrase, and it was given again.
    said_again: bool,
    waiting: Option<OrderOfReading>,
    /// The voice had no room for the last phrase, and the mark that it had then.
    refused: Option<MarkAudio>,
    rest: PageRest,
}

/// Longest wait for the browser to tell what the rest of the page has.
const LONGEST_DISCOVERY: Duration = Duration::from_secs(60);

// The part of the page that its first lines left out.
enum PageRest {
    Nothing,
    /// The browser did not give it.
    Lost,
    /// The objects of the page are still being discovered.
    Wanted(Box<RequestWindowReview>, Instant),
    Reading(Box<RequestWindowReview>),
}

impl PageRest {
    const fn is_pending(&self) -> bool {
        !matches!(self, Self::Nothing | Self::Lost)
    }
}

impl WebSayAll {
    // The voice was cut: the line that waited for its turn has to be given again.
    pub(in super::super) fn stop_line(&mut self) {
        if let WebReadingStage::Speaking(rows) = &mut self.stage {
            rows.repeat |= rows.waiting.take().is_some() | rows.refused.take().is_some();
        }
    }

    // The time of a pause does not count for the browser.
    pub(in super::super) fn add_pause(&mut self, pause: Duration) {
        if let WebReadingStage::Speaking(rows) = &mut self.stage
            && let PageRest::Wanted(_, limit) = &mut rows.rest
        {
            *limit += pause;
        }
    }
}

impl WebReadingRows {
    // Start with the lines of the first answer, which may only have what the window shows.
    fn first(request: Box<RequestWindowReview>, status: StateReview) -> Self {
        let rows = ReviewRows::from_document_fragments(request.document_fragments());
        let rest = if status == StateReview::CompleteState {
            PageRest::Nothing
        } else {
            let limit = Instant::now() + LONGEST_DISCOVERY;
            PageRest::Wanted(request, limit)
        };
        Self {
            rows,
            cursor: ReviewCursor::default(),
            started: false,
            part: 0..0,
            repeat: false,
            said_again: false,
            waiting: None,
            refused: None,
            rest,
        }
    }

    // Give what is left of the line, or the next one. What did not sound is given again.
    fn next_text(&mut self) -> Option<&str> {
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
        line.get(self.part.start..)
    }

    // Note how much of the text went into the phrase.
    const fn note_part(&mut self, length: usize) {
        self.part.end = self.part.start + length;
    }

    // Note what became of the last phrase. Tells whether the voice has failed twice with it, and then the
    // reading goes on without it.
    fn note_end(&mut self, end: EndOfWait) -> bool {
        let has_failed = end == EndOfWait::Failed;
        let is_second = self.said_again && has_failed;
        self.said_again = has_failed && !is_second;
        self.repeat = end == EndOfWait::LeftOut || self.said_again;
        is_second
    }

    // Take the lines of the whole page without losing the one that was being said.
    fn replace_rows(&mut self, rows: ReviewRows) {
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
        }
        self.rest = PageRest::Nothing;
    }
}

impl ReaderLoop {
    // Begin at the first row while the loaded web document still has focus.
    pub(in super::super) fn start_web_say_all(&mut self, document: ObjectId) {
        self.cancel_web_say_all();
        let origin = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        let service = self.live.service_ref();
        if let Some(request) = service.request_document_review(origin) {
            self.commands.web_say_all = Some(WebSayAll {
                document,
                stage: WebReadingStage::Preparing(Box::new(request)),
            });
        }
    }

    // Progress discovery and speech without blocking the input loop.
    pub(super) fn advance_web_say_all(
        &mut self,
        event: Option<EventOrderSpeech>,
    ) -> Result<(), Box<dyn Error>> {
        let Some(mut reading) = self.commands.web_say_all.take() else {
            return Ok(());
        };
        let mirror = self.live.service_ref().mirror();
        let document = self
            .focus_current()
            .and_then(|object| web_document(mirror, object));
        if document != Some(reading.document) && !self.focus_is_being_confirmed() {
            self.commands.web_say_all = Some(reading);
            self.cancel_web_say_all();
            return Ok(());
        }
        if let WebReadingStage::Preparing(mut request) = reading.stage {
            let status = self.live.service().advance_window_review(&mut request);
            reading.stage = if status == StateReview::InProgress {
                WebReadingStage::Preparing(request)
            } else {
                WebReadingStage::Speaking(WebReadingRows::first(request, status))
            };
        }
        if let WebReadingStage::Speaking(rows) = &mut reading.stage {
            self.advance_page_rest(rows, reading.document);
            let goes_on = self.advance_web_rows(rows, event)?;
            self.commands.web_say_all = Some(reading);
            if !goes_on {
                // The rest of the page may still have a question in flight.
                self.cancel_web_say_all();
            }
            return Ok(());
        }
        self.commands.web_say_all = Some(reading);
        Ok(())
    }

    // Read the rest of the page in the background and go on from the line that was being said.
    fn advance_page_rest(&mut self, reading: &mut WebReadingRows, document: ObjectId) {
        match &mut reading.rest {
            PageRest::Nothing | PageRest::Lost => {}
            PageRest::Wanted(first, limit) => {
                if self.document_discovered(document) {
                    let service = self.live.service_ref();
                    let request = service.request_expanded_document_review(first, None);
                    reading.rest = request.map_or(PageRest::Lost, |request| {
                        PageRest::Reading(Box::new(request))
                    });
                } else if Instant::now() > *limit {
                    reading.rest = PageRest::Lost;
                }
            }
            PageRest::Reading(request) => {
                let status = self.live.service().advance_expanded_review(request);
                if status != StateReview::InProgress {
                    let rows = ReviewRows::from_document_fragments(request.document_fragments());
                    reading.replace_rows(rows);
                    if status == StateReview::FailedAttempt {
                        reading.rest = PageRest::Lost;
                    }
                }
            }
        }
    }

    // Tell whether the last row ended, and note if it has to be said again. There is nothing to tell
    // when the voice was cut.
    fn row_ended(
        &mut self,
        reading: &mut WebReadingRows,
        event: Option<EventOrderSpeech>,
    ) -> Result<Option<bool>, Box<dyn Error>> {
        let Some(order) = &reading.waiting else {
            return Ok(Some(true));
        };
        if !self.voice.reading_current(order) {
            return Ok(None);
        }
        let Some(end) = event.and_then(|event| order.end_of_wait(event)) else {
            return Ok(Some(false));
        };
        if reading.note_end(end) {
            self.tell_unsaid_part()?;
        }
        Ok(Some(true))
    }

    // Reuse continuous reading's speech orders and keep one row ahead.
    fn advance_web_rows(
        &mut self,
        reading: &mut WebReadingRows,
        event: Option<EventOrderSpeech>,
    ) -> Result<bool, Box<dyn Error>> {
        let Some(has_ended) = self.row_ended(reading, event)? else {
            return Ok(false);
        };
        if !has_ended {
            return Ok(true);
        }
        let was_refused = reading.refused.take();
        let is_cut = |mark: &MarkAudio| !self.voice.voice_uncut(mark);
        if was_refused.as_ref().is_some_and(is_cut) {
            return Ok(false);
        }
        reading.repeat |= was_refused.is_some();
        while let Some(text) = reading.next_text() {
            self.phrase.clear();
            let part = write_part(&mut self.phrase, text, (self.voice.language(), false))?;
            let length = part.len();
            reading.note_part(length);
            if !self.phrase.as_str().trim().is_empty() {
                let cause = self.origin_state.of_source(self.indicator.now_ns());
                reading.waiting = None;
                match self.enqueue_reading_line(cause)? {
                    TurnOfReading::Taken(order) => reading.waiting = Some(order),
                    TurnOfReading::Refused(mark) => {
                        self.counters.rejections_queue += u32::from(was_refused.is_none());
                        reading.refused = Some(mark);
                    }
                    TurnOfReading::Ended => return Ok(false),
                }
                return Ok(true);
            }
        }
        // The last line of the window is not the end of the page.
        reading.waiting = None;
        self.note_lost_rest(reading);
        Ok(reading.rest.is_pending())
    }

    // Whoever listens does not have to take the last line that came for the end of the page.
    fn note_lost_rest(&mut self, reading: &WebReadingRows) {
        if matches!(reading.rest, PageRest::Lost) {
            self.commands.first_part = FirstPart::Broken;
        }
    }

    // Cancel discovery when input, focus, or a reload interrupts reading.
    pub(in super::super) fn cancel_web_say_all(&mut self) {
        if let Some(reading) = self.commands.web_say_all.take() {
            self.discard_page_reading(reading);
        }
    }

    // Leave the question that a reading had in flight.
    pub(in super::super) fn discard_page_reading(&mut self, reading: WebSayAll) {
        if let WebReadingStage::Preparing(mut request)
        | WebReadingStage::Speaking(WebReadingRows {
            rest: PageRest::Reading(mut request),
            ..
        }) = reading.stage
        {
            self.live.service().cancel_window_review(&mut request);
        }
    }
}

#[cfg(test)]
mod tests {
    use domain::{ReviewFragment, ReviewPoint};

    use super::*;

    // The lines of a page, each one in an object of its own.
    fn page(lines: &[&str]) -> WebReadingRows {
        let fragments = lines.iter().zip(1..).map(|(text, object)| ReviewFragment {
            text,
            window_position: None,
            source: ReviewPoint {
                object: ObjectId::new_item(object).unwrap(),
                offset: 0,
            },
            continues_line: false,
            measure: domain::RunMeasure::default(),
        });
        WebReadingRows {
            rows: ReviewRows::from_document_fragments(fragments),
            cursor: ReviewCursor::default(),
            started: false,
            part: 0..0,
            repeat: false,
            said_again: false,
            waiting: None,
            refused: None,
            rest: PageRest::Nothing,
        }
    }

    // Give the next text and note how much of it went into the phrase.
    fn say(page: &mut WebReadingRows, length: usize) -> Option<String> {
        let text = page.next_text().map(str::to_owned)?;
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

    // The part of a page that the browser did not give is not waited for, and it is not its end.
    #[test]
    fn a_part_that_was_lost_is_not_pending() {
        let mut page = page(&["uno"]);
        page.rest = PageRest::Lost;
        assert!(!page.rest.is_pending());
    }

    // A line that does not fit goes on from where its last phrase ended.
    #[test]
    fn a_long_line_is_read_to_its_end() {
        let mut page = page(&["uno dos tres", "", "fin"]);
        assert_eq!(say(&mut page, 3).as_deref(), Some("uno dos tres"));
        assert_eq!(say(&mut page, 4).as_deref(), Some(" dos tres"));
        // a notice left that phrase out, so it is said again
        page.repeat = true;
        assert_eq!(say(&mut page, 4).as_deref(), Some(" dos tres"));
        assert_eq!(say(&mut page, 99).as_deref(), Some(" tres"));
        assert_eq!(say(&mut page, 99).as_deref(), Some(""));
        assert_eq!(say(&mut page, 99).as_deref(), Some("fin"));
        assert_eq!(say(&mut page, 99), None);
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
