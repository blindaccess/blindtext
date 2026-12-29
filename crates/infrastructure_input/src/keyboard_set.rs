//! Captures every keyboard and returns to the applications the keys that nobody takes.
//!
//! The kernel releases every capture when the process ends, even if it ends badly.

use std::time::{Duration, Instant};

use ffi_linux::{
    Errno, ErrorEmptyingVirtual, ErrorReadingInput, EventInputRaw, MAX_EVENTS_INPUT, WaitEpoll,
};
use thiserror::Error;

use crate::{ErrorMonitorKeyboards, MonitorKeyboards, ReportDetectionKeyboards};

mod attempt;
mod following;
mod held;
mod output;
mod recovery;
mod terminal;

use attempt::{Attempt, OwnInput, capture, witness_of};
use following::has_passing_problem;
pub use held::KeyChange;
use held::{HeldKeys, Meaning, is_press, last_changes};
use output::Output;
use recovery::deliver_or_pay;
use terminal::Terminal;

/// Above every keyboard's token, which is its index.
const INVENTORY: u64 = 1 << 32;
const TERMINAL: u64 = INVENTORY + 1;
const LAST_CODE: u16 = 0x2FF;
/// Time for the compositor to find the virtual keyboard before it is the only one.
const SETTLING: Duration = Duration::from_millis(500);
/// Reads that empty a keyboard. Somebody may go on typing meanwhile.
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
    /// The keys that the applications saw go down in the keyboard itself, and whose release has to
    /// reach them even if the reader takes it.
    owed: Vec<u16>,
    /// Events were lost, and the keyboard could not tell yet which keys are down.
    is_unsure: bool,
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
    fn has_pending(&self) -> bool {
        let is_unsure = self.captured.iter().any(|keyboard| keyboard.is_unsure);
        !self.waiting.is_empty() || self.is_exploring || is_unsure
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
        self.settle_unsure(decide)?;
        // a question that fails again waits for the next attempt
        if self.is_exploring
            && let explored = self.inventory.retry_exploration()
            && let Some(report) = usable(explored, self.inventory.descriptor().is_some())?
        {
            self.is_exploring = has_passing_problem(&report);
            self.follow_report(&report, decide)?;
        }
        self.capture_waiting(epoll, decide)
    }

    /// Captures the keyboards that wait and are idle.
    fn capture_waiting<E: From<ErrorKeyboardSet>>(
        &mut self,
        epoll: &WaitEpoll,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        if !self.terminal.is_ours() {
            return Ok(());
        }
        for index in std::mem::take(&mut self.waiting) {
            match capture(index, self.output.sysname()) {
                Attempt::Captured(input, first) => {
                    epoll
                        .add_to_end(&input, u64::from(index), false)
                        .map_err(ErrorKeyboardSet::from)?;
                    self.captured.push(Captured {
                        index,
                        input,
                        held: HeldKeys::new(),
                        owed: Vec::new(),
                        is_unsure: false,
                    });
                    self.deliver_first(first, decide)?;
                }
                Attempt::GivenBack(first) => {
                    self.waiting.push(index);
                    self.pay_back(&first)?;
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
        if self.captured[position].is_unsure {
            return self.recover(position, &events[..length], decide);
        }
        self.apply(position, &events[..length], decide)
    }

    /// Follows the events of a keyboard in their order.
    fn apply<E: From<ErrorKeyboardSet>>(
        &mut self,
        position: usize,
        events: &[EventInputRaw],
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        for (offset, event) in events.iter().enumerate() {
            // Another person may be typing now, so the reader must not know this key.
            if is_press(*event) && !self.terminal.is_ours() {
                return self.suspend(Some((position, &events[offset..])), decide);
            }
            let keyboard = &mut self.captured[position];
            let meaning = keyboard.held.apply(*event);
            if self.is_held_elsewhere(position, meaning) {
                continue;
            }
            if meaning == Meaning::Lost {
                return self.recover(position, &events[offset + 1..], decide);
            }
            if let Err(error) = self.pass(position, meaning, decide) {
                self.give_back(position, &events[offset + 1..]);
                return Err(error);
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
                deliver_or_pay(&mut self.output, &mut keyboard.owed, change, decide)?;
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
            keyboard
                .input
                .close(witness_of(keyboard.index), &mut events);
            for (change, is_known) in last_changes(keyboard.held, &events) {
                let is_held = |other: &Captured| other.held.has(change.code);
                if !change.pressed && self.captured.iter().any(is_held) {
                    continue;
                }
                if is_known {
                    deliver_or_pay(&mut self.output, &mut keyboard.owed, change, decide)?;
                } else {
                    self.output.send(change.code, change.pressed)?;
                }
            }
        }
        Ok(())
    }
}

/// A failed question waits for the next attempt, unless it closed the inventory.
fn usable(
    explored: Result<ReportDetectionKeyboards, ErrorMonitorKeyboards>,
    is_open: bool,
) -> Result<Option<ReportDetectionKeyboards>, ErrorKeyboardSet> {
    match explored {
        Ok(report) => Ok(Some(report)),
        Err(_) if is_open => Ok(None),
        Err(error) => Err(error.into()),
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

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::CauseErrorMonitorKeyboards;

    // Without its descriptor the inventory cannot tell of new keyboards, so the service must end.
    #[test]
    fn a_failure_that_closes_the_inventory_is_told() {
        let failed = || {
            Err(ErrorMonitorKeyboards {
                cause: CauseErrorMonitorKeyboards::DirectoryInvalidated,
                loss_changes: false,
            })
        };
        assert!(matches!(usable(failed(), true), Ok(None)));
        assert!(matches!(
            usable(failed(), false),
            Err(ErrorKeyboardSet::Inventory(_))
        ));
    }
}
