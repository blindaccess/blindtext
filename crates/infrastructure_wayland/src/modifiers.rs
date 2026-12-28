//! Tracking of virtual modifiers from keyboard events.
//!
//! Virtual masks in a separate space: never mixed with the original xkb state. The consumer must
//! restart on loss of events, disconnection or session change. It does not implement capture,
//! double tap, toggle or device identification.

use crate::keyboard::EventKeyboard;
use thiserror::Error;

const MAXIMUM_ASSIGNMENTS: usize = 32;
const MAXIMUM_PRESSURES: usize = 32;
/// Words with one bit for each code, up to 1023: above every code of a keyboard.
const PLAIN_WORDS: usize = 16;
const MASK_MODIFIER_READER: u32 = 1;
const INSERT_DESKTOP: u32 = 0xFF63;
const INSERT_NUMERIC: u32 = 0xFF9E;
const LOCK_UPPERCASE: u32 = 0xFFE5;

/// Assigns a keysym to a virtual mask of a single bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssignmentModifier {
    pub symbol: u32,
    pub mask: u32,
}

/// Original event together with the virtual modifier mask after the event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventWithModifiers {
    pub input_event: EventKeyboard,
    pub modifiers_virtual: u32,
}

/// Profile explicitly chosen by the caller; does not detect the layout or query XKB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileKeyboard {
    Desktop,
    Laptop,
    /// Insert and Caps Lock together, under the same virtual bit (decision 0064).
    BothMasculine,
    Unknown,
}

/// Errors when configuring or tracking virtual modifier keys.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ErrorModifiersVirtual {
    #[error("teclado.virtual.capacidad_asignaciones")]
    CapacityAssignments { quantity: usize, greatest: usize },
    #[error("teclado.virtual.simbolo_cero")]
    SymbolZero,
    #[error("teclado.virtual.simbolo_duplicado")]
    SymbolDuplicate { symbol: u32 },
    #[error("teclado.virtual.mascara_invalida")]
    MaskInvalidates { symbol: u32, mask: u32 },
    #[error("teclado.virtual.codigo_ausente")]
    CodeAbsent,
    #[error("teclado.virtual.capacidad_presiones")]
    CapacityPressures { greatest: usize },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct PressureVirtual {
    source_code: u16,
    mask: u32,
    occupied: bool,
}

/// Keeps the virtual key masks that are pressed.
#[derive(Debug)]
pub struct ModifiersVirtual {
    assignments: [AssignmentModifier; MAXIMUM_ASSIGNMENTS],
    amount_assignments: usize,
    presses: [PressureVirtual; MAXIMUM_PRESSURES],
    /// The ordinary keys that are down, one bit for each code.
    plain: [u64; PLAIN_WORDS],
    current_items: u32,
}

/// Fixed configuration of the reader modifier and its press follower.
///
/// Its symbols can be delivered directly to the monitor to capture press and release; the virtual
/// state delegates to `ModificadoresVirtuales`, which keeps the release by code.
#[derive(Debug)]
pub struct PreparationModifiersReader {
    virtual_devices: ModifiersVirtual,
    symbols: [u32; MAXIMUM_ASSIGNMENTS],
    amount_symbols: usize,
}

impl PreparationModifiersReader {
    /// keysyms that the caller must install as captures, without allocating memory.
    #[must_use]
    pub fn symbols_captured(&self) -> &[u32] {
        &self.symbols[..self.amount_symbols]
    }

    /// Processes the event without allowing the profile's assignments to be replaced.
    ///
    /// # Errors
    /// Propagates the tracking errors of [`ModificadoresVirtuales::procesar`].
    pub fn execute_processing(
        &mut self,
        input_event: EventKeyboard,
    ) -> Result<EventWithModifiers, ErrorModifiersVirtual> {
        self.virtual_devices.execute_processing(input_event)
    }

    /// Current virtual mask after the events processed.
    #[must_use]
    pub const fn current_items(&self) -> u32 {
        self.virtual_devices.current_items()
    }

    /// Resets the presses without changing the profile or the configured symbols.
    pub fn restart_service(&mut self) {
        self.virtual_devices.restart_service();
    }
}

/// The symbols the profile puts under the reader bit, and how many there are. `Desconocido` adds
/// none by inference; the numeric Insert is added only if requested.
const fn symbols_base(
    user_profile: ProfileKeyboard,
    include_insert_numeric: bool,
) -> ([u32; 3], usize) {
    let mut symbols = [0; 3];
    let mut quantity = 0;
    match user_profile {
        ProfileKeyboard::Desktop => {
            symbols[0] = INSERT_DESKTOP;
            quantity = 1;
        }
        ProfileKeyboard::Laptop => {
            symbols[0] = LOCK_UPPERCASE;
            quantity = 1;
        }
        ProfileKeyboard::BothMasculine => {
            symbols[0] = LOCK_UPPERCASE;
            symbols[1] = INSERT_DESKTOP;
            quantity = 2;
        }
        ProfileKeyboard::Unknown => {}
    }
    if include_insert_numeric {
        symbols[quantity] = INSERT_NUMERIC;
        quantity += 1;
    }
    (symbols, quantity)
}

/// Prepares desktop Insert or laptop `CapsLock`, and explicitly selected aliases.
///
/// Numeric Insert, if enabled, shares the same reader virtual bit. Additional assignments are
/// appended without changing their masks and must pass the validation of the existing `nuevo`.
/// `Desconocido` does not add a base symbol. The keypad is added if requested explicitly, and
/// additional assignments are kept. It does not resolve keysyms according to any session's map.
///
/// # Errors
/// Returns the validation errors of `ModificadoresVirtuales::nuevo` (including capacity).
pub fn prepare_modifiers_reader(
    user_profile: ProfileKeyboard,
    include_insert_numeric: bool,
    extra_items: &[AssignmentModifier],
) -> Result<PreparationModifiersReader, ErrorModifiersVirtual> {
    let mut assignments = [AssignmentModifier { symbol: 0, mask: 0 }; MAXIMUM_ASSIGNMENTS];
    let (base, quantity) = symbols_base(user_profile, include_insert_numeric);
    for (destination, symbol) in assignments.iter_mut().zip(&base[..quantity]) {
        *destination = AssignmentModifier {
            symbol: *symbol,
            mask: MASK_MODIFIER_READER,
        };
    }
    let amount_total = quantity.saturating_add(extra_items.len());
    if amount_total > MAXIMUM_ASSIGNMENTS {
        return Err(ErrorModifiersVirtual::CapacityAssignments {
            quantity: amount_total,
            greatest: MAXIMUM_ASSIGNMENTS,
        });
    }
    assignments[quantity..amount_total].copy_from_slice(extra_items);
    let virtual_devices = ModifiersVirtual::new_item(&assignments[..amount_total])?;
    let mut symbols = [0; MAXIMUM_ASSIGNMENTS];
    for (destination, assignment) in symbols.iter_mut().zip(&assignments[..amount_total]) {
        *destination = assignment.symbol;
    }
    Ok(PreparationModifiersReader {
        virtual_devices,
        symbols,
        amount_symbols: amount_total,
    })
}

impl Default for ModifiersVirtual {
    fn default() -> Self {
        Self {
            assignments: [AssignmentModifier { symbol: 0, mask: 0 }; MAXIMUM_ASSIGNMENTS],
            amount_assignments: 0,
            presses: [PressureVirtual::default(); MAXIMUM_PRESSURES],
            plain: [0; PLAIN_WORDS],
            current_items: 0,
        }
    }
}

impl ModifiersVirtual {
    /// Validates and copies the assignments without allocating memory.
    ///
    /// Several keys may share a mask; each configured symbol must be unique.
    ///
    /// # Errors
    /// Fails if there are more than 32 assignments, null or repeated symbols, or masks that are not
    /// distinct non-zero powers of two.
    pub fn new_item(assignments: &[AssignmentModifier]) -> Result<Self, ErrorModifiersVirtual> {
        if assignments.len() > MAXIMUM_ASSIGNMENTS {
            return Err(ErrorModifiersVirtual::CapacityAssignments {
                quantity: assignments.len(),
                greatest: MAXIMUM_ASSIGNMENTS,
            });
        }
        for (item_index, assignment) in assignments.iter().enumerate() {
            if assignment.symbol == 0 {
                return Err(ErrorModifiersVirtual::SymbolZero);
            }
            if assignment.mask == 0 || !assignment.mask.is_power_of_two() {
                return Err(ErrorModifiersVirtual::MaskInvalidates {
                    symbol: assignment.symbol,
                    mask: assignment.mask,
                });
            }
            if assignments[..item_index]
                .iter()
                .any(|previous| previous.symbol == assignment.symbol)
            {
                return Err(ErrorModifiersVirtual::SymbolDuplicate {
                    symbol: assignment.symbol,
                });
            }
        }

        let mut outcome = Self {
            amount_assignments: assignments.len(),
            ..Self::default()
        };
        outcome.assignments[..assignments.len()].copy_from_slice(assignments);
        Ok(outcome)
    }

    /// Applies a press or release and returns the original event with the current mask.
    ///
    /// Keys are paired by the physical code captured at the first press. Repeating a held code does
    /// not change its assignment; releasing that code removes it, even if the keysym changes.
    ///
    /// # Errors
    /// Fails if a configured key has no code, or if there is no room for another press.
    pub fn execute_processing(
        &mut self,
        input_event: EventKeyboard,
    ) -> Result<EventWithModifiers, ErrorModifiersVirtual> {
        if input_event.released_resource {
            let configured_item = self.assignment(input_event.symbol).is_some();
            if input_event.source_code == 0 && configured_item {
                return Err(ErrorModifiersVirtual::CodeAbsent);
            }
            if input_event.source_code != 0
                && let Some(item_index) = self.index_pressure(input_event.source_code)
            {
                self.presses[item_index] = PressureVirtual::default();
                self.reconstruct();
            }
            self.forget_plain(input_event.source_code);
        } else {
            if self.index_pressure(input_event.source_code).is_some()
                || self.is_plain(input_event.source_code)
            {
                return Ok(self.event_current(input_event));
            }
            if let Some(assignment) = self.assignment(input_event.symbol) {
                if input_event.source_code == 0 {
                    return Err(ErrorModifiersVirtual::CodeAbsent);
                }
                let Some(pressure) = self.presses.iter_mut().find(|pressure| !pressure.occupied)
                else {
                    return Err(ErrorModifiersVirtual::CapacityPressures {
                        greatest: MAXIMUM_PRESSURES,
                    });
                };
                *pressure = PressureVirtual {
                    source_code: input_event.source_code,
                    mask: assignment.mask,
                    occupied: true,
                };
                self.reconstruct();
            } else {
                self.note_plain(input_event.source_code);
            }
        }
        Ok(self.event_current(input_event))
    }

    /// Discards the active presses and keeps the configuration.
    pub fn restart_service(&mut self) {
        self.presses.fill(PressureVirtual::default());
        self.plain.fill(0);
        self.current_items = 0;
    }

    /// Current combination of the held virtual masks.
    #[must_use]
    pub const fn current_items(&self) -> u32 {
        self.current_items
    }

    // Tell whether a held key was pressed as an ordinary one: it stays so until its release.
    fn is_plain(&self, source_code: u16) -> bool {
        let (word, bit) = place_of(source_code);
        self.plain.get(word).is_some_and(|keys| keys & bit != 0)
    }

    // Remember an ordinary key until its release, however many are down.
    fn note_plain(&mut self, source_code: u16) {
        let (word, bit) = place_of(source_code);
        if source_code != 0
            && let Some(keys) = self.plain.get_mut(word)
        {
            *keys |= bit;
        }
    }

    fn forget_plain(&mut self, source_code: u16) {
        let (word, bit) = place_of(source_code);
        if let Some(keys) = self.plain.get_mut(word) {
            *keys &= !bit;
        }
    }

    fn assignment(&self, symbol: u32) -> Option<AssignmentModifier> {
        self.assignments[..self.amount_assignments]
            .iter()
            .find(|assignment| assignment.symbol == symbol)
            .copied()
    }

    fn index_pressure(&self, source_code: u16) -> Option<usize> {
        self.presses
            .iter()
            .position(|pressure| pressure.occupied && pressure.source_code == source_code)
    }

    fn reconstruct(&mut self) {
        self.current_items = self
            .presses
            .iter()
            .filter(|pressure| pressure.occupied)
            .fold(0, |mask, pressure| mask | pressure.mask);
    }

    fn event_current(&self, input_event: EventKeyboard) -> EventWithModifiers {
        EventWithModifiers {
            input_event,
            modifiers_virtual: self.current_items,
        }
    }
}

// The word and the bit of a code among the ordinary keys.
fn place_of(source_code: u16) -> (usize, u64) {
    (usize::from(source_code / 64), 1 << (source_code % 64))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    fn assignment(symbol: u32, mask: u32) -> AssignmentModifier {
        AssignmentModifier { symbol, mask }
    }

    fn input_event(
        released_resource: bool,
        symbol: u32,
        source_code: u16,
        current_status: u32,
        unichar: u32,
    ) -> EventKeyboard {
        EventKeyboard {
            released_resource,
            current_status,
            symbol,
            unichar,
            source_code,
        }
    }

    #[test]
    fn both_profile_maps_caps_lock_and_insert_to_the_same_bit() {
        let mut preparation =
            prepare_modifiers_reader(ProfileKeyboard::BothMasculine, false, &[]).unwrap();
        assert_eq!(
            preparation.symbols_captured(),
            &[LOCK_UPPERCASE, INSERT_DESKTOP]
        );
        for (symbol, source_code) in [(LOCK_UPPERCASE, 20), (INSERT_DESKTOP, 21)] {
            let cramped = preparation
                .execute_processing(input_event(false, symbol, source_code, 0, 0))
                .unwrap();
            assert_eq!(cramped.modifiers_virtual, 1);
            let released_control = preparation
                .execute_processing(input_event(true, symbol, source_code, 0, 0))
                .unwrap();
            assert_eq!(released_control.modifiers_virtual, 0);
        }
    }

    #[test]
    fn desktop_profile_shares_insert_bit_with_numeric_alias_and_releases_by_keycode() {
        let mut preparation =
            prepare_modifiers_reader(ProfileKeyboard::Desktop, true, &[]).unwrap();
        assert_eq!(
            preparation.symbols_captured(),
            &[INSERT_DESKTOP, INSERT_NUMERIC]
        );
        assert_eq!(
            preparation
                .execute_processing(input_event(false, INSERT_DESKTOP, 10, 0, 0))
                .unwrap()
                .modifiers_virtual,
            1
        );
        assert_eq!(
            preparation
                .execute_processing(input_event(false, INSERT_NUMERIC, 11, 0, 0))
                .unwrap()
                .modifiers_virtual,
            1
        );
        assert_eq!(
            preparation
                .execute_processing(input_event(true, 0xDEAD, 10, 0, 0))
                .unwrap()
                .modifiers_virtual,
            1
        );
        assert_eq!(
            preparation
                .execute_processing(input_event(true, 0xDEAD, 11, 0, 0))
                .unwrap()
                .modifiers_virtual,
            0
        );
        assert_eq!(
            preparation
                .execute_processing(input_event(false, INSERT_DESKTOP, 12, 0, 0))
                .unwrap()
                .modifiers_virtual,
            1
        );
        assert_eq!(
            preparation
                .execute_processing(input_event(true, INSERT_DESKTOP, 12, 0, 0))
                .unwrap()
                .modifiers_virtual,
            0
        );
        assert_eq!(
            preparation
                .execute_processing(input_event(false, INSERT_DESKTOP, 14, 0, 0))
                .unwrap()
                .modifiers_virtual,
            1
        );
        assert_eq!(preparation.current_items(), 1);
        preparation.restart_service();
        assert_eq!(preparation.current_items(), 0);
        assert_eq!(
            preparation.symbols_captured(),
            &[INSERT_DESKTOP, INSERT_NUMERIC]
        );
        assert_eq!(
            preparation
                .execute_processing(input_event(false, INSERT_NUMERIC, 15, 0, 0))
                .unwrap()
                .modifiers_virtual,
            1
        );
        assert_eq!(
            preparation
                .execute_processing(input_event(true, INSERT_NUMERIC, 15, 0, 0))
                .unwrap()
                .modifiers_virtual,
            0
        );
        assert_eq!(
            preparation
                .execute_processing(input_event(false, INSERT_DESKTOP, 13, 0, 0))
                .unwrap()
                .modifiers_virtual,
            1
        );
        assert_eq!(
            preparation
                .execute_processing(input_event(true, INSERT_DESKTOP, 13, 0, 0))
                .unwrap()
                .modifiers_virtual,
            0
        );
    }

    #[test]
    fn laptop_profile_additions_are_explicit_and_unknowns_stay_unknown() {
        let extra_items = [assignment(0x1008_FF01, 2)];
        let mut laptop =
            prepare_modifiers_reader(ProfileKeyboard::Laptop, false, &extra_items).unwrap();
        assert_eq!(laptop.symbols_captured(), &[LOCK_UPPERCASE, 0x1008_FF01]);
        assert_eq!(
            laptop
                .execute_processing(input_event(false, LOCK_UPPERCASE, 20, 0, 0))
                .unwrap()
                .modifiers_virtual,
            1
        );
        assert_eq!(
            laptop
                .execute_processing(input_event(false, 0xDEAD, 21, 0, 0))
                .unwrap()
                .modifiers_virtual,
            1
        );

        let mut unknown = prepare_modifiers_reader(ProfileKeyboard::Unknown, false, &[]).unwrap();
        assert_eq!(unknown.symbols_captured(), []);
        assert_eq!(
            unknown
                .execute_processing(input_event(false, INSERT_DESKTOP, 30, 0, 0))
                .unwrap()
                .modifiers_virtual,
            0
        );
        assert_eq!(
            unknown
                .execute_processing(input_event(false, LOCK_UPPERCASE, 31, 0, 0))
                .unwrap()
                .modifiers_virtual,
            0
        );
        let mut alias_explicit =
            prepare_modifiers_reader(ProfileKeyboard::Unknown, true, &[]).unwrap();
        assert_eq!(alias_explicit.symbols_captured(), &[INSERT_NUMERIC]);
        assert_eq!(
            alias_explicit
                .execute_processing(input_event(false, INSERT_DESKTOP, 32, 0, 0))
                .unwrap()
                .modifiers_virtual,
            0
        );
        assert_eq!(
            alias_explicit
                .execute_processing(input_event(false, INSERT_NUMERIC, 33, 0, 0))
                .unwrap()
                .modifiers_virtual,
            1
        );
        assert_eq!(
            alias_explicit
                .execute_processing(input_event(true, INSERT_NUMERIC, 33, 0, 0))
                .unwrap()
                .modifiers_virtual,
            0
        );
    }

    #[test]
    fn profile_additions_use_existing_validation() {
        assert_eq!(
            prepare_modifiers_reader(ProfileKeyboard::Desktop, false, &[assignment(0, 4)])
                .unwrap_err(),
            ErrorModifiersVirtual::SymbolZero
        );
        let extra_items: [AssignmentModifier; MAXIMUM_ASSIGNMENTS - 1] =
            std::array::from_fn(|item_index| {
                assignment(100 + u32::try_from(item_index).unwrap(), 2)
            });
        assert_eq!(
            prepare_modifiers_reader(ProfileKeyboard::Desktop, true, &extra_items).unwrap_err(),
            ErrorModifiersVirtual::CapacityAssignments {
                quantity: MAXIMUM_ASSIGNMENTS + 1,
                greatest: MAXIMUM_ASSIGNMENTS
            }
        );
        assert_eq!(
            prepare_modifiers_reader(
                ProfileKeyboard::Desktop,
                true,
                &[assignment(INSERT_DESKTOP, 2)]
            )
            .unwrap_err(),
            ErrorModifiersVirtual::SymbolDuplicate {
                symbol: INSERT_DESKTOP
            }
        );
    }

    #[test]
    fn validates_assignments_and_allows_mask_aliases() {
        assert_eq!(
            ModifiersVirtual::new_item(&[assignment(1, 1); MAXIMUM_ASSIGNMENTS + 1]).unwrap_err(),
            ErrorModifiersVirtual::CapacityAssignments {
                quantity: MAXIMUM_ASSIGNMENTS + 1,
                greatest: MAXIMUM_ASSIGNMENTS,
            }
        );
        assert_eq!(
            ModifiersVirtual::new_item(&[assignment(0, 1)]).unwrap_err(),
            ErrorModifiersVirtual::SymbolZero
        );
        assert_eq!(
            ModifiersVirtual::new_item(&[assignment(1, 1), assignment(1, 2)]).unwrap_err(),
            ErrorModifiersVirtual::SymbolDuplicate { symbol: 1 }
        );
        for mask in [0, 3, u32::MAX] {
            assert!(matches!(
                ModifiersVirtual::new_item(&[assignment(1, mask)]),
                Err(ErrorModifiersVirtual::MaskInvalidates { .. })
            ));
        }
        assert!(ModifiersVirtual::new_item(&[assignment(1, 8), assignment(2, 8)]).is_ok());
    }

    #[test]
    fn aliases_and_distinct_codes_keep_mask_until_final_release() {
        let mut modifiers =
            ModifiersVirtual::new_item(&[assignment(10, 4), assignment(11, 4), assignment(12, 8)])
                .unwrap();
        let first_entry = input_event(false, 10, 20, 0x1234, 0xD800);
        let outcome = modifiers.execute_processing(first_entry).unwrap();
        assert_eq!(outcome.input_event, first_entry);
        assert_eq!(outcome.modifiers_virtual, 4);
        assert_eq!(
            modifiers
                .execute_processing(input_event(false, 11, 21, 0x5678, 0))
                .unwrap()
                .modifiers_virtual,
            4
        );
        let released_resource = input_event(true, 99, 20, 0xABCD, 0x11_0000);
        let outcome = modifiers.execute_processing(released_resource).unwrap();
        assert_eq!(outcome.input_event, released_resource);
        assert_eq!(outcome.modifiers_virtual, 4);
        assert_eq!(
            modifiers
                .execute_processing(input_event(true, 11, 21, 0, 0))
                .unwrap()
                .modifiers_virtual,
            0
        );
    }

    #[test]
    fn many_ordinary_keys_stay_ordinary_until_their_release() {
        let mut modifiers = ModifiersVirtual::new_item(&[assignment(10, 1)]).unwrap();
        for source_code in 8..25 {
            modifiers
                .execute_processing(input_event(false, 0x61, source_code, 0, 0))
                .unwrap();
        }
        modifiers
            .execute_processing(input_event(false, 10, 8, 0, 0))
            .unwrap();
        assert_eq!(modifiers.current_items(), 0);
    }

    #[test]
    fn repeat_with_different_keysym_preserves_first_assignment() {
        let mut modifiers =
            ModifiersVirtual::new_item(&[assignment(10, 1), assignment(11, 2)]).unwrap();
        modifiers
            .execute_processing(input_event(false, 10, 30, 0, 0))
            .unwrap();
        modifiers
            .execute_processing(input_event(false, 11, 30, 0x80, 0x41))
            .unwrap();
        assert_eq!(modifiers.current_items(), 1);
        modifiers
            .execute_processing(input_event(true, 11, 30, 0x40, 0x42))
            .unwrap();
        assert_eq!(modifiers.current_items(), 0);
    }

    #[test]
    fn zero_code_and_overflow_do_not_change_pressed_keys() {
        let mut modifiers = ModifiersVirtual::new_item(&[assignment(1, 1)]).unwrap();
        assert_eq!(
            modifiers.execute_processing(input_event(false, 1, 0, 7, 8)),
            Err(ErrorModifiersVirtual::CodeAbsent)
        );
        assert_eq!(
            modifiers.execute_processing(input_event(true, 1, 0, 9, 10)),
            Err(ErrorModifiersVirtual::CodeAbsent)
        );
        let assignments = core::array::from_fn::<_, MAXIMUM_ASSIGNMENTS, _>(|item_index| {
            assignment(
                u32::try_from(item_index + 1).unwrap(),
                1_u32 << u32::try_from(item_index).unwrap(),
            )
        });
        let mut complete_values = ModifiersVirtual::new_item(&assignments).unwrap();
        for item_index in 0..MAXIMUM_PRESSURES {
            let symbol = u32::try_from(item_index + 1).unwrap();
            let source_code = u16::try_from(item_index + 1).unwrap();
            complete_values
                .execute_processing(input_event(false, symbol, source_code, 0, 0))
                .unwrap();
        }
        let mask_previous = complete_values.current_items();
        assert_eq!(
            complete_values.execute_processing(input_event(false, 1, 100, 0, 0)),
            Err(ErrorModifiersVirtual::CapacityPressures {
                greatest: MAXIMUM_PRESSURES
            })
        );
        assert_eq!(complete_values.current_items(), mask_previous);
        for item_index in 0..MAXIMUM_PRESSURES {
            let source_code = u16::try_from(item_index + 1).unwrap();
            complete_values
                .execute_processing(input_event(true, 99, source_code, 0, 0))
                .unwrap();
        }
        assert_eq!(complete_values.current_items(), 0);
    }

    #[test]
    fn restart_clears_state_but_preserves_configuration_and_unrelated_events() {
        let mut modifiers = ModifiersVirtual::new_item(&[assignment(1, 0x8000_0000)]).unwrap();
        modifiers
            .execute_processing(input_event(false, 1, 4, 0x20, 65))
            .unwrap();
        let unrelated = input_event(false, 90, 0, 0xDEAD, 0x11_0000);
        assert_eq!(
            modifiers.execute_processing(unrelated).unwrap().input_event,
            unrelated
        );
        assert_eq!(modifiers.current_items(), 0x8000_0000);
        let release_foreign = input_event(true, 91, 0, 0xBEEF, 0xD800);
        assert_eq!(
            modifiers
                .execute_processing(release_foreign)
                .unwrap()
                .input_event,
            release_foreign
        );
        assert_eq!(modifiers.current_items(), 0x8000_0000);
        modifiers.restart_service();
        assert_eq!(modifiers.current_items(), 0);
        assert_eq!(
            modifiers
                .execute_processing(input_event(false, 1, 5, 0, 0))
                .unwrap()
                .modifiers_virtual,
            0x8000_0000
        );
    }
}
