//! Borrowed and explicit table of keyboard associations per reader mode.
//!
//! Contains no defaults nor consults the XKB map. The exact mask is compared, and also without the
//! locks that do not change the key. Resolving a press reserves no memory.

use domain::{OperatingMode, ReaderCommand};
use thiserror::Error;

use crate::modifiers::EventWithModifiers;

// Caps Lock and Num Lock in the state of every XKB keymap in use.
pub(crate) const CAPS_LOCK: u32 = 0x2;
pub(crate) const NUM_LOCK: u32 = 0x10;

/// Maximum associations validated when preparing the table.
pub const MAXIMUM_ASSOCIATIONS_SHORTCUTS: usize = 256;

/// Complete binding supplied by the caller's configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AssociationShortcut {
    pub operation_mode: OperatingMode,
    pub symbol: u32,
    pub modifiers_virtual: u32,
    pub state_xkb: u32,
    pub reader_command: ReaderCommand,
}

/// Failures validating declared associations.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum ErrorTableShortcuts {
    #[error("teclado.atajos.capacidad: {quantity}, máximo {greatest}")]
    Capacity { quantity: usize, greatest: usize },
    #[error("teclado.atajos.sin_simbolo")]
    WithoutSymbol { item_index: usize },
    #[error("teclado.atajos.duplicado")]
    DuplicateItem { item_index: usize },
}

/// Immutable borrowed table; the caller keeps the associations alive.
#[derive(Clone, Copy, Debug)]
pub struct TableShortcuts<'a> {
    associations: &'a [AssociationShortcut],
}

impl<'a> TableShortcuts<'a> {
    /// Validates capacity, present symbols and duplicate keys before publishing the table.
    ///
    /// A duplicate requires the same mode, symbol, virtual mask and XKB state. The association of
    /// one same key in different modes is valid, and each mode is resolved separately.
    ///
    /// # Errors
    /// Returns capacity exceeded, a missing symbol, or the position of a duplicate association.
    pub fn new_instance(
        associations: &'a [AssociationShortcut],
    ) -> Result<Self, ErrorTableShortcuts> {
        if associations.len() > MAXIMUM_ASSOCIATIONS_SHORTCUTS {
            return Err(ErrorTableShortcuts::Capacity {
                quantity: associations.len(),
                greatest: MAXIMUM_ASSOCIATIONS_SHORTCUTS,
            });
        }
        for (item_index, association) in associations.iter().enumerate() {
            if association.symbol == 0 {
                return Err(ErrorTableShortcuts::WithoutSymbol { item_index });
            }
            if associations[..item_index]
                .iter()
                .any(|previous| previous.keycode() == association.keycode())
            {
                return Err(ErrorTableShortcuts::DuplicateItem { item_index });
            }
        }
        Ok(Self { associations })
    }

    /// Resolves a press by its mode, symbol and masks. A lock does not hide it, except Caps Lock
    /// for a letter that is pressed alone.
    #[must_use]
    pub fn resolve_value(
        &self,
        operation_mode: OperatingMode,
        input_event: EventWithModifiers,
    ) -> Option<ReaderCommand> {
        if input_event.input_event.released_resource {
            return None;
        }
        let modifiers = input_event.modifiers_virtual;
        let symbol = input_event.input_event.symbol;
        let state = input_event.input_event.current_status;
        self.find((operation_mode, symbol, modifiers, state))
            .or_else(|| {
                let (symbol, state) = if modifiers == 0 {
                    without_idle_locks(symbol, state)?
                } else {
                    without_locks(symbol, state)?
                };
                self.find((operation_mode, symbol, modifiers, state))
            })
    }

    // Look for the only association with this key.
    fn find(&self, keycode: (OperatingMode, u32, u32, u32)) -> Option<ReaderCommand> {
        self.associations
            .iter()
            .find(|association| association.keycode() == keycode)
            .map(|association| association.reader_command)
    }
}

// Undo Caps Lock and Num Lock, or return nothing when neither is on.
fn without_locks(symbol: u32, state: u32) -> Option<(u32, u32)> {
    let letter = char::from_u32(symbol).filter(|_| symbol <= 0xFF && state & CAPS_LOCK != 0);
    let symbol = match letter {
        Some(letter) if letter.is_uppercase() => first(letter.to_lowercase()),
        Some(letter) if letter.is_lowercase() => first(letter.to_uppercase()),
        _ => None,
    }
    .unwrap_or(symbol);
    (state & (CAPS_LOCK | NUM_LOCK) != 0).then_some((symbol, state & !(CAPS_LOCK | NUM_LOCK)))
}

// Undo the locks that do not change a key pressed alone: Caps Lock does change a letter.
fn without_idle_locks(symbol: u32, state: u32) -> Option<(u32, u32)> {
    let idle = idle_locks(symbol);
    (state & idle != 0).then_some((symbol, state & !idle))
}

/// Locks that leave this key with the same meaning.
pub(crate) fn idle_locks(symbol: u32) -> u32 {
    let letter = symbol <= 0xFF && char::from_u32(symbol).is_some_and(char::is_alphabetic);
    if letter {
        NUM_LOCK
    } else {
        CAPS_LOCK | NUM_LOCK
    }
}

fn first(mut letters: impl Iterator<Item = char>) -> Option<u32> {
    letters.next().map(u32::from)
}

impl AssociationShortcut {
    fn keycode(&self) -> (OperatingMode, u32, u32, u32) {
        (
            self.operation_mode,
            self.symbol,
            self.modifiers_virtual,
            self.state_xkb,
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use crate::keyboard::EventKeyboard;

    fn association(
        operation_mode: OperatingMode,
        symbol: u32,
        virtual_devices: u32,
        xkb: u32,
        reader_command: ReaderCommand,
    ) -> AssociationShortcut {
        AssociationShortcut {
            operation_mode,
            symbol,
            modifiers_virtual: virtual_devices,
            state_xkb: xkb,
            reader_command,
        }
    }

    fn input_event(
        released_resource: bool,
        symbol: u32,
        virtual_devices: u32,
        xkb: u32,
    ) -> EventWithModifiers {
        EventWithModifiers {
            input_event: EventKeyboard {
                released_resource,
                current_status: xkb,
                symbol,
                unichar: 0,
                source_code: 30,
            },
            modifiers_virtual: virtual_devices,
        }
    }

    #[test]
    fn resolves_by_mode_and_press_without_interpreting_release() {
        let associations = [
            association(
                OperatingMode::Focus,
                97,
                1,
                0x20,
                ReaderCommand::GoToTheCharacterNext,
            ),
            association(
                OperatingMode::Navigation,
                97,
                1,
                0x20,
                ReaderCommand::GoTOTheWordNext,
            ),
        ];
        let table = TableShortcuts::new_instance(&associations).unwrap();
        let press = input_event(false, 97, 1, 0x20);
        assert_eq!(
            table.resolve_value(OperatingMode::Focus, press),
            Some(ReaderCommand::GoToTheCharacterNext)
        );
        assert_eq!(
            table.resolve_value(OperatingMode::Navigation, press),
            Some(ReaderCommand::GoTOTheWordNext)
        );
        assert_eq!(table.resolve_value(OperatingMode::Sleeping, press), None);
        assert_eq!(
            table.resolve_value(OperatingMode::Focus, input_event(true, 97, 1, 0x20)),
            None
        );
    }

    #[test]
    fn requires_exact_match_of_virtual_and_xkb_masks() {
        let associations = [association(
            OperatingMode::Focus,
            97,
            2,
            0xA4,
            ReaderCommand::GoToTheCharacterNext,
        )];
        let table = TableShortcuts::new_instance(&associations).unwrap();
        assert_eq!(
            table.resolve_value(OperatingMode::Focus, input_event(false, 97, 2, 0xA4)),
            Some(ReaderCommand::GoToTheCharacterNext)
        );
        assert_eq!(
            table.resolve_value(OperatingMode::Focus, input_event(false, 97, 0, 0xA4)),
            None
        );
        assert_eq!(
            table.resolve_value(OperatingMode::Focus, input_event(false, 97, 2, 0xA0)),
            None
        );
        assert_eq!(
            table.resolve_value(OperatingMode::Focus, input_event(false, 98, 2, 0xA4)),
            None
        );
    }

    #[test]
    fn locks_do_not_hide_a_chord_but_do_change_a_plain_key() {
        let table = |modifiers| {
            [association(
                OperatingMode::Focus,
                0x74,
                modifiers,
                0,
                ReaderCommand::GoTOTheWordNext,
            )]
        };
        let chord = table(1);
        let chord = TableShortcuts::new_instance(&chord).unwrap();
        for (symbol, state) in [(0x74, 0x10), (0x54, 0x2), (0x54, 0x12)] {
            let event = input_event(false, symbol, 1, state);
            assert_eq!(
                chord.resolve_value(OperatingMode::Focus, event),
                Some(ReaderCommand::GoTOTheWordNext)
            );
        }
        // With Shift the same key is another command.
        let shifted = input_event(false, 0x74, 1, 0x3);
        assert_eq!(chord.resolve_value(OperatingMode::Focus, shifted), None);
        let plain = table(0);
        let plain = TableShortcuts::new_instance(&plain).unwrap();
        let event = input_event(false, 0x54, 0, 0x2);
        assert_eq!(plain.resolve_value(OperatingMode::Focus, event), None);
    }

    #[test]
    fn rejects_duplicate_keys_within_mode_but_allows_other_modes() {
        let keycode = association(
            OperatingMode::Focus,
            97,
            1,
            0,
            ReaderCommand::GoToTheCharacterNext,
        );
        assert_eq!(
            TableShortcuts::new_instance(&[
                keycode,
                association(
                    OperatingMode::Focus,
                    97,
                    1,
                    0,
                    ReaderCommand::GoTOTheWordNext,
                ),
            ])
            .unwrap_err(),
            ErrorTableShortcuts::DuplicateItem { item_index: 1 }
        );
        assert!(
            TableShortcuts::new_instance(&[
                keycode,
                association(
                    OperatingMode::Navigation,
                    97,
                    1,
                    0,
                    ReaderCommand::GoTOTheWordNext,
                ),
            ])
            .is_ok()
        );
    }

    #[test]
    fn limits_associations_before_publishing_table() {
        let associations: [AssociationShortcut; MAXIMUM_ASSOCIATIONS_SHORTCUTS + 1] =
            std::array::from_fn(|item_index| {
                association(
                    OperatingMode::Focus,
                    u32::try_from(item_index + 1).unwrap(),
                    0,
                    0,
                    ReaderCommand::GoToTheCharacterNext,
                )
            });
        assert_eq!(
            TableShortcuts::new_instance(&associations).unwrap_err(),
            ErrorTableShortcuts::Capacity {
                quantity: MAXIMUM_ASSOCIATIONS_SHORTCUTS + 1,
                greatest: MAXIMUM_ASSOCIATIONS_SHORTCUTS,
            }
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod limits {
    use super::*;
    use crate::keyboard::EventKeyboard;

    #[test]
    fn empty_input_does_not_resolve_and_missing_symbol_is_rejected() {
        let input_event = EventWithModifiers {
            input_event: EventKeyboard {
                released_resource: false,
                current_status: 0,
                symbol: 0,
                unichar: 0,
                source_code: 0,
            },
            modifiers_virtual: 0,
        };
        assert_eq!(
            TableShortcuts::new_instance(&[])
                .unwrap()
                .resolve_value(OperatingMode::Focus, input_event),
            None
        );
        let associations = [AssociationShortcut {
            operation_mode: OperatingMode::Focus,
            symbol: 0,
            modifiers_virtual: 0,
            state_xkb: 0,
            reader_command: ReaderCommand::GoToTheCharacterNext,
        }];
        assert_eq!(
            TableShortcuts::new_instance(&associations).unwrap_err(),
            ErrorTableShortcuts::WithoutSymbol { item_index: 0 }
        );
    }

    #[test]
    fn exact_capacity_resolves_last_row() {
        let associations: [AssociationShortcut; MAXIMUM_ASSOCIATIONS_SHORTCUTS] =
            std::array::from_fn(|item_index| AssociationShortcut {
                operation_mode: OperatingMode::Focus,
                symbol: u32::try_from(item_index + 1).unwrap(),
                modifiers_virtual: 0,
                state_xkb: 0,
                reader_command: ReaderCommand::GoToTheCharacterNext,
            });
        let table = TableShortcuts::new_instance(&associations).unwrap();
        let input_event = EventWithModifiers {
            input_event: EventKeyboard {
                released_resource: false,
                current_status: 0,
                symbol: 256,
                unichar: 0,
                source_code: 0,
            },
            modifiers_virtual: 0,
        };
        assert_eq!(
            table.resolve_value(OperatingMode::Focus, input_event),
            Some(ReaderCommand::GoToTheCharacterNext)
        );
    }
}
