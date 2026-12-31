//! Optional local repetition of held grabs, with no timer or reservations of its own.

#[cfg(target_os = "linux")]
use crate::shortcuts::Shortcuts;
use application_layer::reader_keys::{AssignmentModifier, ErrorModifiersVirtual, ModifiersVirtual};
use std::time::{Duration, Instant};

use domain::KeyEvent;
use thiserror::Error;

#[cfg(target_os = "linux")]
use crate::reader_grabs::every_reader_key;

const MAXIMUM_KEYS: usize = 32;

/// Explicit policy; copied into control before opening the monitor.
#[derive(Clone, Copy, Debug)]
pub struct ConfigurationRepetition<'a> {
    pub wait_delay: Duration,
    pub interval: Duration,
    /// Keys that repeat with the reader key.
    pub keycaps: &'a [u32],
    /// Keys that repeat by themselves, while the compositor gives them to the reader.
    pub alone: &'a [u32],
}

#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ErrorRepetition {
    #[error("teclado.repeticion.sin_modificadores")]
    WithoutModifiers,
    #[error("teclado.repeticion.capacidad_teclas")]
    CapacityKeys { quantity: usize, greatest: usize },
    #[error("teclado.repeticion.simbolo_cero")]
    SymbolZero,
    #[error("teclado.repeticion.simbolo_duplicado")]
    SymbolDuplicate { symbol: u32 },
    #[error("teclado.repeticion.simbolo_modificador")]
    SymbolModifier { symbol: u32 },
    #[error("teclado.repeticion.demora_cero")]
    DelayZero,
    #[error("teclado.repeticion.intervalo_cero")]
    IntervalZero,
    #[error("teclado.repeticion.vencimiento_fuera_de_rango")]
    ExpiryOutsideOfRange,
    #[error("teclado.repeticion.modificadores")]
    Modifiers(#[from] ErrorModifiersVirtual),
    #[error("teclado.repeticion.codigo_ausente")]
    CodeAbsent,
    #[error("teclado.repeticion.capacidad_presiones")]
    CapacityPressures { greatest: usize },
}

#[derive(Clone, Copy, Debug)]
struct Pressure {
    source_code: u16,
    local: bool,
    /// When the key was pressed.
    since: Instant,
}

impl Pressure {
    const fn new(source_code: u16, local: bool, since: Instant) -> Self {
        Self {
            source_code,
            local,
            since,
        }
    }

    // Tell whether the release of a key that the reader repeats must have been lost.
    fn is_overdue(&self, now: Instant) -> bool {
        self.local && now.saturating_duration_since(self.since) >= LONGEST_REPETITION
    }
}

#[derive(Clone, Copy, Debug)]
struct RepetitionActive {
    input_event: KeyEvent,
    expiry: Instant,
    /// When the key was pressed.
    since: Instant,
}

/// Nobody holds a key so long: its release is lost, and each repetition would cut the voice.
const LONGEST_REPETITION: Duration = Duration::from_secs(20);

// Refuses what cannot be repeated, before anything is copied.
fn check_configuration(
    modifiers: &[u32],
    configuration: &ConfigurationRepetition<'_>,
) -> Result<(), ErrorRepetition> {
    if modifiers.is_empty() {
        return Err(ErrorRepetition::WithoutModifiers);
    }
    if modifiers.len() > MAXIMUM_KEYS {
        return Err(ErrorModifiersVirtual::CapacityAssignments {
            quantity: modifiers.len(),
            greatest: MAXIMUM_KEYS,
        }
        .into());
    }
    if configuration.wait_delay.is_zero() {
        return Err(ErrorRepetition::DelayZero);
    }
    if configuration.interval.is_zero() {
        return Err(ErrorRepetition::IntervalZero);
    }
    let currently = Instant::now();
    add_timeout(currently, configuration.wait_delay)?;
    add_timeout(currently, configuration.interval)?;
    Ok(())
}

/// Keeps up to 32 configured presses and a single active repetition. Any event from another key
/// cancels that repetition until a new physical press.
#[derive(Debug)]
pub struct Repeater {
    modifiers: ModifiersVirtual,
    symbols_modifiers: [u32; MAXIMUM_KEYS],
    amount_modifiers: usize,
    with_reader: Symbols,
    by_themselves: Symbols,
    presses: [Option<Pressure>; MAXIMUM_KEYS],
    wait_delay: Duration,
    interval: Duration,
    active: Option<RepetitionActive>,
    alone: bool,
}

impl Repeater {
    /// Validates and copies the lists; all modifiers share virtual bit 1. Adds no grabs and
    /// discovers no compositor configuration.
    /// # Errors
    /// Rejects invalid symbols, excessive lists, overlaps and unrepresentable deadlines.
    pub fn prepare(
        modifiers: &[u32],
        configuration: ConfigurationRepetition<'_>,
    ) -> Result<Self, ErrorRepetition> {
        check_configuration(modifiers, &configuration)?;
        let mut assignments = [AssignmentModifier { symbol: 0, mask: 1 }; MAXIMUM_KEYS];
        for (assignment, symbol) in assignments.iter_mut().zip(modifiers) {
            assignment.symbol = *symbol;
        }
        let virtual_devices = ModifiersVirtual::new(&assignments[..modifiers.len()])?;
        let mut symbols_modifiers = [0; MAXIMUM_KEYS];
        symbols_modifiers[..modifiers.len()].copy_from_slice(modifiers);
        Ok(Self {
            modifiers: virtual_devices,
            symbols_modifiers,
            amount_modifiers: modifiers.len(),
            with_reader: Symbols::copy(configuration.keycaps, modifiers)?,
            by_themselves: Symbols::copy(configuration.alone, modifiers)?,
            presses: [None; MAXIMUM_KEYS],
            wait_delay: configuration.wait_delay,
            interval: configuration.interval,
            active: None,
            alone: false,
        })
    }

    /// The same with the reader keys of both lists of the compositor.
    /// # Errors
    /// Those of `prepare`.
    #[cfg(target_os = "linux")]
    pub(crate) fn prepare_every(
        shortcuts: Shortcuts<'_>,
        configuration: ConfigurationRepetition<'_>,
    ) -> Result<Self, ErrorRepetition> {
        let reader_keys = every_reader_key(shortcuts.modifiers, shortcuts.keystrokes);
        Self::prepare(&reader_keys, configuration)
    }

    /// Processes before the physical cut; false omits only a native press already handled.
    /// Duplicates keep the delay and never re-arm a repetition cancelled by another key. Releases
    /// are paired by code even if the keysym changes.
    /// # Errors
    /// The caller keeps the raw event and ends on invalid tracking or an invalid deadline.
    pub fn execute_processing(
        &mut self,
        input_event: KeyEvent,
        currently: Instant,
    ) -> Result<bool, ErrorRepetition> {
        self.stop_with_another(input_event);
        self.modifiers.execute_processing(input_event)?;
        // with a reader key down it is another command, which may answer only once
        self.alone &= self.modifiers.current_items() == 0;
        let is_modifier =
            self.symbols_modifiers[..self.amount_modifiers].contains(&input_event.symbol);
        let is_repeatable = self.repeats(input_event.symbol);
        if input_event.source_code == 0 {
            self.check_without_code(input_event.symbol, is_modifier)?;
        }
        self.drop_overdue(currently);
        if input_event.released_resource {
            self.forget_press(input_event.source_code);
            return Ok(true);
        }
        let known = self
            .presses
            .iter()
            .flatten()
            .find(|pressure| pressure.source_code == input_event.source_code);
        match known {
            Some(pressure) => Ok(!pressure.local),
            None if is_modifier || is_repeatable => {
                self.note_press(input_event, is_repeatable && self.is_taken(), currently)
            }
            None => Ok(true),
        }
    }

    // The release of a key without a code cannot be paired, so only the ones that nobody follows pass.
    fn check_without_code(&self, symbol: u32, is_modifier: bool) -> Result<(), ErrorRepetition> {
        if is_modifier || self.is_listed(symbol) {
            Err(ErrorRepetition::CodeAbsent)
        } else {
            Ok(())
        }
    }

    // A release or another key ends the repetition.
    fn stop_with_another(&mut self, input_event: KeyEvent) {
        if self.active.is_some_and(|active| {
            input_event.released_resource
                || active.input_event.source_code != input_event.source_code
        }) {
            self.active = None;
        }
    }

    // Keeps a new press. A local one is repeated from here on, and any other stops the repetition.
    fn note_press(
        &mut self,
        input_event: KeyEvent,
        local: bool,
        currently: Instant,
    ) -> Result<bool, ErrorRepetition> {
        let active = if local {
            Some(RepetitionActive {
                input_event,
                expiry: add_timeout(currently, self.wait_delay)?,
                since: currently,
            })
        } else {
            None
        };
        let slot = self
            .presses
            .iter_mut()
            .find(|pressure| pressure.is_none())
            .ok_or(ErrorRepetition::CapacityPressures {
                greatest: MAXIMUM_KEYS,
            })?;
        *slot = Some(Pressure::new(input_event.source_code, local, currently));
        self.active = active;
        Ok(true)
    }

    /// Whether the compositor took the last key without a reader key.
    #[must_use]
    pub const fn is_alone(&self) -> bool {
        self.alone
    }

    /// Says whether the compositor takes the next key although no reader key is down.
    pub const fn press_alone(&mut self, alone: bool) {
        self.alone = alone;
    }

    // Tell whether a key can repeat at all, with the reader key or without it.
    fn is_listed(&self, symbol: u32) -> bool {
        self.by_themselves.has(symbol) || self.with_reader.has(symbol)
    }

    // The same key may go on by itself and answer only once with the reader key.
    fn repeats(&self, symbol: u32) -> bool {
        if self.modifiers.current_items() == 0 {
            self.by_themselves.has(symbol)
        } else {
            self.with_reader.has(symbol)
        }
    }

    // The applications do not receive a taken key, so nobody else repeats it.
    const fn is_taken(&self) -> bool {
        self.alone || self.modifiers.current_items() != 0
    }

    #[must_use]
    pub fn next_expiration(&self) -> Option<Instant> {
        self.active.map(|active| active.expiry)
    }

    /// Original event retained; also available if the deadline renewal fails.
    #[must_use]
    pub fn event_active(&self) -> Option<KeyEvent> {
        self.active.map(|active| active.input_event)
    }

    /// Delivers at most one repetition; if it fell behind, discards the expired intervals.
    /// # Errors
    /// Fails if the next deadline, relative to now, is not representable.
    pub fn reiterate(&mut self, currently: Instant) -> Result<Option<KeyEvent>, ErrorRepetition> {
        let Some(active) = self.active else {
            return Ok(None);
        };
        if currently < active.expiry {
            return Ok(None);
        }
        if currently.saturating_duration_since(active.since) >= LONGEST_REPETITION {
            self.forget_press(active.input_event.source_code);
            return Ok(None);
        }
        self.active = Some(RepetitionActive {
            input_event: active.input_event,
            expiry: add_timeout(currently, self.interval)?,
            since: active.since,
        });
        Ok(Some(active.input_event))
    }

    // Take as released the keys whose release was lost, also when they no longer repeat.
    fn drop_overdue(&mut self, now: Instant) {
        for pressure in &mut self.presses {
            pressure.take_if(|pressure| pressure.is_overdue(now));
        }
    }

    // Take a key as released, so that its next press counts as a new one.
    fn forget_press(&mut self, source_code: u16) {
        self.active = None;
        for pressure in &mut self.presses {
            pressure.take_if(|pressure| pressure.source_code == source_code);
        }
    }
}

/// A copied list of keys.
#[derive(Debug)]
struct Symbols {
    list: [u32; MAXIMUM_KEYS],
    count: usize,
}

impl Symbols {
    // Reject a list that does not fit, repeats a key or has a reader key.
    fn copy(symbols: &[u32], modifiers: &[u32]) -> Result<Self, ErrorRepetition> {
        let mut copy = Self {
            list: [0; MAXIMUM_KEYS],
            count: symbols.len(),
        };
        let Some(list) = copy.list.get_mut(..symbols.len()) else {
            return Err(ErrorRepetition::CapacityKeys {
                quantity: symbols.len(),
                greatest: MAXIMUM_KEYS,
            });
        };
        for (index, &symbol) in symbols.iter().enumerate() {
            if symbol == 0 {
                return Err(ErrorRepetition::SymbolZero);
            }
            if symbols[..index].contains(&symbol) {
                return Err(ErrorRepetition::SymbolDuplicate { symbol });
            }
            if modifiers.contains(&symbol) {
                return Err(ErrorRepetition::SymbolModifier { symbol });
            }
        }
        list.copy_from_slice(symbols);
        Ok(copy)
    }

    fn has(&self, symbol: u32) -> bool {
        self.list[..self.count].contains(&symbol)
    }
}

fn add_timeout(currently: Instant, duration: Duration) -> Result<Instant, ErrorRepetition> {
    currently
        .checked_add(duration)
        .ok_or(ErrorRepetition::ExpiryOutsideOfRange)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    const INSERT: u32 = 0xFF63;
    const INSERT_NUMERIC: u32 = 0xFF9E;

    fn configuration(keycaps: &[u32]) -> ConfigurationRepetition<'_> {
        ConfigurationRepetition {
            wait_delay: Duration::from_millis(500),
            interval: Duration::from_millis(40),
            keycaps,
            alone: keycaps,
        }
    }

    fn input_event(symbol: u32, source_code: u16, released_resource: bool) -> KeyEvent {
        KeyEvent {
            symbol,
            source_code,
            released_resource,
            current_status: 0xDEAD,
            unichar: 0xD800,
        }
    }

    // Down goes on by itself in a web page, and with the reader key it says all only once.
    #[test]
    fn a_key_may_repeat_only_without_the_reader_key() {
        let keys = ConfigurationRepetition {
            keycaps: &[97],
            ..configuration(&[98])
        };
        let mut repeater = Repeater::prepare(&[INSERT], keys).unwrap();
        repeater.press_alone(true);
        let start = Instant::now();
        let later = start + Duration::from_millis(500);
        let hold = |repeater: &mut Repeater, symbol, code| {
            repeater
                .execute_processing(input_event(symbol, code, false), start)
                .unwrap();
            let goes_on = repeater.reiterate(later).unwrap().is_some();
            repeater
                .execute_processing(input_event(symbol, code, true), start)
                .unwrap();
            goes_on
        };
        assert!(hold(&mut repeater, 98, 48) && !hold(&mut repeater, 97, 30));
        repeater
            .execute_processing(input_event(INSERT, 118, false), start)
            .unwrap();
        assert!(!hold(&mut repeater, 98, 48) && hold(&mut repeater, 97, 30));
    }

    fn prepare() -> Repeater {
        Repeater::prepare(&[INSERT, INSERT_NUMERIC], configuration(&[97, 98])).unwrap()
    }

    #[test]
    fn key_hold_respects_delay_repeats_raw_and_releases_by_code() {
        let mut repeater = prepare();
        let startup_state = Instant::now();
        let key_button = input_event(97, 30, false);
        assert!(
            repeater
                .execute_processing(input_event(INSERT, 118, false), startup_state)
                .unwrap()
        );
        assert!(
            repeater
                .execute_processing(key_button, startup_state)
                .unwrap()
        );
        assert_eq!(
            repeater.reiterate(startup_state + Duration::from_millis(499)),
            Ok(None)
        );
        assert_eq!(
            repeater.reiterate(startup_state + Duration::from_millis(500)),
            Ok(Some(key_button))
        );
        assert_eq!(
            repeater.reiterate(startup_state + Duration::from_millis(539)),
            Ok(None)
        );
        assert_eq!(
            repeater.reiterate(startup_state + Duration::from_millis(540)),
            Ok(Some(key_button))
        );
        assert!(
            repeater
                .execute_processing(input_event(0xBEEF, 30, true), startup_state)
                .unwrap()
        );
        assert_eq!(repeater.next_expiration(), None);
        assert_eq!(
            repeater.reiterate(startup_state + Duration::from_secs(10)),
            Ok(None)
        );
    }

    #[test]
    fn duplicate_native_event_does_not_reset_delay_or_change_original() {
        let mut repeater = prepare();
        let startup_state = Instant::now();
        let key_button = input_event(97, 30, false);
        repeater
            .execute_processing(input_event(INSERT, 118, false), startup_state)
            .unwrap();
        repeater
            .execute_processing(key_button, startup_state)
            .unwrap();
        let expiry = repeater.next_expiration();
        assert!(
            !repeater
                .execute_processing(
                    input_event(98, 30, false),
                    startup_state + Duration::from_millis(490)
                )
                .unwrap()
        );
        assert_eq!(repeater.next_expiration(), expiry);
        assert_eq!(repeater.reiterate(expiry.unwrap()), Ok(Some(key_button)));
    }

    // An arrow whose release was lost would cut the voice for ever.
    #[test]
    fn a_key_without_release_ends_by_itself() {
        let mut repeater = prepare();
        let start = Instant::now();
        let letter = input_event(97, 30, false);
        repeater
            .execute_processing(input_event(INSERT, 118, false), start)
            .unwrap();
        repeater.execute_processing(letter, start).unwrap();
        let end = start + LONGEST_REPETITION;
        assert_eq!(repeater.reiterate(end), Ok(None));
        assert!(repeater.next_expiration().is_none());
        // the next press is a new one
        assert_eq!(repeater.execute_processing(letter, end), Ok(true));
        let again = repeater.next_expiration().unwrap();
        assert_eq!(repeater.reiterate(again), Ok(Some(letter)));
        // also when the reader key was released before, which ends the repetition
        repeater
            .execute_processing(input_event(INSERT, 118, true), again)
            .unwrap();
        let later = end + LONGEST_REPETITION;
        repeater
            .execute_processing(input_event(INSERT, 118, false), later)
            .unwrap();
        assert_eq!(repeater.execute_processing(letter, later), Ok(true));
        assert!(repeater.next_expiration().is_some());
    }

    #[test]
    fn delay_fires_once_from_now_without_bursting() {
        let mut repeater = prepare();
        let startup_state = Instant::now();
        repeater
            .execute_processing(input_event(INSERT, 118, false), startup_state)
            .unwrap();
        repeater
            .execute_processing(input_event(97, 30, false), startup_state)
            .unwrap();
        let late = startup_state + Duration::from_secs(19);
        assert_eq!(
            repeater.reiterate(late),
            Ok(Some(input_event(97, 30, false)))
        );
        assert_eq!(repeater.reiterate(late), Ok(None));
        assert_eq!(
            repeater.next_expiration(),
            Some(late + Duration::from_millis(40))
        );
    }

    #[test]
    fn other_code_cancels_without_duplicate_rearming_previous_key() {
        for another_item in [
            input_event(99, 31, false),
            input_event(99, 31, true),
            input_event(INSERT, 118, false),
        ] {
            let mut repeater = prepare();
            let startup_state = Instant::now();
            repeater
                .execute_processing(input_event(INSERT, 118, false), startup_state)
                .unwrap();
            repeater
                .execute_processing(input_event(97, 30, false), startup_state)
                .unwrap();
            assert!(
                repeater
                    .execute_processing(another_item, startup_state)
                    .unwrap()
            );
            assert_eq!(repeater.next_expiration(), None);
            assert!(
                !repeater
                    .execute_processing(input_event(97, 30, false), startup_state)
                    .unwrap()
            );
            assert_eq!(
                repeater.reiterate(startup_state + Duration::from_secs(1)),
                Ok(None)
            );
            repeater
                .execute_processing(input_event(0, 30, true), startup_state)
                .unwrap();
            assert!(
                repeater
                    .execute_processing(input_event(97, 30, false), startup_state)
                    .unwrap()
            );
            assert!(repeater.next_expiration().is_some());
        }
    }

    #[test]
    fn a_new_repeatable_action_replaces_the_previous_one_and_modifier_release_cancels() {
        let mut repeater = prepare();
        let startup_state = Instant::now();
        repeater
            .execute_processing(input_event(INSERT, 118, false), startup_state)
            .unwrap();
        repeater
            .execute_processing(input_event(97, 30, false), startup_state)
            .unwrap();
        repeater
            .execute_processing(input_event(98, 31, false), startup_state)
            .unwrap();
        assert_eq!(
            repeater.reiterate(startup_state + Duration::from_millis(500)),
            Ok(Some(input_event(98, 31, false)))
        );
        repeater
            .execute_processing(input_event(0xBEEF, 118, true), startup_state)
            .unwrap();
        assert_eq!(repeater.next_expiration(), None);
    }

    #[test]
    fn aliases_hold_modifier_until_last_release_without_repeats() {
        let mut repeater = prepare();
        let startup_state = Instant::now();
        for (symbol, source_code) in [(INSERT, 118), (INSERT_NUMERIC, 90)] {
            assert!(
                repeater
                    .execute_processing(input_event(symbol, source_code, false), startup_state)
                    .unwrap()
            );
            assert!(
                repeater
                    .execute_processing(input_event(97, source_code, false), startup_state)
                    .unwrap()
            );
            assert_eq!(repeater.next_expiration(), None);
        }
        repeater
            .execute_processing(input_event(0, 118, true), startup_state)
            .unwrap();
        repeater
            .execute_processing(input_event(97, 30, false), startup_state)
            .unwrap();
        assert_eq!(
            repeater.reiterate(startup_state + Duration::from_millis(500)),
            Ok(Some(input_event(97, 30, false)))
        );
        repeater
            .execute_processing(input_event(0, 90, true), startup_state)
            .unwrap();
        repeater
            .execute_processing(input_event(0, 30, true), startup_state)
            .unwrap();
        repeater
            .execute_processing(input_event(97, 30, false), startup_state)
            .unwrap();
        assert_eq!(repeater.next_expiration(), None);
    }

    #[test]
    fn native_repeat_is_preserved_without_modifier_or_adopting_held_key() {
        let mut repeater = prepare();
        let startup_state = Instant::now();
        assert!(
            repeater
                .execute_processing(input_event(97, 30, false), startup_state)
                .unwrap()
        );
        assert!(
            repeater
                .execute_processing(input_event(97, 30, false), startup_state)
                .unwrap()
        );
        assert_eq!(repeater.next_expiration(), None);
        repeater
            .execute_processing(input_event(INSERT, 118, false), startup_state)
            .unwrap();
        assert!(
            repeater
                .execute_processing(input_event(97, 30, false), startup_state)
                .unwrap()
        );
        assert_eq!(repeater.next_expiration(), None);
        assert!(
            repeater
                .execute_processing(input_event(99, 31, false), startup_state)
                .unwrap()
        );
        assert_eq!(repeater.next_expiration(), None);
    }

    #[test]
    fn rejects_invalid_symbols_and_overlapping_ranges() {
        assert_eq!(
            Repeater::prepare(&[], configuration(&[97])).unwrap_err(),
            ErrorRepetition::WithoutModifiers
        );
        assert_eq!(
            Repeater::prepare(&[0], configuration(&[97])).unwrap_err(),
            ErrorRepetition::Modifiers(ErrorModifiersVirtual::SymbolZero)
        );
        assert_eq!(
            Repeater::prepare(&[INSERT, INSERT], configuration(&[97])).unwrap_err(),
            ErrorRepetition::Modifiers(ErrorModifiersVirtual::SymbolDuplicate { symbol: INSERT })
        );
        assert_eq!(
            Repeater::prepare(&[INSERT], configuration(&[0])).unwrap_err(),
            ErrorRepetition::SymbolZero
        );
        assert_eq!(
            Repeater::prepare(&[INSERT], configuration(&[97, 97])).unwrap_err(),
            ErrorRepetition::SymbolDuplicate { symbol: 97 }
        );
        assert_eq!(
            Repeater::prepare(&[INSERT], configuration(&[INSERT])).unwrap_err(),
            ErrorRepetition::SymbolModifier { symbol: INSERT }
        );
    }

    #[test]
    fn rejects_list_and_key_pressure_capacity() {
        let symbols: [u32; MAXIMUM_KEYS + 1] =
            std::array::from_fn(|item_index| u32::try_from(item_index + 1).unwrap());
        assert_eq!(
            Repeater::prepare(&symbols, configuration(&[97])).unwrap_err(),
            ErrorRepetition::Modifiers(ErrorModifiersVirtual::CapacityAssignments {
                quantity: MAXIMUM_KEYS + 1,
                greatest: MAXIMUM_KEYS
            })
        );
        assert_eq!(
            Repeater::prepare(&[INSERT], configuration(&symbols)).unwrap_err(),
            ErrorRepetition::CapacityKeys {
                quantity: MAXIMUM_KEYS + 1,
                greatest: MAXIMUM_KEYS
            }
        );
        let mut repeater = prepare();
        let startup_state = Instant::now();
        for source_code in 1..=u16::try_from(MAXIMUM_KEYS).unwrap() {
            repeater
                .execute_processing(input_event(97, source_code, false), startup_state)
                .unwrap();
        }
        assert_eq!(
            repeater.execute_processing(input_event(97, 100, false), startup_state),
            Err(ErrorRepetition::CapacityPressures {
                greatest: MAXIMUM_KEYS
            })
        );
    }

    #[test]
    fn rejects_zero_duration_and_overflow_during_setup() {
        let mut config = configuration(&[97]);
        config.wait_delay = Duration::ZERO;
        assert_eq!(
            Repeater::prepare(&[INSERT], config).unwrap_err(),
            ErrorRepetition::DelayZero
        );
        config = configuration(&[97]);
        config.interval = Duration::ZERO;
        assert_eq!(
            Repeater::prepare(&[INSERT], config).unwrap_err(),
            ErrorRepetition::IntervalZero
        );
        for is_delay in [true, false] {
            config = configuration(&[97]);
            if is_delay {
                config.wait_delay = Duration::MAX;
            } else {
                config.interval = Duration::MAX;
            }
            assert_eq!(
                Repeater::prepare(&[INSERT], config).unwrap_err(),
                ErrorRepetition::ExpiryOutsideOfRange
            );
        }
    }

    #[test]
    fn zero_code_fails_for_configured_press_and_release() {
        let mut repeater = prepare();
        for released_resource in [true, false] {
            assert_eq!(
                repeater.execute_processing(input_event(97, 0, released_resource), Instant::now()),
                Err(ErrorRepetition::CodeAbsent)
            );
            assert_eq!(
                repeater
                    .execute_processing(input_event(INSERT, 0, released_resource), Instant::now()),
                Err(ErrorRepetition::Modifiers(
                    ErrorModifiersVirtual::CodeAbsent
                ))
            );
        }
    }

    #[test]
    fn overflow_during_processing_or_repeat_preserves_original_event() {
        let mut repeater = prepare();
        let startup_state = Instant::now();
        repeater
            .execute_processing(input_event(INSERT, 118, false), startup_state)
            .unwrap();
        repeater.wait_delay = Duration::MAX;
        assert_eq!(
            repeater.execute_processing(input_event(97, 30, false), startup_state),
            Err(ErrorRepetition::ExpiryOutsideOfRange)
        );
        repeater.wait_delay = Duration::from_millis(500);
        repeater
            .execute_processing(input_event(97, 30, false), startup_state)
            .unwrap();
        repeater.interval = Duration::MAX;
        assert_eq!(
            repeater.reiterate(startup_state + Duration::from_millis(500)),
            Err(ErrorRepetition::ExpiryOutsideOfRange)
        );
        assert_eq!(repeater.event_active(), Some(input_event(97, 30, false)));
    }
}
