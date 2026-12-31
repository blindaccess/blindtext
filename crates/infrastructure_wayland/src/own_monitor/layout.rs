//! Translates physical keys with the layout that the compositor uses.

use ffi_xkbcommon::{CodeXkb, ErrorXkb, MapXkb, MasksLockXkb, StateModifiersXkb, StateXkb};

// AT clients expect Num Lock in Mod2, whatever the layout says.
const CAPS_LOCK: u32 = 0x2;
const NUM_LOCK: u32 = 0x10;
const REAL_MODIFIERS: u32 = 0xFF;
/// The symbols of the keys that lock.
const CAPS_LOCK_KEY: u32 = 0xFFE5;
const NUM_LOCK_KEY: u32 = 0xFF7F;

/// Locks that are on before the first key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InitialLocks {
    pub caps_lock: bool,
    pub num_lock: bool,
}

/// Symbol, character and modifiers of a key before it moves the state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Translated {
    pub(super) symbol: u32,
    pub(super) character: u32,
    pub(super) state: u32,
}

/// A key that is down, and the locks that there were before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pressed {
    code: u16,
    before: InitialLocks,
}

/// The layout in force and the keys that moved it.
pub(super) struct Layout {
    text: Vec<u8>,
    state: StateXkb,
    masks: MasksLockXkb,
    pressed: Vec<Pressed>,
    /// A group that this layout does not have. It may be of the next one, which comes later.
    awaited_group: Option<u32>,
}

impl Layout {
    /// Prepares a layout with the given locks, in its first group.
    pub(super) fn new(text: Vec<u8>, locks: InitialLocks) -> Result<Self, ErrorXkb> {
        Self::with_group(text, locks, 0)
    }

    fn with_group(text: Vec<u8>, locks: InitialLocks, group: u32) -> Result<Self, ErrorXkb> {
        let map = MapXkb::from_text(&text)?;
        let masks = map.masks_lock()?;
        let mask = |active, bit: Option<std::num::NonZeroU32>| match bit {
            Some(bit) if active => bit.get(),
            _ => 0,
        };
        let state = map.create_state(StateModifiersXkb {
            blocked_values: mask(locks.caps_lock, masks.capital_letters)
                | mask(locks.num_lock, masks.numeric),
            object_group: group,
            ..StateModifiersXkb::default()
        })?;
        Ok(Self {
            text,
            state,
            masks,
            pressed: Vec::with_capacity(32),
            awaited_group: None,
        })
    }

    /// Changes the layout and keeps the locks and the keys that are down.
    pub(super) fn replace(&mut self, text: Vec<u8>) -> Result<(), ErrorXkb> {
        if text == self.text {
            return Ok(());
        }
        let locks = self.locks_before_held();
        // the new layout may have fewer groups
        let group = self.state.effective_group();
        let next = self
            .awaited_group
            .into_iter()
            .chain([group])
            .find_map(|group| Self::with_group(text.clone(), locks, group).ok());
        let next = next.map_or_else(|| Self::new(text, locks), Ok)?;
        self.go_on_with(next);
        Ok(())
    }

    /// Uses the group that the display server has, which another program may have chosen.
    pub(super) fn follow_group(&mut self, group: u32) -> Result<(), ErrorXkb> {
        self.awaited_group = Some(group);
        if group != self.state.effective_group() {
            let next = Self::with_group(self.text.clone(), self.locks_before_held(), group)?;
            self.go_on_with(next);
        }
        self.awaited_group = None;
        Ok(())
    }

    // Take another state with the keys that are down.
    fn go_on_with(&mut self, mut next: Self) {
        for held in &self.pressed {
            next.apply(held.code, true);
        }
        *self = next;
    }

    // The locks without the lock keys that are down, because another state presses them again.
    fn locks_before_held(&self) -> InitialLocks {
        let mut locks = self.locks();
        for held in &self.pressed {
            match self.translate(held.code).symbol {
                CAPS_LOCK_KEY => locks.caps_lock = held.before.caps_lock,
                NUM_LOCK_KEY => locks.num_lock = held.before.num_lock,
                _ => {}
            }
        }
        locks
    }

    /// Reads a key without moving the state; an undefined key has no symbol.
    pub(super) fn translate(&self, code: u16) -> Translated {
        let state = self.normalized(self.state.effective_modifiers());
        let translation = CodeXkb::from_evdev(code).and_then(|code| self.state.translate(code));
        translation.map_or(
            Translated {
                state,
                ..Translated::default()
            },
            |found| Translated {
                symbol: found.symbols().first().copied().unwrap_or(0),
                character: found.character().map_or(0, u32::from),
                state,
            },
        )
    }

    /// Moves the state with one balanced press or release.
    pub(super) fn apply(&mut self, code: u16, pressed: bool) {
        let position = self.pressed.iter().position(|held| held.code == code);
        match (position, pressed) {
            (None, true) => {
                let before = self.locks();
                self.pressed.push(Pressed { code, before });
            }
            (Some(index), false) => {
                self.pressed.remove(index);
            }
            _ => return,
        }
        if let Ok(code) = CodeXkb::from_evdev(code) {
            self.state.move_key(code, pressed);
        }
    }

    /// The locks in force, by meaning and not by bit.
    pub(super) fn locks(&self) -> InitialLocks {
        let locked = self.state.locked_modifiers();
        let active =
            |mask: Option<std::num::NonZeroU32>| mask.is_some_and(|mask| locked & mask.get() != 0);
        InitialLocks {
            caps_lock: active(self.masks.capital_letters),
            num_lock: active(self.masks.numeric),
        }
    }

    /// Gives both locks the bits that the protocol's clients expect. Another modifier that has one of those
    /// bits goes above the real ones, so nobody takes it for a lock.
    fn normalized(&self, state: u32) -> u32 {
        let state = state & REAL_MODIFIERS;
        let moved = [
            (self.masks.capital_letters, CAPS_LOCK),
            (self.masks.numeric, NUM_LOCK),
        ];
        let own = moved
            .iter()
            .filter_map(|(mask, _)| *mask)
            .fold(0, |all, mask| all | mask.get());
        let others = state & !own;
        let displaced = others & (CAPS_LOCK | NUM_LOCK);
        moved
            .iter()
            .filter(|(mask, _)| mask.is_some_and(|mask| state & mask.get() != 0))
            .fold(others & !displaced | displaced << 8, |all, (_, bit)| {
                all | bit
            })
    }
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    // Two groups, with Num Lock in Mod3 instead of the usual Mod2.
    const LAYOUT: &[u8] = include_bytes!("../../../ffi_xkbcommon/tests/datos/distribucion.xkb");
    const WITHOUT_NUM_LOCK: &[u8] =
        include_bytes!("../../../ffi_xkbcommon/tests/datos/sin_numlock.xkb");
    const LETTER_A: u16 = 30;
    const KEYPAD_ONE: u16 = 79;

    #[test]
    fn num_lock_uses_mod2_even_if_the_layout_uses_mod3() {
        let locks = InitialLocks {
            caps_lock: false,
            num_lock: true,
        };
        let layout = Layout::new(LAYOUT.to_vec(), locks).unwrap();
        let key = layout.translate(KEYPAD_ONE);
        assert_eq!((key.symbol, key.state), (0xFFB1, NUM_LOCK));
        assert_eq!(layout.locks(), locks);
    }

    // Mod2 is free in this layout, and a key that has it is not Num Lock.
    #[test]
    fn another_modifier_in_mod2_is_not_num_lock() {
        let layout = Layout::new(LAYOUT.to_vec(), InitialLocks::default()).unwrap();
        let (num_lock, other) = (0x20, 0x10);
        let states = [0, num_lock, other, num_lock | other].map(|state| layout.normalized(state));
        assert_eq!(states[..2], [0, NUM_LOCK]);
        assert_eq!(states[2] & NUM_LOCK, 0);
        assert!(states[2] != 0 && states[3] == states[2] | NUM_LOCK);
    }

    #[test]
    fn caps_lock_survives_a_change_of_layout() {
        let locks = InitialLocks {
            caps_lock: true,
            num_lock: true,
        };
        let mut layout = Layout::new(LAYOUT.to_vec(), locks).unwrap();
        assert_eq!(layout.translate(LETTER_A).symbol, u32::from('A'));
        layout.replace(WITHOUT_NUM_LOCK.to_vec()).unwrap();
        // The new layout has no Num Lock, so only Caps Lock remains.
        assert_eq!(layout.translate(LETTER_A).state, CAPS_LOCK);
        assert!(layout.locks().caps_lock && !layout.locks().num_lock);
    }

    // The desktop may already be in its second group, and change it without another layout.
    #[test]
    fn the_group_of_the_desktop_is_followed() {
        let mut layout = Layout::new(LAYOUT.to_vec(), InitialLocks::default()).unwrap();
        for (group, letter) in [(1, 'q'), (0, 'a'), (1, 'q')] {
            layout.follow_group(group).unwrap();
            assert_eq!(layout.translate(LETTER_A).symbol, u32::from(letter));
        }
        // a group that does not exist changes nothing, and another layout keeps the group it can
        assert!(layout.follow_group(7).is_err());
        assert_eq!(layout.translate(LETTER_A).symbol, u32::from('q'));
        layout.replace(WITHOUT_NUM_LOCK.to_vec()).unwrap();
        assert_ne!(layout.translate(LETTER_A).symbol, 0);
    }

    // The desktop may tell the group of a new layout before the reader has that layout.
    #[test]
    fn a_group_that_comes_before_its_layout_is_not_lost() {
        let mut layout = Layout::new(WITHOUT_NUM_LOCK.to_vec(), InitialLocks::default()).unwrap();
        assert!(layout.follow_group(1).is_err());
        layout.replace(LAYOUT.to_vec()).unwrap();
        assert_eq!(layout.translate(LETTER_A).symbol, u32::from('q'));
        // it is used once
        layout.follow_group(0).unwrap();
        layout.replace(WITHOUT_NUM_LOCK.to_vec()).unwrap();
        layout.replace(LAYOUT.to_vec()).unwrap();
        assert_eq!(layout.translate(LETTER_A).symbol, u32::from('a'));
    }

    #[test]
    fn a_broken_layout_keeps_the_previous_one() {
        let mut layout = Layout::new(LAYOUT.to_vec(), InitialLocks::default()).unwrap();
        assert!(layout.replace(b"not a layout".to_vec()).is_err());
        assert_eq!(layout.translate(LETTER_A).symbol, u32::from('a'));
    }

    #[test]
    fn an_undefined_key_has_no_symbol_and_repeats_do_not_move_the_state() {
        let mut layout = Layout::new(LAYOUT.to_vec(), InitialLocks::default()).unwrap();
        assert_eq!(layout.translate(700).symbol, 0);
        layout.apply(LETTER_A, true);
        layout.apply(LETTER_A, true);
        layout.apply(LETTER_A, false);
        assert_eq!(layout.pressed, []);
    }

    // A lock key that is down while the layout changes locks once, and unlocks once.
    #[test]
    fn a_held_lock_key_is_not_pressed_twice() {
        const NUM_LOCK_CODE: u16 = 69;
        let other = String::from_utf8(LAYOUT.to_vec()).unwrap();
        let other = other.replace("Primera", "Otra").into_bytes();
        let mut layout = Layout::new(LAYOUT.to_vec(), InitialLocks::default()).unwrap();
        let layouts = [other.clone(), LAYOUT.to_vec(), other, LAYOUT.to_vec()];
        for (text, is_on) in layouts.into_iter().zip([true, false, true, false]) {
            layout.apply(NUM_LOCK_CODE, true);
            layout.replace(text).unwrap();
            layout.apply(NUM_LOCK_CODE, false);
            assert_eq!(layout.locks().num_lock, is_on);
            assert_eq!(layout.pressed, []);
        }
    }
}
