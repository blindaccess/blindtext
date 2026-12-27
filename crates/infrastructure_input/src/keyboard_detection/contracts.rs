//! Observational results: they contain neither events nor key state.

use std::error::Error;
use std::fmt::{Display, Formatter};

use ffi_linux::{Errno, ErrorChangesInput};

/// Bound on the descriptors retained by an inventory.
pub const MAX_KEYBOARDS_DETECTED: usize = 256;
/// Cota de entradas examinadas, incluidos nombres ajenos a `eventN`.
pub const MAX_ENTRIES_EXPLORED: usize = 4096;

/// Identity local to this monitor; the index alone never identifies a keyboard.
///
/// A new opening of the monitor starts another sequence. The generation is not reused nor reset to
/// zero within an instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdentifierKeyboard {
    pub item_index: u32,
    pub generation: u64,
}

/// Certainty of the last observation; uncertain does not mean disconnected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidityKeyboard {
    ConfirmedState,
    Unsure,
}

/// Borrowed query of the inventory, without access to the retained evdev descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyboardDetected {
    pub identifier: IdentifierKeyboard,
    pub validity: ValidityKeyboard,
}

/// Localized cause of an incomplete observation of `eventN`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CauseProblemKeyboard {
    AccessDenied(Errno),
    /// The name appeared in the traversal but disappeared when opened or queried.
    Race(Errno),
    Query(Errno),
}

/// Diagnostic for a specific index; requires an explicit retry by the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProblemDetectionKeyboards {
    pub item_index: u32,
    pub cause: CauseProblemKeyboard,
}

/// Scope of the scan performed in this report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateExplorationKeyboards {
    NoRequested,
    CompleteState,
    /// Hay nodos inciertos: llamar a `reintentar_exploracion` al decidir hacerlo.
    Unsure,
}

/// Confirmed changes and problems of a control operation.
///
/// `perdida_cambios` reports an inotify overflow: the additions and removals describe observable
/// survivors, not every transient device that was lost. The lists own their elements and may
/// reserve memory outside the hot path.
#[must_use]
#[derive(Debug)]
pub struct ReportDetectionKeyboards {
    pub registrations: Vec<IdentifierKeyboard>,
    pub removals: Vec<IdentifierKeyboard>,
    pub problems: Vec<ProblemDetectionKeyboards>,
    pub loss_changes: bool,
    pub exploration: StateExplorationKeyboards,
}

impl ReportDetectionKeyboards {
    pub(super) fn blank() -> Self {
        Self {
            registrations: Vec::new(),
            removals: Vec::new(),
            problems: Vec::new(),
            loss_changes: false,
            exploration: StateExplorationKeyboards::NoRequested,
        }
    }

    pub(super) fn prepend(&mut self, mut previous: Self) {
        previous.registrations.append(&mut self.registrations);
        previous.removals.append(&mut self.removals);
        previous.problems.append(&mut self.problems);
        self.registrations = previous.registrations;
        self.removals = previous.removals;
        self.problems = previous.problems;
        self.loss_changes |= previous.loss_changes;
    }
}

/// Global failures that prevent publishing a complete reconciliation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CauseErrorMonitorKeyboards {
    ClosedItem,
    OpeningObserver(Errno),
    Observer(ErrorChangesInput),
    FolderState(Errno),
    /// Terminal close: the inventory and the observer were released before returning.
    DirectoryInvalidated,
    LimitEntries,
    LimitKeyboards,
    GenerationsExhausted,
}

/// Failure with no hidden partial changes; it also keeps the overflow signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ErrorMonitorKeyboards {
    pub cause: CauseErrorMonitorKeyboards,
    pub loss_changes: bool,
}

impl Display for ErrorMonitorKeyboards {
    fn fmt(&self, value_format: &mut Formatter<'_>) -> std::fmt::Result {
        write!(value_format, "entrada.deteccion: {:?}", self.cause)
    }
}
impl Error for ErrorMonitorKeyboards {}
