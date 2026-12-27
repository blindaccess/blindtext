//! Confirms web capture changes on the thread that owns the monitor.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use application_layer::CutoffImmediate;
use domain::{OperatingMode, SHORTCUTS_READER, ShortcutReader};
use ffi_linux::WaitEpoll;

use super::held_key::{HeldKey, KindGrab};
use super::{
    ClientInput, DetailEndInput, EndWork, ReasonEndInput, Resources, Shared, failure_system,
};
use crate::keyboard::EventKeyboard;
use crate::monitor::ReceivedKey;
use crate::pane::DURATION_WINDOW;
use crate::reader_grabs::KEYPAD_INSERT;
use crate::shortcut_table::{CAPS_LOCK, NUM_LOCK, idle_locks};
use crate::{ErrorMonitorKeyboard, MonitorKeyboard, StateShortcuts};

pub(super) const CONTROL_WAKE: u64 = 3;

// Keep the underlying web mode while one key belongs to the application.
#[derive(Default)]
pub(super) struct CaptureRequests {
    requested: AtomicBool,
    active: AtomicBool,
    bypass: AtomicBool,
    ready: AtomicBool,
}

impl CaptureRequests {
    // Restore the current table after the first non-modifier press.
    pub(super) fn observe(&self, mode: OperatingMode, event: EventKeyboard) {
        if mode == OperatingMode::PassThrough
            && event.pressed_key()
            && !crate::input_cutoff::is_modifier(event.symbol)
            && event.symbol != 0xFF63
            && event.symbol != KEYPAD_INSERT
        {
            self.ready.store(false, Ordering::Release);
            self.bypass.store(false, Ordering::Release);
        }
    }

    // Give temporary pass-through priority over web navigation.
    fn mode(&self) -> OperatingMode {
        if self.bypass.load(Ordering::Acquire) {
            OperatingMode::PassThrough
        } else if self.requested.load(Ordering::Acquire) {
            OperatingMode::Navigation
        } else {
            OperatingMode::Focus
        }
    }
}

// One table of grabs: its mode, and whether a held reader key took the modifiers out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Table {
    mode: OperatingMode,
    without_modifiers: bool,
}

impl Table {
    const FIRST: Self = Self {
        mode: OperatingMode::Focus,
        without_modifiers: false,
    };
}

// Retain the confirmed table until the compositor acknowledges its replacement.
pub(super) struct NavigationGrabs {
    modifiers: Vec<u32>,
    focus: Vec<(u32, u32)>,
    navigation: Vec<(u32, u32)>,
    active: Table,
    /// The table of the key that is handled now. One that came before the last confirmation was still
    /// taken by the table from before.
    in_force: Table,
    /// The last mode that the reader was told.
    announced: OperatingMode,
    pending: Option<(Table, u64)>,
    previous: Table,
    pub(super) held: HeldKey,
    last_press: LastPress,
}

// The key pressed last, while it is down.
#[derive(Default)]
struct LastPress(Option<u16>);

impl LastPress {
    // Tell whether the key was already down.
    fn repeats(&mut self, event: EventKeyboard) -> bool {
        if event.released_resource {
            self.0 = self.0.filter(|code| *code != event.source_code);
            return false;
        }
        self.0.replace(event.source_code) == Some(event.source_code)
    }
}

// The shortcuts of web navigation, which need no reader key.
fn web_shortcuts() -> impl Iterator<Item = &'static ShortcutReader> {
    SHORTCUTS_READER
        .iter()
        .filter(|shortcut| shortcut.operation_mode == OperatingMode::Navigation)
}

// Tell whether a key pressed alone moves the web cursor.
pub(super) fn moves_web_cursor(symbol: u32) -> bool {
    web_shortcuts()
        .any(|shortcut| shortcut.symbol == symbol && shortcut.reader_command.accepts_repetition())
}

// Compare two symbols of the same key: Shift and Caps Lock change the case of a letter.
fn same_key(one: u32, other: u32) -> bool {
    let lower = |symbol: u32| match symbol {
        0x41..=0x5A => symbol + 0x20,
        _ => symbol,
    };
    lower(one) == lower(other)
}

impl NavigationGrabs {
    // Prepares the table per mode before launching the input thread.
    pub(super) fn new(modifiers: &[u32], focus: &[(u32, u32)]) -> Self {
        let mut navigation = focus.to_vec();
        for shortcut in web_shortcuts() {
            // The compositor compares the state exactly, so each idle lock needs its own entry.
            let idle = idle_locks(shortcut.symbol);
            navigation.extend(
                [0, CAPS_LOCK, NUM_LOCK, CAPS_LOCK | NUM_LOCK]
                    .into_iter()
                    .filter(|locks| locks & !idle == 0)
                    .map(|locks| (shortcut.symbol, shortcut.state_xkb | locks)),
            );
        }
        Self {
            modifiers: modifiers.to_vec(),
            focus: focus.to_vec(),
            navigation,
            active: Table::FIRST,
            in_force: Table::FIRST,
            previous: Table::FIRST,
            announced: OperatingMode::Focus,
            pending: None,
            held: HeldKey::default(),
            last_press: LastPress::default(),
        }
    }

    // Tell whether a held key repeats a command that answers only once.
    pub(super) fn already_answered(&mut self, event: EventKeyboard) -> bool {
        let repeated = self.last_press.repeats(event);
        let with_reader = self.held.is_down();
        repeated
            && (with_reader || self.in_force.mode == OperatingMode::Navigation)
            && SHORTCUTS_READER
                .iter()
                .filter(|shortcut| (shortcut.mask != 0) == with_reader)
                .find(|shortcut| same_key(shortcut.symbol, event.symbol))
                .is_some_and(|shortcut| !shortcut.reader_command.accepts_repetition())
    }

    // Tell how a pressed symbol is grabbed, if it is a reader key in the current table.
    pub(super) fn kind_of(&self, symbol: u32) -> Option<KindGrab> {
        if self.in_force.mode == OperatingMode::PassThrough {
            None
        } else if self.modifiers.contains(&symbol) {
            Some(KindGrab::Modifier)
        } else {
            (symbol == KEYPAD_INSERT && self.focus.iter().any(|(key, _)| *key == symbol))
                .then_some(KindGrab::Keystroke)
        }
    }

    fn passed_mode(&self) -> OperatingMode {
        if self.announced == OperatingMode::PassThrough {
            self.in_force.mode
        } else {
            self.announced
        }
    }

    // Take the table that waited for the compositor, once it has it.
    fn confirm(&mut self, state: StateShortcuts) {
        if let Some((table, expected)) = self.pending
            && state.confirmed_items >= expected
        {
            self.previous = std::mem::replace(&mut self.active, table);
            self.pending = None;
        }
    }

    // Choose the table that took a key. The answer about a new one may have been collected before a
    // key that came earlier.
    fn settle(&mut self, follows_the_table: bool, state: StateShortcuts) {
        if follows_the_table {
            self.confirm(state);
        }
        self.in_force = if follows_the_table || self.pending.is_some() {
            self.active
        } else {
            self.previous
        };
    }

    // Tell each mode once. The one that lets a key pass is not real while a reader key is held,
    // because that takes the whole keyboard.
    fn take_news(&mut self, is_captured: bool) -> Option<OperatingMode> {
        let mode = self.active.mode;
        let is_early = mode == OperatingMode::PassThrough && is_captured;
        if mode == self.announced || is_early {
            return None;
        }
        self.announced = mode;
        Some(mode)
    }

    // Holds a single in-flight change until the compositor replies.
    fn update(
        &mut self,
        mode: OperatingMode,
        state: StateShortcuts,
        monitor: &mut MonitorKeyboard,
        now: Instant,
    ) -> Result<(), ErrorMonitorKeyboard> {
        let requested = Table {
            mode,
            without_modifiers: self.held.removes_modifiers(),
        };
        self.confirm(state);
        if self.pending.is_none() && self.active != requested {
            let modifiers = if requested.without_modifiers {
                &[][..]
            } else {
                self.modifiers.as_slice()
            };
            let (modifiers, keys) = match mode {
                OperatingMode::PassThrough => (&[][..], &[][..]),
                OperatingMode::Navigation => (modifiers, self.navigation.as_slice()),
                _ => (modifiers, self.focus.as_slice()),
            };
            // A held key cannot wait for the grouping window: its next repetition is near.
            let start = if requested.without_modifiers {
                now.checked_sub(DURATION_WINDOW).unwrap_or(now)
            } else {
                now
            };
            monitor.schedule_shortcuts(modifiers, keys, None, start)?;
            self.pending = Some((requested, state.confirmed_items.saturating_add(1)));
        }
        self.in_force = self.active;
        Ok(())
    }
}

impl<V, A> ClientInput<V, A> {
    /// Requests the table for the web cursor or returns the keys to the application.
    ///
    /// # Errors
    /// Could not wake the input thread.
    pub fn request_web_navigation(&self, active: bool) -> io::Result<()> {
        let requested = &self.shared_value.capture.requested;
        if requested.load(Ordering::Relaxed) != active {
            requested.store(active, Ordering::Release);
            self.shared_value
                .notice_stop
                .wake()
                .map_err(io::Error::from)?;
        }
        Ok(())
    }

    /// Release the grabs until the next ordinary key press.
    ///
    /// # Errors
    /// The input worker could not be woken.
    pub fn pass_next_key(&self) -> io::Result<()> {
        self.shared_value
            .capture
            .bypass
            .store(true, Ordering::Release);
        self.shared_value
            .notice_stop
            .wake()
            .map_err(io::Error::from)
    }

    /// Consume the compositor confirmation once.
    #[must_use]
    pub fn take_pass_confirmation(&self) -> bool {
        let ready = &self.shared_value.capture.ready;
        ready.load(Ordering::Acquire) && ready.swap(false, Ordering::AcqRel)
    }

    /// Last state confirmed by the compositor.
    #[must_use]
    pub fn web_navigation_active(&self) -> bool {
        self.shared_value.capture.active.load(Ordering::Acquire)
    }
}

impl<V: CutoffImmediate, A: CutoffImmediate> Resources<V, A> {
    // Handles the confirmation and wakes the reader if the mode changed.
    pub(super) fn advance_input_control(
        &mut self,
        shared: &Shared,
    ) -> Result<(), EndWork<V::Error, A::Error>> {
        let now = Instant::now();
        self.advance_hold(now).map_err(monitor_failure)?;
        let state = self
            .monitor
            .handle_shortcuts(now, Duration::from_secs(2))
            .map_err(monitor_failure)?;
        let capture = self.monitor.state_control().capture;
        if let Some(grabs) = self.navigation_grabs.as_mut() {
            grabs
                .update(shared.capture.mode(), state, &mut self.monitor, now)
                .map_err(monitor_failure)?;
            let is_captured = grabs.held.captures() || capture.goal || capture.confirmed_item;
            if let Some(active) = grabs.take_news(is_captured) {
                if active == OperatingMode::PassThrough {
                    shared.capture.ready.store(true, Ordering::Release);
                } else {
                    shared
                        .capture
                        .active
                        .store(active == OperatingMode::Navigation, Ordering::Release);
                }
                shared
                    .exit_notice
                    .wake()
                    .map_err(|error| failure_system(ReasonEndInput::Notice, error))?;
            }
        }
        Ok(())
    }

    // Take a table that the compositor had confirmed before a key came.
    pub(super) fn settle_table(&mut self, key: ReceivedKey) {
        let follows_the_table = self.monitor.follows_the_table(key);
        if let Some(grabs) = self.navigation_grabs.as_mut() {
            grabs.settle(follows_the_table, self.monitor.state_shortcuts());
        }
    }

    // The mode of a key for the user, who was told that one passes. A key from before the table that lets
    // it pass was still taken.
    pub(super) fn passed_mode(&self) -> OperatingMode {
        self.navigation_grabs
            .as_ref()
            .map_or(OperatingMode::Focus, NavigationGrabs::passed_mode)
    }

    // Labels keys with the current capture when taking them out of the monitor.
    pub(super) fn captured_mode(&self) -> OperatingMode {
        self.navigation_grabs
            .as_ref()
            .map_or(OperatingMode::Focus, |grabs| grabs.in_force.mode)
    }
}

// Attaches the concrete monitor failure to the terminal state.
pub(super) fn monitor_failure<V, A>(error: ErrorMonitorKeyboard) -> EndWork<V, A> {
    EndWork {
        reason_code: ReasonEndInput::Monitor,
        detail: Some(DetailEndInput::Monitor(error)),
        no_published: None,
    }
}

// Wakes for a key, a pending control, or an expiry.
pub(super) fn wait_for_input(
    wait: &mut WaitEpoll,
    shared: &Shared,
    deadline: Option<Duration>,
) -> io::Result<()> {
    let ready = wait.wait_until_ready(deadline)?;
    if ready.iter().any(|event| event.token == CONTROL_WAKE) {
        shared.notice_stop.consume()?;
    }
    Ok(())
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // One press or release of a key.
    fn event(symbol: u32, source_code: u16, released_resource: bool) -> EventKeyboard {
        EventKeyboard {
            released_resource,
            current_status: 0,
            symbol,
            unichar: 0,
            source_code,
        }
    }

    // Num Lock leaves every web key, and Caps Lock only the arrows.
    #[test]
    fn web_keys_are_grabbed_with_their_idle_locks() {
        let grabs = NavigationGrabs::new(&[], &[]);
        for locks in [0, CAPS_LOCK, NUM_LOCK, CAPS_LOCK | NUM_LOCK] {
            assert!(grabs.navigation.contains(&(0xFF54, locks)));
        }
        let letter = u32::from(b'h');
        assert!(grabs.navigation.contains(&(letter, NUM_LOCK)));
        assert!(!grabs.navigation.contains(&(letter, CAPS_LOCK)));
        assert!(grabs.navigation.contains(&(u32::from(b'H'), 1 | NUM_LOCK)));
        assert_eq!(grabs.navigation.len(), 4 * 4 + 9 * 2);
    }

    // A held Insert+D sleeps once, and a held Insert+9 goes on line by line.
    #[test]
    fn a_held_key_repeats_only_movements() {
        let mut grabs = NavigationGrabs::new(&[0xFF63], &[]);
        let now = Instant::now();
        let insert = event(0xFF63, 118, false);
        grabs.held.observe(insert, Some(KindGrab::Modifier), now);
        assert!(!grabs.already_answered(insert));
        let sleep = event(u32::from(b'd'), 32, false);
        assert!(!grabs.already_answered(sleep));
        assert!(grabs.already_answered(sleep));
        assert!(!grabs.already_answered(event(u32::from(b'd'), 32, true)));
        assert!(!grabs.already_answered(sleep));
        let line = event(u32::from(b'9'), 10, false);
        assert!(!grabs.already_answered(line));
        assert!(!grabs.already_answered(line));
    }

    // Writing a held letter in an application is not a command.
    #[test]
    fn a_held_letter_of_the_application_goes_on() {
        let mut grabs = NavigationGrabs::new(&[0xFF63], &[]);
        let letter = event(u32::from(b'o'), 24, false);
        assert!(!grabs.already_answered(letter));
        assert!(!grabs.already_answered(letter));
        grabs.in_force.mode = OperatingMode::Navigation;
        assert!(grabs.already_answered(letter));
        assert!(moves_web_cursor(0xFF54) && !moves_web_cursor(u32::from(b'o')));
    }

    // With keypad Insert still down the whole keyboard is taken, so nothing can pass yet.
    #[test]
    fn a_key_can_pass_only_once_the_reader_key_is_up() {
        let mut grabs = NavigationGrabs::new(&[0xFF63], &[]);
        let table = Table {
            mode: OperatingMode::PassThrough,
            without_modifiers: false,
        };
        grabs.pending = Some((table, 1));
        let state = |confirmed_items| StateShortcuts {
            limit_pending: None,
            in_flight: false,
            sent_items: 1,
            confirmed_items,
        };
        grabs.confirm(state(0));
        assert_eq!(grabs.take_news(true), None);
        grabs.confirm(state(1));
        assert_eq!(grabs.active, table);
        assert_eq!(grabs.take_news(true), None);
        assert_eq!(grabs.announced, OperatingMode::Focus);
        assert_eq!(grabs.take_news(false), Some(OperatingMode::PassThrough));
        assert_eq!(grabs.take_news(false), None);
    }

    // The answer about a new table may be collected while a key from before it still waits.
    #[test]
    fn an_earlier_key_keeps_its_table() {
        let mut grabs = NavigationGrabs::new(&[0xFF63], &[]);
        let state = |confirmed_items| StateShortcuts {
            limit_pending: None,
            in_flight: false,
            sent_items: 1,
            confirmed_items,
        };
        let table = |mode| Table {
            mode,
            without_modifiers: false,
        };
        let (web, pass) = (
            table(OperatingMode::Navigation),
            table(OperatingMode::PassThrough),
        );
        grabs.active = web;
        grabs.pending = Some((pass, 1));
        grabs.settle(false, state(0));
        assert_eq!(grabs.in_force, web);
        // the thread takes the answer when it finds no key, and then the key comes
        grabs.confirm(state(1));
        assert_eq!(grabs.active, pass);
        for (follows_the_table, expected) in [(false, web), (true, pass)] {
            grabs.settle(follows_the_table, state(1));
            assert_eq!(grabs.in_force, expected);
            // and only the first key that passes gives the keys back to the reader
            let capture = CaptureRequests::default();
            capture.bypass.store(true, Ordering::Release);
            grabs.announced = OperatingMode::PassThrough;
            capture.observe(grabs.passed_mode(), event(u32::from(b'h'), 43, false));
            let passed = capture.mode() != OperatingMode::PassThrough;
            assert_eq!(passed, follows_the_table);
        }
    }

    // Releases and modifiers leave the temporary table in place.
    #[test]
    fn pass_through_restores_the_latest_mode() {
        let capture = CaptureRequests::default();
        capture.bypass.store(true, Ordering::Release);
        let mut event = event(0xFFE1, 50, false);
        capture.observe(OperatingMode::PassThrough, event);
        assert_eq!(capture.mode(), OperatingMode::PassThrough);
        event.symbol = 0xFF08;
        event.released_resource = true;
        capture.observe(OperatingMode::PassThrough, event);
        assert_eq!(capture.mode(), OperatingMode::PassThrough);
        capture.requested.store(true, Ordering::Release);
        event.released_resource = false;
        capture.observe(OperatingMode::Focus, event);
        assert_eq!(capture.mode(), OperatingMode::PassThrough);
        capture.observe(OperatingMode::PassThrough, event);
        assert_eq!(capture.mode(), OperatingMode::Navigation);
    }
}
