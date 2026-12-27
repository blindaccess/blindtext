//! Follows the keyboards of the computer while the reader runs.

use ffi_linux::Errno;

use super::held::KeyChange;
use super::{ErrorKeyboardSet, KeyboardSet};
use crate::{CauseProblemKeyboard, ReportDetectionKeyboards};

impl KeyboardSet {
    /// Follows the keyboards that appear and disappear.
    pub(super) fn follow_inventory<E: From<ErrorKeyboardSet>>(
        &mut self,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        let report = self.inventory.inspect().map_err(ErrorKeyboardSet::from)?;
        self.is_exploring |= has_passing_problem(&report);
        self.follow_report(&report, decide)
    }

    /// Forgets the keyboards that left and leaves the new ones waiting.
    pub(super) fn follow_report<E: From<ErrorKeyboardSet>>(
        &mut self,
        report: &ReportDetectionKeyboards,
        decide: &mut impl FnMut(KeyChange) -> Result<bool, E>,
    ) -> Result<(), E> {
        for removed in &report.removals {
            let index = removed.item_index;
            self.waiting.retain(|waiting| *waiting != index);
            let position = self.captured.iter().position(|held| held.index == index);
            if let Some(position) = position {
                self.lose(position, decide)?;
            }
        }
        let added = report.registrations.iter().map(|added| added.item_index);
        self.waiting.extend(added);
        Ok(())
    }
}

/// Whether a device could not be asked for lack of a resource that comes back. A permission is told
/// by its folder, and other failures stay.
pub(super) fn has_passing_problem(report: &ReportDetectionKeyboards) -> bool {
    report.problems.iter().any(|problem| {
        let CauseProblemKeyboard::Query(error) = problem.cause else {
            return false;
        };
        matches!(
            error,
            Errno::MFILE | Errno::NFILE | Errno::NOMEM | Errno::INTR | Errno::AGAIN
        )
    })
}
