//! the cursor text (f11.012): what is said when the cursor moves inside a text field.
//!
//! the granularity is decided by the last navigation key that the input thread drained: vertical
//! arrows, page up and down, and Ctrl+Home or Ctrl+End request the line; horizontal arrows, Home
//! and End request the character; Ctrl+horizontal arrow requests the word. without a key waiting
//! for its movement —the program moved the cursor— nothing is said.
//!
//! the text is requested without blocking with [`Service::start_text`] and collected on
//! each pass. a single request in flight: the last movement wins and waits for the previous reply
//! to arrive. the text is copied into a fixed buffer and the phrase is assembled right there: the
//! path does not reserve memory.

mod inner_source;
mod next_paragraph;
mod phrase;

use crate::LoopError;
pub(super) use inner_source::event_in_focus;
pub(super) use phrase::write_letter;

use std::time::Instant;

use crate::applications::RequestText;
use application_layer::{
    SpeechRefusal,
    cursor_moves::{
        CursorMovement, CursorMoves, Insistence, InsistenceTurn, PlaceAsked, TextArrival,
    },
    marks::StageText,
    queries::{AskedText, EventBatch, Reply, TextQueries},
};
use messages::command_notice::CommandNotice;

use domain::{
    Happening, ObjectAddress, ReferenceObject, StyleUppercase, TextFixed, TextGranularity,
};

use super::ReaderLoop;
use crate::event_loop::CAPACITY_TEXT;
use inner_source::InnerSource;

/// keyboard-state mask that marks control on (`XKB_MOD_NAME_CTRL`).
pub(super) use application_layer::navigation_keys::MASK_CONTROL;

/// the cursor text state that lives in the loop.
pub(super) struct TextCursor {
    pub(super) indentation: bool,
    pub(super) programming_profile: bool,
    /// How a capital letter read alone is marked.
    pub(super) capitals: StyleUppercase,
    /// Which movement answers which key.
    moves: CursorMoves,
    /// The paragraph that the cursor has just come to.
    arrival: TextArrival,
    /// The place that is asked once more if the application does not give its text.
    insistence: Insistence,
    /// The last place of the cursor, to start reading there. Nothing until the focus says one.
    pub cursor: Option<i32>,
    /// The object inside the focus where the cursor is.
    pub(super) inner: InnerSource,
    /// the request in flight is a say-all line.
    pub say_everything: bool,
    /// cause of the last movement, for its marks.
    pub cause: u32,
    /// the movement whose text is awaited: cause, granularity and offset.
    pub in_progress: Option<(u32, TextGranularity, i32)>,
    /// Whose text was asked for a movement. The cursor may go to another object meanwhile.
    asked: Option<ObjectAddress>,
    /// the text request, reused movement by movement.
    pub request: RequestText,
    /// the received text, cut at a character boundary if it does not fit.
    pub buffer: TextFixed<CAPACITY_TEXT>,
}

impl TextCursor {
    /// empty state, with the request and the buffer already reserved.
    pub(super) fn new() -> Self {
        Self {
            indentation: false,
            programming_profile: false,
            capitals: StyleUppercase::Nothing,
            moves: CursorMoves::default(),
            arrival: TextArrival::default(),
            insistence: Insistence::default(),
            cursor: None,
            inner: InnerSource::new(),
            say_everything: false,
            cause: 0,
            in_progress: None,
            asked: None,
            request: RequestText::default(),
            buffer: TextFixed::new(),
        }
    }

    // Forget the place in the previous focus.
    pub(super) fn change_focus(&mut self) {
        self.moves.cancel();
        self.moves.forget_keys();
        self.arrival.leave();
        self.insistence = Insistence::default();
        self.cursor = None;
        self.inner.forget();
    }
}

impl ReaderLoop {
    /// records an application key with the time taken by the input thread.
    pub(super) fn note_navigation(&mut self, symbol: u32, current_status: u32) {
        let Some(key_button) = self.desk.causes.last_key() else {
            return;
        };
        let cursor = &mut self.cursor_text;
        let key = (symbol, current_status);
        if !cursor
            .moves
            .press(key, key_button.arrival_ns, &cursor.arrival)
        {
            // Its line would come late and over the answer of this key.
            self.cancel_text_cursor();
        }
    }

    // Note that the application no longer repeats a key.
    pub(super) fn note_release(&mut self, symbol: u32) {
        let time_ns = self.desk.marker.now_ns();
        self.cursor_text.moves.release(symbol, time_ns);
    }

    /// The last `object:text-caret-moved` of the batch in the focus, with the object inside it that
    /// sent the event, if it was another one.
    fn take_cursor(&self) -> Option<(CursorMovement, Option<ObjectAddress>)> {
        let mut last_entry = None;
        let mirror = self.desk.live.service_ref().mirror();
        let focus = ReferenceObject {
            sender: self.desk.bus.as_str(),
            path: self.desk.path.as_str(),
        };
        for (event, hour) in self.events.told() {
            let Happening::Caret(displacement @ 0..) = event.what else {
                continue;
            };
            if !event_in_focus(mirror, focus, &event) {
                continue;
            }
            let object = event.source;
            let movement = CursorMovement {
                hour,
                arrival_ns: self.desk.marker.nanos_of(hour),
                displacement,
                is_system: event.is_system,
            };
            let inner = object.path != focus.path;
            last_entry = Some((
                movement,
                inner
                    .then(|| ObjectAddress::from_reference(object))
                    .flatten(),
            ));
        }
        last_entry
    }

    // Ask for the text of the place where the cursor stopped.
    fn request_place(&mut self, place: PlaceAsked) {
        let PlaceAsked {
            movement,
            navigation,
        } = place;
        self.cancel_text_cursor();
        let Some(source) = ObjectAddress::from_reference(self.text_source()) else {
            return;
        };
        // Avoid reading the character again while collapsing a selection.
        if !self.is_text_of_focus(source.as_reference())
            || self.changing_selection_in_focus()
            || (navigation.selection && self.request_selection_in_focus(movement.hour))
        {
            return;
        }
        let delivered_value = movement.arrival_ns;
        let cause = self.desk.causes.of_source(delivered_value);
        self.cursor_text.cause = cause;
        self.desk.marker.mark_number_in(
            StageText::KeyNavigation.number(),
            cause,
            navigation.arrival_ns,
        );
        self.desk
            .marker
            .mark_number_in(StageText::CursorReceived.number(), cause, delivered_value);
        let outcome = self.start_place(source.as_reference(), movement.displacement, navigation);
        self.cursor_text.insistence.note(place, Instant::now());
        if outcome.is_ok() {
            self.cursor_text.in_progress =
                Some((cause, navigation.granularity, movement.displacement));
            self.cursor_text.asked = Some(source);
        } else {
            self.counters.texts_failed += 1;
            self.cursor_text.insistence.ask_later(Instant::now());
        }
    }

    /// Leaves the question about a line whose window is not in front any more.
    pub(super) fn leave_text_of_left_window(&mut self) {
        if !self.cursor_text.say_everything && self.window_of_focus_disabled() {
            self.cancel_text_cursor();
        }
    }

    /// collects the text request without blocking; when it arrives, says it.
    pub(super) fn advance_text_cursor(&mut self) -> Result<(), LoopError> {
        let Some((cause, granularity, displacement)) = self.cursor_text.in_progress else {
            let turn = self.cursor_text.insistence.turn(Instant::now());
            return self.insist_on_place(turn);
        };
        if !self.asked_text_allowed() {
            if self.cursor_text.say_everything {
                self.cut_say_all();
            } else {
                self.refuse_asked_text();
            }
            return Ok(());
        }
        let service = self.desk.live.service();
        let current_status =
            service.advance_text(&mut self.cursor_text.request, &mut self.cursor_text.buffer);
        if !matches!(current_status, Ok(Reply::Pending))
            && let Some(place) = self.cursor_text.moves.take_next()
        {
            self.request_place(place);
            return Ok(());
        }
        match current_status {
            Ok(Reply::Pending) => Ok(()),
            Ok(Reply::Ready(())) => {
                self.cursor_text.in_progress = None;
                if self.cursor_text.say_everything {
                    self.cursor_text.say_everything = false;
                    return self.say_all_text_received(granularity);
                }
                let place = self.told_place(displacement);
                self.mark_and_say_text(cause, granularity, place)
            }
            Ok(Reply::Unavailable) | Err(_) => {
                self.cursor_text.in_progress = None;
                self.counters.texts_failed += 1;
                if self.cursor_text.say_everything {
                    self.cursor_text.say_everything = false;
                    self.say_all_failed(granularity);
                    return Ok(());
                }
                if !self.cursor_text.request.is_unanswered() {
                    return Ok(());
                }
                let turn = self.cursor_text.insistence.note_unanswered();
                self.insist_on_place(turn)
            }
        }
    }

    // Leave the text of an object that cannot be said. The next place is another text.
    fn refuse_asked_text(&mut self) {
        let next = self.cursor_text.moves.take_next();
        self.cancel_text_cursor();
        if let Some(place) = next {
            self.request_place(place);
        }
    }

    // Ask again for a place whose text did not come, or say that there is none.
    fn insist_on_place(&mut self, turn: InsistenceTurn) -> Result<(), LoopError> {
        match turn {
            InsistenceTurn::Nothing => Ok(()),
            InsistenceTurn::Again => {
                let before = std::mem::take(&mut self.cursor_text.insistence);
                if let Some(place) = before.place() {
                    self.request_place(place);
                    self.cursor_text.insistence.go_on(&before);
                }
                Ok(())
            }
            InsistenceTurn::GiveUp => {
                self.cursor_text.insistence = Insistence::default();
                self.say_command_notice(CommandNotice::Unavailable)
            }
        }
    }

    // Leave the arrows without an answer, also those whose movement has not come yet.
    pub(super) fn forget_navigation(&mut self) {
        self.cancel_text_cursor();
        self.cursor_text.moves.forget_keys();
    }

    /// cancels the request in flight, if there is one.
    pub(super) fn cancel_text_cursor(&mut self) {
        self.cursor_text.in_progress = None;
        self.cursor_text.moves.cancel();
        self.cursor_text.insistence = Insistence::default();
        self.cursor_text.say_everything = false;
        self.cancel_text_card();
        let service = self.desk.live.service();
        service.cancel_text(&mut self.cursor_text.request);
    }

    /// handles the batch's last cursor movement for the current focus.
    pub(super) fn handle_cursor_of_the_batch(&mut self) -> Result<(), LoopError> {
        self.invalidate_format_of_the_batch()?;
        self.handle_selection_of_the_batch();
        self.check_known_selection();
        if let Some((movement, source)) = self.take_cursor() {
            self.note_text_source(source.as_ref());
            self.cursor_text.cursor = Some(movement.displacement);
            self.cursor_text.moves.note(movement);
        }
        Ok(())
    }

    // Answer the movement once the lost data of the focus is known again.
    pub(super) fn handle_movement_pending(&mut self) {
        if !self.cursor_text.moves.is_waiting()
            || self.focus_is_being_asked()
            || !self.text_source_ready()
        {
            return;
        }
        let terminal = self.focused_terminal().is_some();
        let cursor = &mut self.cursor_text;
        let is_busy = cursor.in_progress.is_some() && !cursor.say_everything;
        if let Some(place) = cursor
            .moves
            .take_place(&mut cursor.arrival, terminal, is_busy)
        {
            self.request_place(place);
        }
    }

    /// Arms the phrase of the received text and speaks it, interrupting what came before.
    fn mark_and_say_text(
        &mut self,
        cause: u32,
        granularity: TextGranularity,
        displacement: i32,
    ) -> Result<(), LoopError> {
        self.desk
            .marker
            .mark_number(StageText::TextReceived.number(), cause);
        if !self.assemble_phrase_text(granularity, displacement) {
            return Ok(());
        }
        if self.cursor_text.arrival.take_context() {
            return self.add_text_to_context(cause, granularity, displacement);
        }
        self.voice.cut_off()?;
        self.say_asked_text(cause, granularity, displacement)
    }

    // Say the assembled text once the voice is cut. Without room for it, it waits.
    pub(super) fn say_asked_text(
        &mut self,
        cause: u32,
        granularity: TextGranularity,
        displacement: i32,
    ) -> Result<(), LoopError> {
        let mark = self.voice.mark_of_now();
        self.notice_text.assemble(cause);
        self.voice.assign_cause(cause);
        match self.voice.say(self.desk.phrase.as_str()) {
            Ok(()) => {
                // A new phrase drops the tone that waited, so its own one comes after it.
                let letter = self.cursor_text.buffer.as_str().chars().next();
                self.arm_capital_tone(letter.filter(|_| granularity == TextGranularity::Character));
                self.desk
                    .marker
                    .mark_number(StageText::OrderTOSpeech.number(), cause);
                self.journal.note(cause, self.desk.phrase.as_str());
                self.awaited.note_order(Instant::now());
                if granularity == TextGranularity::Line {
                    self.note_line_heard();
                }
                if self.cursor_text.inner.is_focus() {
                    self.request_format_to_the_navigate(displacement, cause);
                }
            }
            Err(SpeechRefusal::NoRoom) => {
                self.notice_text.disarm();
                self.counters.rejections_queue += 1;
                self.keep_refused_answer(cause, Some((granularity, displacement)), mark);
            }
            Err(SpeechRefusal::Unsayable) => {
                self.notice_text.disarm();
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
}
