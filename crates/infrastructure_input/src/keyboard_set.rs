//! Captures every keyboard and returns to the applications the keys that nobody takes.
//!
//! The kernel releases every capture when the process ends, even if it ends badly.

use std::time::{Duration, Instant};

use ffi_linux::{
    DeviceInput, Errno, ErrorEmptyingVirtual, ErrorReadingInput, EventInputRaw, MAX_EVENTS_INPUT,
    WaitEpoll,
};
use thiserror::Error;

use crate::{ErrorMonitorKeyboards, MonitorKeyboards};

mod attempt;
mod following;
mod held;
mod output;
mod terminal;

use attempt::{Attempt, OwnInput, capture};
use following::has_passing_problem;
pub use held::KeyChange;
use held::{HeldKeys, Meaning, is_press, last_changes};
use output::Output;
use terminal::Terminal;

/// Above every keyboard's token, which is its index.
const INVENTORY: u64 = 1 << 32;
const TERMINAL: u64 = INVENTORY + 1;
const LAST_CODE: u16 = 0x2FF;
/// Time for the compositor to find the virtual keyboard before it is the only one.
const SETTLING: Duration = Duration::from_millis(500);
/// Reads of a keyboard that is about to be freed. Somebody may go on typing meanwhile.
const LAST_READS: usize = 16;
/// Time between attempts with a keyboard that is in use.
const RETRY: Duration = Duration::from_millis(500);

/// Why the keyboards cannot be captured.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ErrorKeyboardSet {
    #[error("keyboard_set.inventory")]
    Inventory(#[from] ErrorMonitorKeyboards),
    #[error("keyboard_set.no_readable_keyboard")]
    NoKeyboard,
    #[error("keyboard_set.no_virtual_terminal")]
    NoTerminal,
    #[error("keyboard_set.system")]
    System(#[from] Errno),
    #[error("keyboard_set.output: {0:?}")]
    Output(ErrorEmptyingVirtual),
}

/// One keyboard that only this process reads.
struct Captured {
    index: u32,
    input: OwnInput,
    held: HeldKeys,
}

/// The captured keyboards and the virtual one that replaces them.
pub struct KeyboardSet {
    inventory: MonitorKeyboards,
    output: Output,
    terminal: Terminal,
    captured: Vec<Captured>,
    waiting: Vec<u32>,
    /// A device could not be asked for a moment, and nothing else will tell when it can.
    is_exploring: bool,
    next_attempt: Instant,
}

impl KeyboardSet {
    /// Creates the virtual keyboard; the captures start later, in [`Self::retry`].
    ///
    /// # Errors
    /// The user cannot read any keyboard or write to `uinput`, or has no virtual terminal.
    pub fn open(epoll: &WaitEpoll) -> Result<Self, ErrorKeyboardSet> {
        let mut inventory = MonitorKeyboards::open_resource()?;
        let report = inventory.inspect()?;
        let is_exploring = has_passing_problem(&report);
        let found = report.registrations;
        if found.is_empty() && !is_exploring {
            return Err(ErrorKeyboardSet::NoKeyboard);
        }
        let terminal = Terminal::open().map_err(|_| ErrorKeyboardSet::NoTerminal)?;
        let output = Output::create()?;
        if let Some(descriptor) = inventory.descriptor() {
            epoll.add_to_end(descriptor, INVENTORY, false)?;
        }
        // Without this notice the change is only seen with the first key of the other terminal.
        let _ = epoll.add_attribute(terminal.changes(), TERMINAL);
        Ok(Self {
            inventory,
            output,
            terminal,
            captured: Vec::with_capacity(found.len()),
            waiting: found.iter().map(|keyboard| keyboard.item_index).collect(),
            is_exploring,
            next_attempt: Instant::now() + SETTLING,
        })
    }

    /// Whether this process reads at least one keyboard now.
    #[must_use]
    pub const fn has_captured(&self) -> bool {
        !self.captured.is_empty()
    }

    /// Longest wait before calling [`Self::retry`] again; none when nothing is waiting.
    #[must_use]
    pub fn deadline(&self) -> Option<Duration> {
        let remaining = self.next_attempt.saturating_duration_since(Instant::now());
        self.has_pending().then_some(remaining)
    }

    /// Whether a keyboard waits for another attempt, or its device for another question.
    const fn has_pending(&self) -> bool {
        !self.waiting.is_empty() || self.is_exploring
    }

    /// Taps a key without meaning, only while this user's terminal is visible.
    ///
    /// After another terminal, some compositors give the keyboard back with the first key, and
    /// that key is lost.
    ///
    /// # Errors
    /// The virtual keyboard failed.
    pub fn wake_compositor(&mut self) -> Result<(), ErrorKeyboardSet> {
        if self.terminal.is_ours() {
            self.output.tap_without_meaning()?;
        }
        Ok(())
    }

    /// Captures the keyboards that are idle, only while this user's terminal is visible.
    ///
    /// # Errors
    /// The new descriptor cannot be watched, or `decide` failed with a key that a lost keyboard held.
    pub fn retry<E: From<ErrorKeyboardSet>>(
        &mut self,
        epoll: &WaitEpoll,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        if !self.has_pending() || Instant::now() < self.next_attempt {
            return Ok(());
        }
        self.next_attempt = Instant::now() + RETRY;
        // a question that fails again waits for the next attempt
        if self.is_exploring
            && let Ok(report) = self.inventory.retry_exploration()
        {
            self.is_exploring = has_passing_problem(&report);
            self.follow_report(&report, decide)?;
        }
        Ok(self.capture_waiting(epoll)?)
    }

    /// Captures the keyboards that wait and are idle.
    fn capture_waiting(&mut self, epoll: &WaitEpoll) -> Result<(), ErrorKeyboardSet> {
        if !self.terminal.is_ours() {
            return Ok(());
        }
        for index in std::mem::take(&mut self.waiting) {
            match capture(index, self.output.sysname()) {
                Attempt::Captured(input) => {
                    epoll.add_to_end(&input, u64::from(index), false)?;
                    let held = HeldKeys::new();
                    self.captured.push(Captured { index, input, held });
                }
                Attempt::InUse => self.waiting.push(index),
                Attempt::Unsuitable => {}
            }
        }
        Ok(())
    }

    /// Reads whatever a token announced; `decide` says whether the application gets each key.
    ///
    /// # Errors
    /// The inventory or the virtual keyboard failed, or `decide` did.
    pub fn attend<E: From<ErrorKeyboardSet>>(
        &mut self,
        token: u64,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        if token == INVENTORY {
            return self.follow_inventory(decide);
        }
        if token == TERMINAL {
            return self.follow_terminal(decide);
        }
        let position = self
            .captured
            .iter()
            .position(|keyboard| u64::from(keyboard.index) == token);
        position.map_or(Ok(()), |position| self.read(position, decide))
    }

    /// Reads one batch from a keyboard.
    fn read<E: From<ErrorKeyboardSet>>(
        &mut self,
        position: usize,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        let mut events = [EventInputRaw::default(); MAX_EVENTS_INPUT];
        let length = match self.captured[position].input.read_from(&mut events) {
            Ok(length) => length,
            Err(ErrorReadingInput::Platform(Errno::AGAIN | Errno::INTR)) => return Ok(()),
            Err(_) => return self.lose(position, decide),
        };
        for (offset, event) in events[..length].iter().enumerate() {
            // Another person may be typing now, so the reader must not know this key.
            if is_press(*event) && !self.terminal.is_ours() {
                return self.suspend(Some((position, &events[offset..length])), decide);
            }
            let keyboard = &mut self.captured[position];
            let meaning = keyboard.held.apply(*event);
            if self.is_held_elsewhere(position, meaning) {
                continue;
            }
            let passed = if meaning == Meaning::Lost {
                self.release_absent(position, decide)
            } else {
                pass(&mut self.output, meaning, decide)
            };
            if let Err(error) = passed {
                self.give_back(position, &events[offset + 1..length]);
                return Err(error);
            }
        }
        Ok(())
    }

    /// Releases the keys that went up while the kernel lost their events.
    fn release_absent<E: From<ErrorKeyboardSet>>(
        &mut self,
        position: usize,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        let keyboard = &mut self.captured[position];
        let down = keys_down(keyboard.index);
        let is_down = |code| down.as_ref().is_some_and(|keys| keys.is_pressed(code));
        for change in keyboard.held.release_absent(is_down) {
            if !self.is_held_elsewhere(position, Meaning::Change(change)) {
                deliver(&mut self.output, change, decide)?;
            }
        }
        Ok(())
    }

    /// Whether another keyboard holds the same key, which is then down until both release it.
    fn is_held_elsewhere(&self, position: usize, meaning: Meaning) -> bool {
        let Meaning::Change(change) = meaning else {
            return false;
        };
        let others = self.captured.iter().enumerate();
        others
            .filter(|(other, _)| *other != position)
            .any(|(_, keyboard)| keyboard.held.has(change.code))
    }

    /// Gives the applications the rest of what was read when the reader can no longer take keys.
    fn give_back(&mut self, position: usize, unread: &[EventInputRaw]) {
        for event in unread {
            let meaning = self.captured[position].held.apply(*event);
            if let Meaning::Change(change) = meaning
                && !change.repeated
            {
                let _ = self.output.send(change.code, change.pressed);
            }
        }
    }

    /// Forgets a keyboard and releases the keys that it held.
    fn lose<E: From<ErrorKeyboardSet>>(
        &mut self,
        position: usize,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        let mut keyboard = self.captured.swap_remove(position);
        for change in keyboard.held.release_all() {
            let is_held = |other: &Captured| other.held.has(change.code);
            if !self.captured.iter().any(is_held) {
                deliver(&mut self.output, change, decide)?;
            }
        }
        Ok(())
    }

    /// Frees every keyboard as soon as another terminal is visible, before anyone types in it.
    fn follow_terminal<E: From<ErrorKeyboardSet>>(
        &mut self,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        if self.terminal.is_ours() {
            return Ok(());
        }
        self.suspend(None, decide)
    }

    /// Frees every keyboard and gives what they still had to the visible session. The reader only
    /// hears of the keys that it knew.
    fn suspend<E: From<ErrorKeyboardSet>>(
        &mut self,
        unread: Option<(usize, &[EventInputRaw])>,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        while let Some(mut keyboard) = self.captured.pop() {
            self.waiting.push(keyboard.index);
            let position = self.captured.len();
            let read = unread.filter(|(reading, _)| *reading == position);
            let mut events = read.map_or_else(Vec::new, |(_, events)| events.to_vec());
            read_the_rest(&mut keyboard.input, &mut events);
            for (change, is_known) in last_changes(keyboard.held, &events) {
                let is_held = |other: &Captured| other.held.has(change.code);
                if !change.pressed && self.captured.iter().any(is_held) {
                    continue;
                }
                if is_known {
                    deliver(&mut self.output, change, decide)?;
                } else {
                    self.output.send(change.code, change.pressed)?;
                }
            }
        }
        Ok(())
    }
}

/// Adds what a keyboard still has. It is captured, so nobody else received those keys.
fn read_the_rest(input: &mut OwnInput, events: &mut Vec<EventInputRaw>) {
    let mut batch = [EventInputRaw::default(); MAX_EVENTS_INPUT];
    for _ in 0..LAST_READS {
        match input.read_from(&mut batch) {
            Ok(length) if length > 0 => events.extend_from_slice(&batch[..length]),
            _ => return,
        }
    }
}

/// Gives the applications a turn of a wheel, or the key that nobody takes.
fn pass<E: From<ErrorKeyboardSet>>(
    output: &mut Output,
    meaning: Meaning,
    decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
) -> Result<(), E> {
    match meaning {
        Meaning::Change(change) => deliver(output, change, decide),
        Meaning::Turn { wheel, amount } => Ok(output.turn(wheel, amount)?),
        Meaning::Lost | Meaning::Nothing => Ok(()),
    }
}

/// Asks who gets a key and returns it to the applications if nobody took it.
fn deliver<E: From<ErrorKeyboardSet>>(
    output: &mut Output,
    change: KeyChange,
    decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
) -> Result<(), E> {
    let decision = decide(change);
    // The compositor repeats by itself what it received. If the reader fails, nobody took the key.
    if !change.repeated && *decision.as_ref().unwrap_or(&true) {
        output.send(change.code, change.pressed)?;
    }
    decision.map(|_| ())
}

/// Asks for the keys that are down through another opening of the keyboard: the question would
/// take from the captured one the keys that wait to be read.
fn keys_down(index: u32) -> Option<ffi_linux::StateKeysInput> {
    let device = DeviceInput::open_resource(index).ok()?;
    device.synchronize_state_keys().ok()
}
