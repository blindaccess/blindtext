//! Optional observational inventory of evdev keyboards, for the control plane.
//!
//! It does not read events, synchronize keys, capture or reinject. Opening, checking and retrying
//! may reserve memory and do I/O: they do not belong to the hot path. Observation starts before
//! scanning, to keep concurrent changes.

use std::os::fd::BorrowedFd;

use ffi_linux::{DeviceInput, Errno, IdentityInput, ObserverChangesInput, StateChangesInput};

mod contracts;
mod exploration;
mod inventory;
mod locks;
pub use locks::read_keyboard_locks;

pub use contracts::{
    CauseErrorMonitorKeyboards, CauseProblemKeyboard, ErrorMonitorKeyboards, IdentifierKeyboard,
    KeyboardDetected, MAX_ENTRIES_EXPLORED, MAX_KEYBOARDS_DETECTED, ProblemDetectionKeyboards,
    ReportDetectionKeyboards, StateExplorationKeyboards, ValidityKeyboard,
};
use inventory::Inventory;

/// Observation session; it owns one open FD for each known keyboard.
///
/// Identifiers belong to this instance. A removal and a reappearance at the same index generate a
/// removal and an addition with another generation. Lending the descriptor allows waiting in epoll
/// without consuming evdev events.
pub struct MonitorKeyboards {
    observer: ObserverChangesInput,
    inventory: Inventory<DeviceInput, IdentityInput>,
    pending_initial: Option<ReportDetectionKeyboards>,
}

impl MonitorKeyboards {
    /// Installs inotify before the initial inventory; its additions stay pending.
    ///
    /// # Errors
    /// Fails without leaving open FDs if it cannot install or check the observation, scan the
    /// directory, or respect the resource limits.
    pub fn open_resource() -> Result<Self, ErrorMonitorKeyboards> {
        let observer = ObserverChangesInput::open_resource().map_err(|error| {
            error_monitor(CauseErrorMonitorKeyboards::OpeningObserver(error), false)
        })?;
        let mut monitor = Self {
            observer,
            inventory: Inventory::new_item(),
            pending_initial: None,
        };
        monitor.pending_initial = Some(monitor.explore_control(false)?);
        Ok(monitor)
    }

    /// Delivers the initial additions first; then does at most one read.
    ///
    /// Only `Cambios` or `Desbordado` trigger a new scan. Localized errors require
    /// `reintentar_exploracion`, with no implicit loops. An overflow keeps the loss signal even if
    /// the scan fails.
    ///
    /// # Errors
    /// Observer failures and invalidation close all FDs. A scan failure keeps the previous
    /// inventory, marked as uncertain.
    pub fn inspect(&mut self) -> Result<ReportDetectionKeyboards, ErrorMonitorKeyboards> {
        if let Some(report) = self.pending_initial.take() {
            return Ok(report);
        }
        if self.descriptor().is_none() {
            return Err(error_monitor(CauseErrorMonitorKeyboards::ClosedItem, false));
        }
        let current_status = match self.observer.read_from() {
            Ok(current_status) => current_status,
            Err(error) => {
                return Err(self.complete(CauseErrorMonitorKeyboards::Observer(error), false));
            }
        };
        match current_status {
            StateChangesInput::Changes => self.explore_control(false),
            StateChangesInput::Overflowed => self.explore_control(true),
            StateChangesInput::Invalidated => {
                Err(self.complete(CauseErrorMonitorKeyboards::DirectoryInvalidated, false))
            }
            StateChangesInput::WithoutChanges | StateChangesInput::Halted => {
                Ok(ReportDetectionKeyboards::blank())
            }
        }
    }

    /// Explicitly retries an uncertain scan without reading inotify.
    ///
    /// Keeps and prepends the initial report if it has not been withdrawn yet.
    ///
    /// # Errors
    /// It has the same closing and keeping guarantees as `revisar`.
    pub fn retry_exploration(&mut self) -> Result<ReportDetectionKeyboards, ErrorMonitorKeyboards> {
        if self.descriptor().is_none() {
            return Err(error_monitor(CauseErrorMonitorKeyboards::ClosedItem, false));
        }
        let mut report = self.explore_control(false)?;
        if let Some(previous) = self.pending_initial.take() {
            report.prepend(previous);
        }
        Ok(report)
    }

    /// Lent inotify descriptor; it never exposes the retained evdev FDs.
    #[must_use]
    pub fn descriptor(&self) -> Option<BorrowedFd<'_>> {
        self.observer.descriptor()
    }

    /// Lent inventory, ordered by index, including its current certainty.
    pub fn keyboards(&self) -> impl ExactSizeIterator<Item = &KeyboardDetected> {
        self.inventory.queries()
    }

    /// Libera observador e inventario; llamadas repetidas no tienen efecto.
    pub fn shut(&mut self) {
        self.pending_initial = None;
        self.inventory.shut();
        self.observer.shut();
    }

    fn explore_control(
        &mut self,
        loss: bool,
    ) -> Result<ReportDetectionKeyboards, ErrorMonitorKeyboards> {
        self.check_directory(loss)?;
        let outcome = exploration::explore();
        // Even a failed traversal must check the anchor before publishing.
        self.check_directory(loss)?;
        let outcome = outcome.and_then(|observations| self.inventory.reconcile(observations, loss));
        outcome.map_err(|cause| {
            self.inventory.mark_uncertain();
            error_monitor(cause, loss)
        })
    }

    fn check_directory(&mut self, loss: bool) -> Result<(), ErrorMonitorKeyboards> {
        match self.observer.check_validity_directory() {
            Ok(true) => Ok(()),
            Ok(false) => Err(self.complete(CauseErrorMonitorKeyboards::DirectoryInvalidated, loss)),
            Err(error) => {
                let cause = CauseErrorMonitorKeyboards::FolderState(error);
                if matches!(error, Errno::NOENT | Errno::NOTDIR | Errno::LOOP) {
                    return Err(self.complete(cause, loss));
                }
                self.inventory.mark_uncertain();
                Err(error_monitor(cause, loss))
            }
        }
    }

    fn complete(&mut self, cause: CauseErrorMonitorKeyboards, loss: bool) -> ErrorMonitorKeyboards {
        self.shut();
        error_monitor(cause, loss)
    }
}

fn error_monitor(cause: CauseErrorMonitorKeyboards, loss_changes: bool) -> ErrorMonitorKeyboards {
    ErrorMonitorKeyboards {
        cause,
        loss_changes,
    }
}
