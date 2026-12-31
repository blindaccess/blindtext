//! What a keyboard owes to the applications: what came while it was being taken, or after a loss.

use ffi_linux::{DeviceInput, EventInputRaw};

use super::attempt::FirstKeys;
use super::held::{KeyChange, Meaning, changes_to_pay};
use super::output::Output;
use super::{Captured, ErrorKeyboardSet, KeyboardSet, deliver};

impl KeyboardSet {
    /// Gives what came to the last keyboard while it was being taken. A key that the applications saw
    /// go down is down from the beginning, and goes up where it really did, so a chord stays a chord.
    pub(super) fn deliver_first<E: From<ErrorKeyboardSet>>(
        &mut self,
        first: FirstKeys,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        let position = self.captured.len().saturating_sub(1);
        for code in first.owed {
            let change = self.captured[position].held.hold(code, first.time);
            if self.is_held_elsewhere(position, Meaning::Change(change)) {
                continue;
            }
            self.captured[position].owed.push(code);
            self.output.send(code, true)?;
            decide(change)?;
        }
        self.apply(position, &first.events, decide)
    }

    /// Gives the applications a turn of a wheel, or the key that nobody takes.
    pub(super) fn pass<E: From<ErrorKeyboardSet>>(
        &mut self,
        position: usize,
        meaning: Meaning,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        match meaning {
            Meaning::Change(change) => {
                let owed = &mut self.captured[position].owed;
                deliver_or_pay(&mut self.output, owed, change, decide)
            }
            Meaning::Turn { wheel, amount } => Ok(self.output.turn(wheel, amount)?),
            Meaning::Lost | Meaning::Nothing => Ok(()),
        }
    }

    /// Asks again the keyboards that could not tell which keys are down. Nobody may touch them, and
    /// a key that went up would repeat for ever.
    pub(super) fn settle_unsure<E: From<ErrorKeyboardSet>>(
        &mut self,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        let indexes: Vec<_> = self
            .captured
            .iter()
            .filter(|keyboard| keyboard.is_unsure)
            .map(|keyboard| keyboard.index)
            .collect();
        for index in indexes {
            // one of them may have changed the others, so each one is found again
            let mut keyboards = self.captured.iter();
            if let Some(position) = keyboards.position(|keyboard| keyboard.index == index) {
                self.recover(position, &[], decide)?;
            }
        }
        Ok(())
    }

    /// Gives the applications what came while a keyboard was tried and could not be kept. The reader
    /// does not have it, so it hears of nothing.
    pub(super) fn pay_back(&mut self, first: &FirstKeys) -> Result<(), ErrorKeyboardSet> {
        for meaning in changes_to_pay(&first.owed, &first.events) {
            self.give(meaning)?;
        }
        Ok(())
    }

    /// Gives the applications a key or a turn that the reader does not hear of. A key stays down while a
    /// keyboard holds it.
    pub(super) fn give(&mut self, meaning: Meaning) -> Result<(), ErrorKeyboardSet> {
        match meaning {
            Meaning::Change(change) => {
                let is_held = |keyboard: &Captured| keyboard.held.has(change.code);
                if self.captured.iter().any(is_held) {
                    return Ok(());
                }
                self.output.send(change.code, change.pressed)
            }
            Meaning::Turn { wheel, amount } => self.output.turn(wheel, amount),
            Meaning::Lost | Meaning::Nothing => Ok(()),
        }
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
                && let Err(error) = self.pass(position, Meaning::Change(change), decide)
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

/// Gives a key to who takes it. The release of one that the applications saw go down is always theirs.
pub(super) fn deliver_or_pay<E: From<ErrorKeyboardSet>>(
    output: &mut Output,
    owed: &mut Vec<u16>,
    change: KeyChange,
    decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
) -> Result<(), E> {
    let place = owed.iter().position(|code| *code == change.code);
    let Some(place) = place.filter(|_| !change.pressed) else {
        return deliver(output, change, decide);
    };
    owed.swap_remove(place);
    output.send(change.code, false)?;
    decide(change).map(|_| ())
}

/// Asks for the keys that are down through another opening of the keyboard: the question would
/// take from the captured one the keys that wait to be read.
fn keys_down(index: u32) -> Option<ffi_linux::StateKeysInput> {
    let device = DeviceInput::open_resource(index).ok()?;
    device.synchronize_state_keys().ok()
}
