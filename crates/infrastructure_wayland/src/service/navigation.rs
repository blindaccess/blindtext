//! Confirms web capture changes on the thread that owns the monitor.

use std::io;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use application_layer::{
    CutoffImmediate,
    reader_keys::{CAPS_LOCK, NUM_LOCK, idle_locks},
};
use domain::{KEY_SAY_ALL, KeyEvent, OperatingMode, SHORTCUTS_READER, ShortcutReader};
use ffi_linux::WaitEpoll;

use super::held_key::{HeldKey, KindGrab};
use super::{DetailEndInput, EndWork, ReasonEndInput, Resources, Shared, failure_system};
use crate::monitor::ReceivedKey;
use crate::pane::DURATION_WINDOW;
use crate::reader_grabs::KEYPAD_INSERT;
use crate::{ErrorMonitorKeyboard, MonitorKeyboard, StateShortcuts};

mod capture;
pub(super) use capture::CaptureRequests;

pub(super) const CONTROL_WAKE: u64 = 3;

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
    /// The place of the answer that confirmed the active table, among the keys.
    active_since: u64,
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

/// A held key repeats sooner than this. Later, it is a new press whose release was lost.
const LONGEST_PAUSE: Duration = Duration::from_secs(2);

// The last keys that are down, and when each one said something.
#[derive(Default)]
struct LastPress([Option<(u16, Instant)>; 8]);

impl LastPress {
    // Tell whether the key was already down.
    fn repeats(&mut self, event: KeyEvent, now: Instant) -> bool {
        let is_same =
            |held: &Option<(u16, Instant)>| held.is_some_and(|(code, _)| code == event.source_code);
        let previous = self.0.iter().position(is_same).and_then(|place| {
            let held = self.0[place].take();
            // the hole goes to the end, where the next key takes it
            self.0[place..].rotate_left(1);
            held
        });
        if event.released_resource {
            return false;
        }
        // the last one takes the first place, and the oldest one gives its own
        self.0.rotate_right(1);
        self.0[0] = Some((event.source_code, now));
        previous.is_some_and(|(_, last)| now.saturating_duration_since(last) < LONGEST_PAUSE)
    }
}

// The shortcuts of web navigation, which need no reader key.
fn web_shortcuts() -> impl Iterator<Item = &'static ShortcutReader> {
    SHORTCUTS_READER
        .iter()
        .filter(|shortcut| shortcut.operation_mode == OperatingMode::Navigation)
}

// Tell whether a key pressed alone moves the web cursor. With Control or Shift the compositor gives
// it to the application, which repeats it by itself.
pub(super) fn moves_web_cursor(symbol: u32, state: u32) -> bool {
    let state = state & !idle_locks(symbol);
    web_shortcuts().any(|shortcut| {
        (shortcut.symbol, shortcut.state_xkb) == (symbol, state)
            && shortcut.reader_command.accepts_repetition()
    })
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
            active_since: 0,
            in_force: Table::FIRST,
            previous: Table::FIRST,
            announced: OperatingMode::Focus,
            pending: None,
            held: HeldKey::default(),
            last_press: LastPress::default(),
        }
    }

    // Tell whether a held key repeats a command that answers only once.
    pub(super) fn already_answered(&mut self, event: KeyEvent, capture: &CaptureRequests) -> bool {
        let repeated = self.last_press.repeats(event, Instant::now());
        let with_reader = self.held.is_down();
        repeated
            && (with_reader || self.in_force.mode == OperatingMode::Navigation)
            && SHORTCUTS_READER
                .iter()
                .filter(|shortcut| (shortcut.mask != 0) == with_reader)
                .find(|shortcut| same_key(shortcut.symbol, event.symbol))
                .is_some_and(|shortcut| {
                    let goes_on = shortcut.reader_command.accepts_repetition()
                        || shortcut.symbol == KEY_SAY_ALL;
                    !(goes_on && capture.repeats(shortcut.symbol, !with_reader))
                })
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

    // The table that took the key. The one that lets it pass counts also before it is told, unless the
    // whole keyboard was still taken.
    fn passed_mode(&self, is_captured: bool) -> OperatingMode {
        if self.announced == OperatingMode::PassThrough || !is_captured {
            self.in_force.mode
        } else {
            self.announced
        }
    }

    // Take the table that waited for the compositor, once it has it. The place is the one of its last
    // answer.
    fn confirm(&mut self, state: StateShortcuts, place: u64) {
        if let Some((table, expected)) = self.pending
            && state.confirmed_items >= expected
        {
            self.previous = std::mem::replace(&mut self.active, table);
            self.active_since = place;
            self.pending = None;
        }
    }

    // Choose the table that took a key, by the place of both. The answer about a new one may have been
    // collected before a key that came earlier, even with another change already asked for.
    fn settle(&mut self, key: u64, state: StateShortcuts, place: u64) {
        if key >= place {
            self.confirm(state, place);
        }
        self.in_force = if key >= self.active_since {
            self.active
        } else {
            self.previous
        };
    }

    // Tell each mode once. The one that lets a key pass is not real while a reader key is held,
    // because that takes the whole keyboard, nor news once a key has used it.
    fn take_news(&mut self, is_captured: bool, wanted: OperatingMode) -> Option<OperatingMode> {
        let mode = self.active.mode;
        let is_void = mode == OperatingMode::PassThrough && (is_captured || wanted != mode);
        if mode == self.announced || is_void {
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
        self.confirm(state, monitor.last_confirmation());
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
            monitor
                .schedule_shortcuts(crate::shortcuts::Shortcuts::exact(modifiers, keys), start)?;
            self.pending = Some((requested, state.confirmed_items.saturating_add(1)));
        }
        self.in_force = self.active;
        Ok(())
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
            if let Some(active) = grabs.take_news(is_captured, shared.capture.mode()) {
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
        let place = self.monitor.last_confirmation();
        if let Some(grabs) = self.navigation_grabs.as_mut() {
            grabs.settle(key.after, self.monitor.state_shortcuts(), place);
        }
    }

    // The mode of a key for the user, who was told that one passes. A key from before the table that lets
    // it pass was still taken.
    pub(super) fn passed_mode(&self) -> OperatingMode {
        self.navigation_grabs
            .as_ref()
            .map_or(OperatingMode::Focus, |grabs| {
                let capture = self.monitor.state_control().capture;
                let held = grabs.held.captures();
                grabs.passed_mode(held || capture.goal || capture.confirmed_item)
            })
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
    fn event(symbol: u32, source_code: u16, released_resource: bool) -> KeyEvent {
        KeyEvent {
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
        let capture = CaptureRequests::default();
        let now = Instant::now();
        let insert = event(0xFF63, 118, false);
        grabs.held.observe(insert, Some(KindGrab::Modifier), now);
        assert!(!grabs.already_answered(insert, &capture));
        let sleep = event(u32::from(b'd'), 32, false);
        assert!(!grabs.already_answered(sleep, &capture));
        assert!(grabs.already_answered(sleep, &capture));
        assert!(!grabs.already_answered(event(u32::from(b'd'), 32, true), &capture));
        assert!(!grabs.already_answered(sleep, &capture));
        // the arrow of "say all" only goes on in a table
        let down = event(KEY_SAY_ALL, 116, false);
        assert!(!grabs.already_answered(down, &capture));
        assert!(grabs.already_answered(down, &capture));
        capture.table_arrows.store(true, Ordering::Release);
        assert!(!grabs.already_answered(down, &capture));
        let line = event(u32::from(b'9'), 10, false);
        assert!(!grabs.already_answered(line, &capture));
        assert!(!grabs.already_answered(line, &capture));
    }

    // Another key in the middle does not make a held command answer again.
    #[test]
    fn a_held_command_answers_once_although_another_key_comes() {
        let mut keys = LastPress::default();
        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        let sleep = event(u32::from(b'd'), 32, false);
        let (shift, released) = (event(0xFFE1, 50, false), event(0xFFE1, 50, true));
        assert!(!keys.repeats(event(0xFF63, 118, false), at(0)));
        assert!(!keys.repeats(sleep, at(10)));
        assert!(!keys.repeats(shift, at(300)) && !keys.repeats(released, at(400)));
        assert!(keys.repeats(sleep, at(500)));
        // however many times the other one is pressed
        for time in (600..1_400).step_by(100) {
            assert!(!keys.repeats(shift, at(time)) && !keys.repeats(released, at(time + 50)));
        }
        assert!(keys.repeats(sleep, at(1_500)));
        // a release that never came does not swallow the next press
        assert!(!keys.repeats(sleep, at(4_000)));
        assert!(!keys.repeats(event(u32::from(b'd'), 32, true), at(4_100)));
        assert!(!keys.repeats(sleep, at(4_200)));
    }

    // A key that passes before the reader was told uses the pass, and nobody is told later.
    #[test]
    fn a_quick_key_uses_the_pass() {
        let mut grabs = NavigationGrabs::new(&[0xFF63], &[]);
        grabs.active.mode = OperatingMode::PassThrough;
        grabs.in_force = grabs.active;
        let capture = CaptureRequests::default();
        capture.bypass.store(true, Ordering::Release);
        let letter = event(u32::from(b'h'), 43, false);
        // the whole keyboard was still taken, so the application did not get it
        capture.observe(grabs.passed_mode(true), letter);
        assert_eq!(capture.mode(), OperatingMode::PassThrough);
        capture.observe(grabs.passed_mode(false), letter);
        assert_eq!(capture.mode(), OperatingMode::Focus);
        assert_eq!(grabs.take_news(false, capture.mode()), None);
    }

    // Writing a held letter in an application is not a command.
    #[test]
    fn a_held_letter_of_the_application_goes_on() {
        let mut grabs = NavigationGrabs::new(&[0xFF63], &[]);
        let capture = CaptureRequests::default();
        let letter = event(u32::from(b'o'), 24, false);
        assert!(!grabs.already_answered(letter, &capture));
        assert!(!grabs.already_answered(letter, &capture));
        grabs.in_force.mode = OperatingMode::Navigation;
        assert!(grabs.already_answered(letter, &capture));
        assert!(moves_web_cursor(0xFF54, 0) && !moves_web_cursor(u32::from(b'o'), 0));
        // the locks change nothing, and the application repeats what it receives with Control
        assert!(moves_web_cursor(0xFF53, NUM_LOCK) && !moves_web_cursor(0xFF53, 0x4));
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
        grabs.confirm(state(0), 0);
        assert_eq!(grabs.take_news(true, table.mode), None);
        grabs.confirm(state(1), 1);
        assert_eq!(grabs.active, table);
        assert_eq!(grabs.take_news(true, table.mode), None);
        assert_eq!(grabs.announced, OperatingMode::Focus);
        assert_eq!(
            grabs.take_news(false, table.mode),
            Some(OperatingMode::PassThrough)
        );
        assert_eq!(grabs.take_news(false, table.mode), None);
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
        grabs.settle(4, state(0), 0);
        assert_eq!(grabs.in_force, web);
        // the answer came, and this key was before it
        grabs.settle(4, state(1), 5);
        assert_eq!(grabs.in_force, web);
        // the thread takes the answer when it finds no key, and then the key comes
        grabs.confirm(state(1), 5);
        assert_eq!(grabs.active, pass);
        for (key, expected) in [(4, web), (5, pass)] {
            grabs.settle(key, state(1), 5);
            assert_eq!(grabs.in_force, expected);
            // and only the first key that passes gives the keys back to the reader
            let capture = CaptureRequests::default();
            capture.bypass.store(true, Ordering::Release);
            grabs.announced = OperatingMode::PassThrough;
            capture.observe(grabs.passed_mode(true), event(u32::from(b'h'), 43, false));
            let passed = capture.mode() != OperatingMode::PassThrough;
            assert_eq!(passed, expected == pass);
        }
    }

    // The letter was written in the application, although the page and the next change were already
    // asked for when it was collected.
    #[test]
    fn another_change_does_not_move_an_earlier_key() {
        let mut grabs = NavigationGrabs::new(&[0xFF63], &[]);
        let state = |confirmed_items| StateShortcuts {
            limit_pending: None,
            in_flight: true,
            sent_items: 2,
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
        grabs.pending = Some((web, 1));
        grabs.confirm(state(1), 5);
        grabs.pending = Some((pass, 2));
        for (key, expected) in [(4, Table::FIRST), (5, web), (6, web)] {
            grabs.settle(key, state(1), 5);
            assert_eq!(grabs.in_force, expected);
        }
        // the answer to the second change does not move it either
        for (key, expected) in [(4, Table::FIRST), (7, web), (8, pass)] {
            grabs.settle(key, state(2), 8);
            assert_eq!(grabs.in_force, expected);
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
