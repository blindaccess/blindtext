//! Bounded transport between an evdev capture and a virtual keyboard of our own.
//!
//! It does not determine commands or layouts. The fixed policy identifies the reader's codes; each
//! keypress keeps its destination until release.

use std::os::fd::{AsFd, BorrowedFd};

use ffi_linux::{
    CaptureInput, Errno, ErrorEmptyingVirtual, ErrorReadingInput, EventInputRaw, KeyboardVirtual,
    MAX_EVENTS_INPUT, ResultEmptyingVirtual, StateKeyVirtual,
};

const MAX_CODE: u16 = 0x2ff;
const AMOUNT_KEYS: usize = MAX_CODE as usize + 1;

mod contracts;

pub use contracts::{ErrorReinjection, PolicyReinjection, ProgressReinjection};

/// Engine owning a capture and its output, with no internal thread or wait.
///
/// Removing the virtual device is the closing policy, even with a held key or a partial report. It
/// does not promise a release observed by all consumers, nor a state handover to the physical
/// keyboard.
#[derive(Debug)]
pub struct ReinjectorKeyboard {
    engine: Engine<CaptureInput, KeyboardVirtual>,
}

impl ReinjectorKeyboard {
    /// Composes its own resources over a source known to be initially at rest.
    ///
    /// The caller must guarantee that the source has no prior keypresses or pending earlier events,
    /// and that it differs from the destination. For now that contract is proven only with our own
    /// virtual keyboards; an empty queue does not prove physical rest. Do not use it to activate a
    /// physical keyboard until the query and the coherent handover of its state are implemented.
    ///
    /// The destination must also be new and at rest. The output must declare all the keys of the
    /// source. Each forwarded `EV_KEY` carries a new `SYN_REPORT`: it keeps order, not the original
    /// packets or timestamps. It adds no automatic repeat.
    ///
    /// # Errors
    /// Rejects sources that are not full keyboards, and outputs that are incomplete or have a
    /// previous report pending. In both cases it removes the output and closes the capture it
    /// received.
    pub fn from_source_in_idle(
        input_entry: CaptureInput,
        output_result: KeyboardVirtual,
        policy: PolicyReinjection,
    ) -> Result<Self, ErrorReinjection> {
        let resources = Resources {
            output_result,
            input_entry,
        };
        if resources.output_result.has_pending() {
            return Err(ErrorReinjection::OutputWithDataPending);
        }
        if !resources.input_entry.capabilities().is_keyboard() {
            return Err(ErrorReinjection::SourceNoIsKeyboard);
        }
        for source_code in 1..=MAX_CODE {
            if resources
                .input_entry
                .capabilities()
                .supports_key(source_code)
                && !resources.output_result.supports_key(source_code)
            {
                return Err(ErrorReinjection::DestinationIncomplete { source_code });
            }
        }
        Ok(Self {
            engine: Engine::new_item(resources, policy),
        })
    }

    /// Executes at most one read or one write, without reserving or blocking.
    ///
    /// Keeps up to 64 events and one pending output report. It does not read or classify another
    /// key while bytes remain to write. EAGAIN/EINTR return control without retries. uinput always
    /// announces writability in poll: the caller must bound its retries instead of looping.
    ///
    /// # Errors
    /// Any loss of the stream, invalid sequence or permanent error terminates the engine and
    /// removes its resources. It does not recover from `SYN_DROPPED` nor reset states.
    pub fn move_ahead(&mut self) -> Result<ProgressReinjection, ErrorReinjection> {
        self.engine.move_ahead()
    }

    /// Borrowed descriptor to wait for reads in the external loop.
    ///
    /// Returns None after closing. The borrow does not transfer the capture; duplicating the
    /// descriptor externally is outside the closing guarantee.
    #[must_use]
    pub fn descriptor_input(&self) -> Option<BorrowedFd<'_>> {
        self.engine
            .resources
            .as_ref()
            .map(|resources| resources.input_entry.as_fd())
    }

    /// Removes the output and then releases the capture. It is idempotent and does not drain
    /// queues.
    pub fn shut(&mut self) {
        self.engine.shut();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Destination {
    #[default]
    Free,
    Reader,
    ApplicationInstance,
}

#[derive(Debug)]
struct Filter {
    policy: PolicyReinjection,
    pressed_keys: [Destination; AMOUNT_KEYS],
}

impl Filter {
    fn new_item(policy: PolicyReinjection) -> Self {
        Self {
            policy,
            pressed_keys: [Destination::Free; AMOUNT_KEYS],
        }
    }

    fn execute_processing(
        &mut self,
        input_event: EventInputRaw,
    ) -> Result<Option<(u16, StateKeyVirtual)>, ErrorReinjection> {
        match (input_event.value_type, input_event.source_code) {
            (0, 3) => return Err(ErrorReinjection::StreamLost), // SYN_DROPPED.
            (0, 0) | (4, 4) | (17 | 20, _) => return Ok(None),  // SYN_REPORT, MSC_SCAN.
            (1, 1..=MAX_CODE) => {}
            _ => {
                return Err(ErrorReinjection::EventNoAdmitted {
                    value_type: input_event.value_type,
                    source_code: input_event.source_code,
                });
            }
        }
        self.process_key(input_event)
    }

    fn process_key(
        &mut self,
        input_event: EventInputRaw,
    ) -> Result<Option<(u16, StateKeyVirtual)>, ErrorReinjection> {
        let item_index = usize::from(input_event.source_code);
        let previous = self.pressed_keys[item_index];
        let (destination, current_status, following) = match (input_event.input_value, previous) {
            (1, Destination::Free) => {
                let destination = if self.policy.of_reader[item_index] {
                    Destination::Reader
                } else {
                    Destination::ApplicationInstance
                };
                (destination, StateKeyVirtual::PressedKey, destination)
            }
            (2, Destination::Reader | Destination::ApplicationInstance) => {
                (previous, StateKeyVirtual::Repeated, previous)
            }
            (0, Destination::Reader | Destination::ApplicationInstance) => (
                previous,
                StateKeyVirtual::ReleasedResource,
                Destination::Free,
            ),
            _ => {
                return Err(ErrorReinjection::KeyInvalidates {
                    source_code: input_event.source_code,
                    input_value: input_event.input_value,
                });
            }
        };
        self.pressed_keys[item_index] = following;
        Ok((destination == Destination::ApplicationInstance)
            .then_some((input_event.source_code, current_status)))
    }
}

trait Input {
    fn read_from(&mut self, destination: &mut [EventInputRaw]) -> Result<usize, ErrorReadingInput>;
}

impl Input for CaptureInput {
    fn read_from(&mut self, destination: &mut [EventInputRaw]) -> Result<usize, ErrorReadingInput> {
        self.read_from(destination)
    }
}

trait Output {
    fn enqueue(&mut self, source_code: u16, current_status: StateKeyVirtual) -> Result<(), Errno>;
    fn clear_out(&mut self) -> Result<ResultEmptyingVirtual, ErrorEmptyingVirtual>;
    fn has_pending(&self) -> bool;
}

impl Output for KeyboardVirtual {
    fn enqueue(&mut self, source_code: u16, current_status: StateKeyVirtual) -> Result<(), Errno> {
        self.enqueue_key(source_code, current_status)
    }
    fn clear_out(&mut self) -> Result<ResultEmptyingVirtual, ErrorEmptyingVirtual> {
        self.empty_pending()
    }
    fn has_pending(&self) -> bool {
        self.has_pending()
    }
}

// The order of the fields removes the destination before returning the source to others.
#[derive(Debug)]
struct Resources<E, S> {
    output_result: S,
    input_entry: E,
}

#[derive(Debug)]
struct Engine<E, S> {
    resources: Option<Resources<E, S>>,
    predicate: Filter,
    events: [EventInputRaw; MAX_EVENTS_INPUT],
    used: usize,
    following: usize,
}

impl<E: Input, S: Output> Engine<E, S> {
    fn new_item(resources: Resources<E, S>, policy: PolicyReinjection) -> Self {
        Self {
            resources: Some(resources),
            predicate: Filter::new_item(policy),
            events: [EventInputRaw::default(); MAX_EVENTS_INPUT],
            used: 0,
            following: 0,
        }
    }

    fn move_ahead(&mut self) -> Result<ProgressReinjection, ErrorReinjection> {
        let outcome = self.turn();
        if outcome.is_err() {
            self.shut();
        }
        outcome
    }

    fn turn(&mut self) -> Result<ProgressReinjection, ErrorReinjection> {
        let resources = self
            .resources
            .as_mut()
            .ok_or(ErrorReinjection::ClosedItem)?;
        if resources.output_result.has_pending() {
            return empty_output(&mut resources.output_result);
        }
        if self.following == self.used {
            return self.read_batch();
        }
        while self.following < self.used {
            let input_event = self.events[self.following];
            self.following += 1;
            if let Some((source_code, current_status)) =
                self.predicate.execute_processing(input_event)?
            {
                resources
                    .output_result
                    .enqueue(source_code, current_status)
                    .map_err(ErrorReinjection::Queued)?;
                break;
            }
        }
        Ok(ProgressReinjection::IAdvanced)
    }

    fn read_batch(&mut self) -> Result<ProgressReinjection, ErrorReinjection> {
        let resources = self
            .resources
            .as_mut()
            .ok_or(ErrorReinjection::ClosedItem)?;
        match resources.input_entry.read_from(&mut self.events) {
            Ok(used) => {
                self.used = used;
                self.following = 0;
                Ok(ProgressReinjection::IAdvanced)
            }
            Err(ErrorReadingInput::Platform(Errno::AGAIN)) => Ok(ProgressReinjection::WithoutData),
            Err(ErrorReadingInput::Platform(Errno::INTR)) => Ok(ProgressReinjection::Halted),
            Err(error) => Err(ErrorReinjection::Reading(error)),
        }
    }

    fn shut(&mut self) {
        // Removes the device even if a keypress arrived before SYN_REPORT.
        drop(self.resources.take());
    }
}

fn empty_output(output_result: &mut impl Output) -> Result<ProgressReinjection, ErrorReinjection> {
    match output_result.clear_out() {
        Ok(ResultEmptyingVirtual::CompleteItem) => Ok(ProgressReinjection::IAdvanced),
        Ok(ResultEmptyingVirtual::Pending)
        | Err(ErrorEmptyingVirtual::Platform(Errno::AGAIN | Errno::INTR)) => {
            Ok(ProgressReinjection::OutputPending)
        }
        Err(error) => Err(ErrorReinjection::Writing(error)),
    }
}

#[cfg(test)]
mod test_suite;
