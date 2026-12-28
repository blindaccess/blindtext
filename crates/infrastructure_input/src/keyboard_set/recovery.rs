//! What a keyboard owes to the applications: what came while it was being taken, or after a loss.

use ffi_linux::{DeviceInput, EventInputRaw};

use super::attempt::FirstKeys;
use super::held::{KeyChange, Meaning};
use super::{ErrorKeyboardSet, KeyboardSet, deliver};

impl KeyboardSet {
    /// Gives what came to the last keyboard while it was being taken. A press that the applications
    /// had is paid with a whole tap, so the key does not stay down for them.
    pub(super) fn deliver_first<E: From<ErrorKeyboardSet>>(
        &mut self,
        first: &FirstKeys,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        for code in &first.owed {
            self.output.send(*code, true)?;
            self.output.send(*code, false)?;
        }
        let position = self.captured.len().saturating_sub(1);
        self.apply(position, &first.events, decide)
    }

    /// Goes on after a loss: releases the keys that went up in it, and then follows the events that
    /// came later. The keyboard only tells how it is now, so everything that waits is read first.
    pub(super) fn recover<E: From<ErrorKeyboardSet>>(
        &mut self,
        position: usize,
        later: &[EventInputRaw],
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        let mut later = later.to_vec();
        let keyboard = &mut self.captured[position];
        let down = keys_down(keyboard.index);
        keyboard.input.read_the_rest(&mut later);
        // without an answer nothing is released, and the next event asks again
        keyboard.is_unsure = down.is_none();
        let is_down = |code| down.as_ref().is_none_or(|keys| keys.is_pressed(code));
        for change in keyboard.held.release_absent(is_down, &later) {
            if !self.is_held_elsewhere(position, Meaning::Change(change))
                && let Err(error) = deliver(&mut self.output, change, decide)
            {
                self.give_back(position, &later);
                return Err(error);
            }
        }
        self.apply(position, &later, decide)
    }

    /// Gives the applications the rest of what was read when the reader can no longer take keys.
    pub(super) fn give_back(&mut self, position: usize, unread: &[EventInputRaw]) {
        for event in unread {
            let meaning = self.captured[position].held.apply(*event);
            if let Meaning::Change(change) = meaning
                && !change.repeated
            {
                let _ = self.output.send(change.code, change.pressed);
            }
        }
    }
}

/// Asks for the keys that are down through another opening of the keyboard: the question would
/// take from the captured one the keys that wait to be read.
fn keys_down(index: u32) -> Option<ffi_linux::StateKeysInput> {
    let device = DeviceInput::open_resource(index).ok()?;
    device.synchronize_state_keys().ok()
}
