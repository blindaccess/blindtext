//! Says what a key erased, cut or pasted, once the application tells it.

mod copied;

use crate::LoopError;
use accessible_mirror::navigation_target::in_password;
use application_layer::{
    known_objects::text_field::{allows_echo, current_object},
    queries::EventBatch,
    text_edits::{EditKey, EditedPiece},
};
use domain::{
    AccessibleEvent, ChangeText, EchoMode, EditionConfirmed, KeyEvent, ReferenceObject, Role,
};
use messages::revision_edit::{EditedText, write_edition};

use super::{
    ReaderLoop,
    confirmed_echo::change_of,
    text_cursor::{MASK_CONTROL, event_in_focus},
};

const BACKSPACE: u32 = 0xFF08;
const SUPPRESS_ACTION: u32 = 0xFFFF;
const SUPPRESS_NUMERIC: u32 = 0xFF9F;

impl ReaderLoop {
    pub(super) fn register_key_of_edition(&mut self, symbol: u32, current_status: u32) {
        if self.writing.mode == EchoMode::No {
            return;
        }
        let Some(revision_edit) = edition_of_key(symbol, current_status) else {
            return;
        };
        // a terminal says by itself what is pasted
        let is_erasure = revision_edit == EditionConfirmed::Erasure;
        if !self.focus_allows_edition() || (!is_erasure && self.focused_terminal().is_some()) {
            return;
        }
        let selection = &self.announcement.selection;
        let had_selection = selection.memory.is_known(self.focus_current());
        if let Some(key_button) = self.desk.causes.claim_key_of_edition() {
            self.writing.edits.save_key(EditKey {
                edition: revision_edit,
                cause: key_button.cause,
                arrival_ns: key_button.arrival_ns,
                had_selection,
            });
        }
    }

    // Tell the operations that wait for their change that a letter comes after them.
    pub(super) fn note_typed_letter(&mut self, key: KeyEvent) {
        let letter = key.character().filter(|letter| !letter.is_control());
        if let Some(letter) = letter
            && key.current_status & MASK_CONTROL == 0
            && let Some(key) = self.desk.causes.last_key()
        {
            self.writing.edits.note_typing(letter, key.arrival_ns);
        }
    }

    // Check the focused role before copying any insertion or deletion text.
    pub(super) fn save_edition_of_the_batch(&mut self) {
        let mirror = self.desk.live.service_ref().mirror();
        let focus = ReferenceObject {
            sender: self.desk.bus.as_str(),
            path: self.desk.path.as_str(),
        };
        let mut changes = self
            .events
            .told()
            .filter(|(event, _)| {
                event.change_by_user().is_some() && event_in_focus(mirror, focus, event)
            })
            .peekable();
        if changes.peek().is_none() || !self.focus_allows_edition() {
            return;
        }
        let is_qt = || {
            self.desk
                .live
                .service_ref()
                .label_of(self.desk.bus.as_str())
                .is_some_and(|accessible_label| accessible_label.is_qt())
        };
        let in_terminal = self.focused_terminal().is_some();
        let writers = &mut self.cursor_text.inner;
        for (event, hour) in changes {
            if in_terminal && !is_erased_by_key(&event) {
                continue;
            }
            let hour = self.desk.marker.nanos_of(hour);
            if let Some(piece) = EditedPiece::read(&change_of(&event), hour, is_qt)
                && let Some(author) = writers.author(mirror, focus, event.source)
            {
                self.writing.edits.save_piece(author, piece);
            }
        }
    }

    pub(super) fn say_edition_confirmed(&mut self) -> Result<(), LoopError> {
        if !self.writing.edits.may_meet() || !self.settle_writers() {
            return Ok(());
        }
        if !self.focus_allows_edition() {
            self.writing.edits.clear();
            return Ok(());
        }
        let currently = self.desk.marker.now_ns();
        // what came together goes one after the other
        let mut follows = false;
        while let Some((key, piece)) = self.writing.edits.take_next(currently) {
            // the object may have become a password while another one was asked for its card
            if self.may_hide(&piece.source) {
                continue;
            }
            self.discard_selection_text();
            self.desk.phrase.clear();
            let text = EditedText {
                content: piece.words.as_str(),
                shortened: piece.words.trimmed(),
            };
            let language = self.desk.language;
            write_edition(&mut self.desk.phrase, key.edition, text, language)?;
            self.say_or_keep_echo(key.cause, follows, Some(&piece.source))?;
            follows = true;
        }
        Ok(())
    }

    // What was written in a window that is not in front any more has nobody to hear it.
    fn focus_allows_edition(&self) -> bool {
        if self.window_of_focus_disabled() {
            return false;
        }
        let service = self.desk.live.service_ref();
        current_object(
            service.mirror(),
            self.desk.bus.as_str(),
            self.desk.path.as_str(),
        )
        .is_some_and(|object| {
            (allows_echo(object) || object.role == Role::Terminal)
                && !in_password(service.mirror(), object.id)
        })
    }
}

// Tell whether a terminal took away a piece of a line, and not a screen of its output.
fn is_erased_by_key(event: &AccessibleEvent<'_>) -> bool {
    event.change_by_user() == Some(ChangeText::Deletion)
        && event
            .text()
            .is_some_and(|text| !text.is_empty() && !text.contains('\n'))
}

fn edition_of_key(symbol: u32, current_status: u32) -> Option<EditionConfirmed> {
    let control = current_status & MASK_CONTROL != 0;
    match (symbol, control) {
        (BACKSPACE | SUPPRESS_ACTION | SUPPRESS_NUMERIC, _) => Some(EditionConfirmed::Erasure),
        (0x78 | 0x58, true) => Some(EditionConfirmed::Cutoff),
        (0x76 | 0x56, true) => Some(EditionConfirmed::Stuck),
        _ => None,
    }
}
