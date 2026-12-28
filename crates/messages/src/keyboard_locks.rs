//! Announces the states of Caps Lock, Num Lock and Scroll Lock.

use std::fmt::{self, Write};

use domain::{KeyboardLockState, KeyboardLocks, LockKey};

use crate::language::SessionLanguage;

/// Said as soon as a key changes its lock.
#[must_use]
pub const fn lock_changed(key: LockKey, on: bool, language: SessionLanguage) -> &'static str {
    match (key, on) {
        (LockKey::Caps, true) => language.text("Bloq Mayús activado.", "Caps Lock on."),
        (LockKey::Caps, false) => language.text("Bloq Mayús desactivado.", "Caps Lock off."),
        (LockKey::Num, true) => language.text("Bloq Num activado.", "Num Lock on."),
        (LockKey::Num, false) => language.text("Bloq Num desactivado.", "Num Lock off."),
    }
}

/// Writes the name and state of each lock.
///
/// # Errors
/// The destination did not accept the text.
pub fn write_keyboard_locks(
    destination: &mut impl Write,
    locks: KeyboardLocks,
    language: SessionLanguage,
) -> fmt::Result {
    let names = [
        language.text("Bloq Mayús", "Caps Lock"),
        language.text("Bloq Num", "Num Lock"),
        language.text("Bloq Despl", "Scroll Lock"),
    ];
    let states = [locks.caps_lock, locks.num_lock, locks.scroll_lock];
    for (index, (name, state)) in names.into_iter().zip(states).enumerate() {
        if index != 0 {
            destination.write_str(". ")?;
        }
        write!(destination, "{name} {}", state_text(state, language))?;
    }
    destination.write_char('.')
}

// Translates a result without asserting that an unknown state is off.
fn state_text(state: KeyboardLockState, language: SessionLanguage) -> &'static str {
    match state {
        KeyboardLockState::Off => language.text("desactivado", "off"),
        KeyboardLockState::On => language.text("activado", "on"),
        KeyboardLockState::Conflicting => {
            language.text("difiere entre teclados", "differs across keyboards")
        }
        KeyboardLockState::Unknown => language.text("sin estado disponible", "state unavailable"),
    }
}
