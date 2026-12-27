//! Contracts of the reinjection, with no open resources or transport state.

use std::error::Error;
use std::fmt::{Display, Formatter};

use ffi_linux::{Errno, ErrorEmptyingVirtual, ErrorReadingInput};

use super::{AMOUNT_KEYS, MAX_CODE};

/// Fixed set of evdev codes consumed by the reader, not translated to symbols.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyReinjection {
    pub(super) of_reader: [bool; AMOUNT_KEYS],
}

impl PolicyReinjection {
    /// Prepares the policy outside the fast path; an empty list lets everything through.
    ///
    /// # Errors
    /// Rejects codes outside 1..=767 and duplicates, without modifying another policy.
    pub fn new_instance(codes_reader: &[u16]) -> Result<Self, ErrorReinjection> {
        let mut of_reader = [false; AMOUNT_KEYS];
        for &source_code in codes_reader {
            if !(1..=MAX_CODE).contains(&source_code) || of_reader[usize::from(source_code)] {
                return Err(ErrorReinjection::CodePolicyInvalid { source_code });
            }
            of_reader[usize::from(source_code)] = true;
        }
        Ok(Self { of_reader })
    }
}

/// Result of a turn; the caller sets the deadline and the waiting strategy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressReinjection {
    /// Events were read, filtered, or finished being sent.
    IAdvanced,
    /// evdev returned EAGAIN. Reading can be awaited outside the engine.
    WithoutData,
    /// uinput keeps a suffix. Retry in another turn, with an external budget.
    OutputPending,
    /// A read was interrupted; no event in the buffer was lost.
    Halted,
}

/// Terminal error: the engine removes the destination and releases the capture before returning it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorReinjection {
    /// Duplicate policy, or one outside the admitted range.
    CodePolicyInvalid { source_code: u16 },
    /// The source does not meet evdev's full-keyboard detection.
    SourceNoIsKeyboard,
    /// The destination does not announce a key of the source.
    DestinationIncomplete { source_code: u16 },
    /// The output received already has a foreign report pending.
    OutputWithDataPending,
    /// It is not possible to continue after `SYN_DROPPED`.
    StreamLost,
    /// This transport only supports `EV_KEY`, `SYN_REPORT`, `MSC_SCAN` and LED/REP control.
    EventNoAdmitted { value_type: u16, source_code: u16 },
    /// Code, value or keypress sequence outside the contract.
    KeyInvalidates { source_code: u16, input_value: i32 },
    /// Permanent error or end of evdev.
    Reading(ErrorReadingInput),
    /// The output rejected a key that was already classified.
    Queued(Errno),
    /// Permanent error of uinput.
    Writing(ErrorEmptyingVirtual),
    /// An attempt was made to advance after closing or after a terminal error.
    ClosedItem,
}

impl Display for ErrorReinjection {
    fn fmt(&self, value_format: &mut Formatter<'_>) -> std::fmt::Result {
        // Technical diagnostic; the interface texts correspond to messages.
        write!(value_format, "entrada.reinyeccion: {self:?}")
    }
}

impl Error for ErrorReinjection {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Reading(error) => Some(error),
            Self::Queued(error) => Some(error),
            Self::Writing(error) => Some(error),
            _ => None,
        }
    }
}
