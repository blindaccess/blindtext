//! the cursor text (f11.012): what is said when the cursor moves inside a text field.
//!
//! the granularity is decided by the last navigation key that the input thread drained: vertical
//! arrows, page up and down, and Ctrl+Home or Ctrl+End request the line; horizontal arrows, Home
//! and End request the character; Ctrl+horizontal arrow requests the word. without a key waiting
//! for its movement —the program moved the cursor— nothing is said.
//!
//! the text is requested without blocking with [`ServiceMirror::start_text`] and collected on
//! each pass. a single request in flight: the last movement wins and waits for the previous reply
//! to arrive. the text is copied into a fixed buffer and the phrase is assembled right there: the
//! path does not reserve memory.

mod inner_source;
mod insistence;
mod next_paragraph;
mod phrase;

pub(super) use inner_source::event_in_focus;
pub(super) use phrase::write_letter;

use std::error::Error;
use std::time::Instant;

use domain::{ObjectAddress, StyleUppercase, TextFixed, TextGranularity};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::service::{RequestText, StateText};
use infrastructure_speech::ErrorEngineSpeech;

use self::insistence::Insistence;
use self::next_paragraph::NextParagraph;
use super::ReaderLoop;
use crate::screen_reader::event_loop::CAPACITY_TEXT;
use crate::screen_reader::text_stages::StageText;
use application_layer::navigation_keys::{Navigation, NavigationKeys};
use inner_source::InnerSource;

/// keyboard-state mask that marks control on (`XKB_MOD_NAME_CTRL`).
pub(super) use application_layer::navigation_keys::MASK_CONTROL;

/// The place of a cursor that the application has not told.
const AT_CARET: i32 = -1;

#[derive(Clone, Copy)]
struct MovementCursor {
    hour: Instant,
    displacement: i32,
    operating_system: bool,
}

/// the cursor text state that lives in the loop.
pub(super) struct TextCursor {
    pub(super) indentation: bool,
    pub(super) programming_profile: bool,
    /// How a capital letter read alone is marked.
    pub(super) capitals: StyleUppercase,
    /// the navigation key that awaits its movements.
    navigation: NavigationKeys,
    next_paragraph: NextParagraph,
    movement_pending: Option<MovementCursor>,
    /// The last movement without a key, whose notice may be late.
    movement_alone: Option<MovementCursor>,
    /// The last movement that came while the application answers another.
    movement_next: Option<(MovementCursor, Navigation)>,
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
    /// The place that is asked once more if the application does not give its text.
    insistence: Insistence,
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
            navigation: NavigationKeys::default(),
            next_paragraph: NextParagraph::default(),
            movement_pending: None,
            movement_alone: None,
            movement_next: None,
            cursor: None,
            inner: InnerSource::new(),
            say_everything: false,
            cause: 0,
            in_progress: None,
            insistence: Insistence::default(),
            asked: None,
            request: RequestText::new(),
            buffer: TextFixed::new(),
        }
    }

    pub(super) fn change_focus(&mut self) {
        self.navigation.clear();
        self.next_paragraph.leave();
        self.movement_pending = None;
        self.movement_alone = None;
        self.cursor = None;
        self.insistence = Insistence::default();
        self.inner.forget();
    }
}

impl ReaderLoop {
    /// records an application key with the time taken by the input thread.
    pub(super) fn note_navigation(&mut self, symbol: u32, current_status: u32) {
        let Some(key_button) = self.origin_state.last_key() else {
            return;
        };
        let cursor = &mut self.spoken_text;
        let navigates = cursor
            .navigation
            .press(symbol, current_status, key_button.arrival_ns);
        if navigates {
            let alone = cursor.movement_alone.take();
            cursor.movement_pending = cursor.movement_pending.or(alone);
        } else if !self.brought_to_paragraph(key_button.arrival_ns) {
            // Its line would come late and over the answer of this key.
            self.cancel_text_cursor();
        }
    }

    // Note that the application no longer repeats a key.
    pub(super) fn note_release(&mut self, symbol: u32) {
        let time_ns = self.indicator.now_ns();
        self.spoken_text.navigation.release(symbol, time_ns);
    }

    /// The last `object:text-caret-moved` of the batch in the focus, with the object inside it that
    /// sent the event, if it was another one.
    fn take_cursor(&self) -> Option<(MovementCursor, Option<ObjectAddress>)> {
        let mut last_entry = None;
        let mirror = self.live.service_ref().mirror();
        let focus = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        for (input_event, _, hour) in self.verification_batch.displayable_with_time() {
            if input_event.class_kind != "Object"
                || input_event.value_type != "TextCaretMoved"
                || input_event.data1 < 0
            {
                continue;
            }
            if !event_in_focus(mirror, focus, &input_event) {
                continue;
            }
            let object = input_event.accessible_object;
            let movement = MovementCursor {
                hour,
                displacement: input_event.data1,
                operating_system: input_event.operating_system,
            };
            let inner = object.file_path != focus.file_path;
            last_entry = Some((
                movement,
                inner
                    .then(|| ObjectAddress::from_reference(object))
                    .flatten(),
            ));
        }
        last_entry
    }

    /// decides whether the cursor movement is spoken and requests the text without waiting.
    fn move_cursor(&mut self, movement: MovementCursor) {
        if movement.operating_system {
            return;
        }
        let delivered_value = self.indicator.nanos_of(movement.hour);
        let terminal = self.focused_terminal().is_some();
        let cursor = &mut self.spoken_text;
        let navigation = cursor
            .navigation
            .take(delivered_value, movement.displacement, terminal);
        let Some(navigation) = cursor
            .next_paragraph
            .take_arrival(navigation, delivered_value)
        else {
            cursor.movement_alone = Some(movement);
            return;
        };
        // The application answers in order, so asking again would only delay the last place.
        if cursor.in_progress.is_some() && !cursor.say_everything {
            cursor.movement_next = Some((movement, navigation));
            return;
        }
        self.request_place(movement, navigation);
    }

    // Ask for the text of the place where the cursor stopped.
    fn request_place(&mut self, movement: MovementCursor, navigation: Navigation) {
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
        let delivered_value = self.indicator.nanos_of(movement.hour);
        let cause = self.origin_state.of_source(delivered_value);
        self.spoken_text.cause = cause;
        self.indicator.mark_number_in(
            StageText::KeyNavigation.number(),
            cause,
            navigation.arrival_ns,
        );
        self.indicator
            .mark_number_in(StageText::CursorReceived.number(), cause, delivered_value);
        let outcome = self.start_place(source.as_reference(), movement.displacement, navigation);
        self.spoken_text.insistence.note(movement, navigation);
        if outcome.is_ok() {
            self.spoken_text.in_progress =
                Some((cause, navigation.granularity, movement.displacement));
            self.spoken_text.asked = Some(source);
        } else {
            self.counters.texts_failed += 1;
            self.spoken_text.insistence.ask_later();
        }
    }

    /// collects the text request without blocking; when it arrives, says it.
    pub(super) fn advance_text_cursor(&mut self) -> Result<(), Box<dyn Error>> {
        let Some((cause, granularity, displacement)) = self.spoken_text.in_progress else {
            return self.insist_on_place();
        };
        if !self.asked_text_allowed() {
            if self.spoken_text.say_everything {
                self.cut_say_all();
            } else {
                self.refuse_asked_text();
            }
            return Ok(());
        }
        let service = self.live.service();
        let current_status =
            service.advance_text(&mut self.spoken_text.request, &mut self.spoken_text.buffer);
        if !matches!(current_status, Ok(StateText::InProgress))
            && let Some((movement, navigation)) = self.spoken_text.movement_next.take()
        {
            self.request_place(movement, navigation);
            return Ok(());
        }
        match current_status {
            Ok(StateText::InProgress) => Ok(()),
            Ok(StateText::Completed) => {
                self.spoken_text.in_progress = None;
                if self.spoken_text.say_everything {
                    self.spoken_text.say_everything = false;
                    return self.say_all_text_received(granularity);
                }
                let place = self.told_place(displacement);
                self.mark_and_say_text(cause, granularity, place)
            }
            Ok(StateText::Unsuccessful) | Err(_) => {
                self.spoken_text.in_progress = None;
                self.counters.texts_failed += 1;
                if self.spoken_text.say_everything {
                    self.spoken_text.say_everything = false;
                    self.say_all_failed(granularity);
                    return Ok(());
                }
                self.insist_without_answer()
            }
        }
    }

    // Leave the text of an object that cannot be said. The next place is another text.
    fn refuse_asked_text(&mut self) {
        let next = self.spoken_text.movement_next.take();
        self.cancel_text_cursor();
        if let Some((movement, navigation)) = next {
            self.request_place(movement, navigation);
        }
    }

    // Leave the arrows without an answer, also those whose movement has not come yet.
    pub(super) fn forget_navigation(&mut self) {
        self.cancel_text_cursor();
        self.spoken_text.navigation.clear();
        self.spoken_text.movement_alone = None;
    }

    /// cancels the request in flight, if there is one.
    pub(super) fn cancel_text_cursor(&mut self) {
        self.spoken_text.in_progress = None;
        self.spoken_text.insistence = Insistence::default();
        self.spoken_text.say_everything = false;
        self.spoken_text.movement_pending = None;
        self.spoken_text.movement_next = None;
        self.cancel_text_card();
        let service = self.live.service();
        service.cancel_text(&mut self.spoken_text.request);
    }

    /// handles the batch's last cursor movement for the current focus.
    pub(super) fn handle_cursor_of_the_batch(&mut self) -> Result<(), Box<dyn Error>> {
        self.invalidate_format_of_the_batch()?;
        self.handle_selection_of_the_batch();
        self.check_known_selection();
        if let Some((movement, source)) = self.take_cursor() {
            self.note_text_source(source.as_ref());
            self.spoken_text.cursor = Some(movement.displacement);
            self.spoken_text.movement_pending = Some(movement);
        }
        Ok(())
    }

    // Answer the movement once the lost data of the focus is known again.
    pub(super) fn handle_movement_pending(&mut self) {
        let waiting = self.spoken_text.movement_pending.is_some();
        if !waiting || self.focus_is_being_asked() || !self.text_source_ready() {
            return;
        }
        if let Some(movement) = self.spoken_text.movement_pending.take() {
            self.move_cursor(movement);
        }
    }

    /// Arms the phrase of the received text and speaks it, interrupting what came before.
    fn mark_and_say_text(
        &mut self,
        cause: u32,
        granularity: TextGranularity,
        displacement: i32,
    ) -> Result<(), Box<dyn Error>> {
        self.indicator
            .mark_number(StageText::TextReceived.number(), cause);
        if !self.assemble_phrase_text(granularity, displacement) {
            return Ok(());
        }
        if self.spoken_text.next_paragraph.take_context() {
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
    ) -> Result<(), Box<dyn Error>> {
        let mark = self.voice.mark_of_now();
        self.notice_text.assemble(cause);
        self.voice.assign_cause(cause);
        match self.voice.say(self.phrase.as_str()) {
            Ok(()) => {
                // A new phrase drops the tone that waited, so its own one comes after it.
                let letter = self.spoken_text.buffer.as_str().chars().next();
                self.arm_capital_tone(letter.filter(|_| granularity == TextGranularity::Character));
                self.indicator
                    .mark_number(StageText::OrderTOSpeech.number(), cause);
                self.journal.note(cause, self.phrase.as_str());
                self.awaited.note_order(Instant::now());
                if granularity == TextGranularity::Line {
                    self.note_line_heard();
                }
                if self.spoken_text.inner.is_focus() {
                    self.request_format_to_the_navigate(displacement, cause);
                }
            }
            Err(ErrorEngineSpeech::QueueFull) => {
                self.notice_text.disarm();
                self.counters.rejections_queue += 1;
                self.keep_refused_answer(cause, Some((granularity, displacement)), mark);
            }
            Err(ErrorEngineSpeech::TextLong | ErrorEngineSpeech::TextWithNul) => {
                self.notice_text.disarm();
                self.counters.declined_items += 1;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
}
