//! The cursor that goes to another paragraph.
//!
//! Writer gives an object of its own to each paragraph, also to the ones in the cells of a table, and
//! the focus goes there with the cursor. For the user it is one text, so the answer is the text of
//! the new place and not the role of the object.

use crate::LoopError;
use std::time::Instant;

use accessible_mirror::ViewObject;
use application_layer::{
    cursor_moves::{AT_CARET, CursorMovement, KeptKeys, PlaceAsked},
    navigation_keys::Navigation,
    queries::{AskedText, QueryRefusal, TextQueries},
};
use domain::{ObjectId, ReferenceObject, Role, State, TextGranularity};
use messages::speak_focus::FocusParts;

use super::super::batch::Said;
use super::ReaderLoop;

// A paragraph or a title of a text that can be written.
fn is_paragraph(view: &ViewObject<'_>) -> bool {
    matches!(view.role, Role::Paragraph | Role::Title) && view.states.includes(State::Editable)
}

impl ReaderLoop {
    // Tell whether the focus is a paragraph, or nothing if the mirror does not know it yet.
    fn focus_is_paragraph(&self) -> Option<bool> {
        let mirror = self.desk.live.service_ref().mirror();
        let id = mirror.id_of(self.desk.bus.as_str(), self.desk.path.as_str())?;
        mirror.accessible_object(id).map(|view| is_paragraph(&view))
    }

    // Before a focus that is or may be a paragraph, keep the keys that wait for the cursor.
    pub(in super::super) fn leave_paragraph(
        &mut self,
        window: Option<ObjectId>,
    ) -> Option<KeptKeys> {
        let is_paragraph = self.focus_is_paragraph();
        let now_ns = self.desk.marker.now_ns();
        let cursor = &mut self.cursor_text;
        cursor
            .arrival
            .keep_keys(&mut cursor.moves, (is_paragraph, window), now_ns)
    }

    // The focus is in the paragraph, whose first place will be read. Without keys it is not one.
    pub(in super::super) fn enter_paragraph(&mut self, keys: Option<KeptKeys>) {
        if let Some(keys) = keys {
            let is_silent = self.desk.phrase.is_empty();
            let cursor = &mut self.cursor_text;
            cursor
                .arrival
                .enter(&mut cursor.moves, keys, is_silent, Instant::now());
        }
    }

    // The object of the focus is known by now. Tell whether its text is read without its role.
    fn meet_paragraph(&mut self) -> bool {
        let is_paragraph = self.focus_is_paragraph() == Some(true);
        let window = self.pane_of_focus().filter(|_| is_paragraph);
        let now_ns = self.desk.marker.now_ns();
        let cursor = &mut self.cursor_text;
        cursor.arrival.meet(
            &mut cursor.moves,
            (is_paragraph, window),
            (Instant::now(), now_ns),
        )
    }

    // The object of a focus is known now. The text of a paragraph takes the place of its role.
    pub(in super::super) fn said_of_met_focus(&mut self, said: Said) -> Said {
        if !self.meet_paragraph() {
            return said;
        }
        self.remember_deferred_focus();
        let hides_states = true;
        Said {
            parts: FocusParts {
                hides_states,
                ..FocusParts::BOTH
            },
            annotated: true,
        }
    }

    // Read the place where the application says that its cursor is, when it did not say it by itself.
    pub(in super::super) fn look_for_cursor(&mut self) {
        let here = self.cursor_of_now();
        let cursor = &mut self.cursor_text;
        cursor.arrival.look_for(&mut cursor.moves, here);
    }

    // The place of the cursor, wherever the application says that it is.
    fn cursor_of_now(&self) -> CursorMovement {
        let hour = Instant::now();
        CursorMovement {
            hour,
            arrival_ns: self.desk.marker.nanos_of(hour),
            displacement: AT_CARET,
            is_system: false,
        }
    }

    // Say the line of the cursor after «where am I». The role of a paragraph tells nothing of it.
    pub(in super::super) fn add_line_of_paragraph(&mut self) {
        if self.focus_is_paragraph() != Some(true) {
            return;
        }
        let movement = self.cursor_of_now();
        let navigation = Navigation {
            arrival_ns: movement.arrival_ns,
            granularity: TextGranularity::Line,
            selection: false,
        };
        self.request_place(PlaceAsked {
            movement,
            navigation,
        });
        self.cursor_text.arrival.follow_answer();
    }

    // A new key leaves the line of «where am I» without being said, but not its own movement.
    pub(in super::super) fn leave_line_of_answer(&mut self) {
        let cursor = &mut self.cursor_text;
        if cursor.arrival.leave_answer(&cursor.moves) {
            self.cancel_text_cursor();
        }
    }

    // Ask for the text of a place, or of the cursor if nobody told its place.
    pub(super) fn start_place(
        &mut self,
        source: ReferenceObject<'_>,
        displacement: i32,
        navigation: Navigation,
    ) -> Result<(), QueryRefusal> {
        let request = &mut self.cursor_text.request;
        let (service, granularity) = (self.desk.live.service(), navigation.granularity);
        if displacement == AT_CARET {
            return service.start_text_at_caret(request, source, granularity);
        }
        let (bus, file_path) = (source.sender, source.path);
        service.start_text(request, bus, file_path, displacement, granularity)
    }

    // The place of the received text. The application may have had to tell it first.
    pub(super) fn told_place(&mut self, asked: i32) -> i32 {
        let place = self.cursor_text.request.known_offset().unwrap_or(asked);
        self.cursor_text.cursor.get_or_insert(place);
        place
    }

    // Say the text of the place after what was said of the way to it, such as the table it is in.
    pub(in super::super) fn add_text_to_context(
        &mut self,
        cause: u32,
        granularity: TextGranularity,
        displacement: i32,
    ) -> Result<(), LoopError> {
        let mark = self.voice.mark_of_now();
        if !self.enqueue_change_focus()? {
            self.counters.rejections_queue += 1;
            self.keep_refused_answer(cause, Some((granularity, displacement)), mark);
            self.keep_after_context();
            return Ok(());
        }
        // its context was said before, so the tone goes after the letter as in any other place
        let letter = self.cursor_text.buffer.as_str().chars().next();
        self.arm_capital_tone(letter.filter(|_| granularity == TextGranularity::Character));
        if granularity == TextGranularity::Line {
            self.note_line_heard();
        }
        Ok(())
    }
}
