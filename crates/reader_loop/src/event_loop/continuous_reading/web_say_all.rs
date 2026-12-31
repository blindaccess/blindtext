//! Read a loaded document one prepared row at a time.

use crate::LoopError;
use application_layer::{
    continuous_reading::{PageLines, write_part},
    known_objects::privacy::may_be_secret,
    queries::{AskedReview, ReviewQueries, StateReview},
    voice_port::VoiceMark,
};
use std::time::{Duration, Instant};

use crate::applications::RequestWindowReview;
use accessible_mirror::navigation_target::web_document;
use domain::{ObjectId, ReferenceObject, ReviewRows};

use super::super::commands::FirstPart;
use super::ReaderLoop;
use super::{EventOrderSpeech, OrderOfReading, TurnOfReading};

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

// The lines of the page, the order that can release the next one and what is left to bring.
struct WebReadingRows {
    lines: PageLines,
    waiting: Option<OrderOfReading>,
    /// The voice had no room for the last phrase, and the mark that it had then.
    refused: Option<VoiceMark>,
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
    // What is left once the browser has answered. What came is read, and the lack is told at the end.
    fn after(status: StateReview, is_taken: bool) -> Self {
        if is_taken && status == StateReview::CompleteState {
            Self::Nothing
        } else {
            Self::Lost
        }
    }

    const fn is_pending(&self) -> bool {
        !matches!(self, Self::Nothing | Self::Lost)
    }
}

impl WebSayAll {
    // The voice was cut: the line that waited for its turn has to be given again.
    pub(in super::super) fn stop_line(&mut self) {
        if let WebReadingStage::Speaking(rows) = &mut self.stage
            && rows.waiting.take().is_some() | rows.refused.take().is_some()
        {
            rows.lines.repeat_last();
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
            lines: PageLines::starting(rows),
            waiting: None,
            refused: None,
            rest,
        }
    }
}

impl WebReadingRows {
    // The phrase that had no room is given again.
    fn take_refused(&mut self) -> Option<VoiceMark> {
        let refused = self.refused.take();
        if refused.is_some() {
            self.lines.repeat_last();
        }
        refused
    }
}

impl ReaderLoop {
    // Begin at the first row while the loaded web document still has focus.
    pub(in super::super) fn start_web_say_all(&mut self, document: ObjectId) {
        self.cancel_web_say_all();
        let origin = ReferenceObject {
            sender: self.desk.bus.as_str(),
            path: self.desk.path.as_str(),
        };
        let service = self.desk.live.service_ref();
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
    ) -> Result<(), LoopError> {
        let Some(mut reading) = self.commands.web_say_all.take() else {
            return Ok(());
        };
        let mirror = self.desk.live.service_ref().mirror();
        let document = self
            .focus_current()
            .and_then(|object| web_document(mirror, object));
        if document != Some(reading.document) && !self.focus_is_being_confirmed() {
            self.commands.web_say_all = Some(reading);
            self.cancel_web_say_all();
            return Ok(());
        }
        if let WebReadingStage::Preparing(mut request) = reading.stage {
            let status = self.desk.live.service().advance_window_review(&mut request);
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
                if self
                    .commands
                    .review
                    .document_discovered(&self.desk, document)
                {
                    let service = self.desk.live.service_ref();
                    let request = service.request_expanded_document_review(first, None);
                    reading.rest = request.map_or(PageRest::Lost, |request| {
                        PageRest::Reading(Box::new(request))
                    });
                } else if Instant::now() > *limit {
                    reading.rest = PageRest::Lost;
                }
            }
            PageRest::Reading(request) => {
                let status = self.desk.live.service().advance_expanded_review(request);
                if status != StateReview::InProgress {
                    let rows = ReviewRows::from_document_fragments(request.document_fragments());
                    let is_taken = reading.lines.replace_rows(rows);
                    reading.rest = PageRest::after(status, is_taken);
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
    ) -> Result<Option<bool>, LoopError> {
        let Some(order) = &reading.waiting else {
            return Ok(Some(true));
        };
        if !self.voice.voice_uncut(order.mark()) {
            return Ok(None);
        }
        let Some(end) = event.and_then(|event| order.end_of_wait(event)) else {
            return Ok(Some(false));
        };
        if reading.lines.note_end(end) {
            self.tell_unsaid_part()?;
        }
        Ok(Some(true))
    }

    // Reuse continuous reading's speech orders and keep one row ahead.
    fn advance_web_rows(
        &mut self,
        reading: &mut WebReadingRows,
        event: Option<EventOrderSpeech>,
    ) -> Result<bool, LoopError> {
        let Some(has_ended) = self.row_ended(reading, event)? else {
            return Ok(false);
        };
        if !has_ended {
            return Ok(true);
        }
        let was_refused = reading.take_refused();
        if was_refused.is_some_and(|mark| !self.voice.voice_uncut(mark)) {
            return Ok(false);
        }
        loop {
            // a paragraph may have become a password since its line was prepared
            let mirror = self.desk.live.service_ref().mirror();
            let is_private = |object| may_be_secret(mirror, object);
            let Some(text) = reading.lines.next_text(is_private) else {
                break;
            };
            self.desk.phrase.clear();
            let part = write_part(&mut self.desk.phrase, text, (self.desk.language, false))?;
            let length = part.len();
            reading.lines.note_part(length);
            if !self.desk.phrase.as_str().trim().is_empty() {
                let cause = self.desk.causes.of_source(self.desk.marker.now_ns());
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
            self.desk.live.service().cancel_window_review(&mut request);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PageRest, StateReview};

    // The part of a page that the browser did not give is not waited for, and it is not its end.
    #[test]
    fn a_part_that_was_lost_is_not_pending() {
        assert!(!PageRest::Lost.is_pending());
    }

    // Half of a page is not a page, nor is one that cannot be joined to the line that was read.
    #[test]
    fn a_page_that_came_in_part_is_not_whole() {
        for (status, is_taken, is_whole) in [
            (StateReview::CompleteState, true, true),
            (StateReview::CompleteState, false, false),
            (StateReview::Partial, true, false),
            (StateReview::FailedAttempt, false, false),
        ] {
            let rest = PageRest::after(status, is_taken);
            assert_eq!(matches!(rest, PageRest::Nothing), is_whole);
        }
    }
}
