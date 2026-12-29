//! Which question about a notice comes after each answer.

use super::{RequestNotification, Step};
use application_layer::queries::AccessibleNotice;

/// Advances through the nodes in the order the provider exposes.
pub(super) fn next_step(
    pending: &mut RequestNotification,
    step: Step,
    valid: bool,
) -> Option<Step> {
    let is_root = pending.next == 0;
    match step {
        Step::Role if valid && is_root => Some(after_root(pending.notice)),
        Step::Role | Step::Relations if valid => Some(Step::Name),
        Step::Role | Step::Relations if is_root => None,
        Step::Name => Some(Step::Children),
        // A part that cannot be read is left out with all that it has inside.
        Step::Role | Step::Relations | Step::Children => {
            pending.next += 1;
            (pending.next < pending.length).then_some(Step::Role)
        }
    }
}

// What the root of each kind of notice is asked once its role is the expected one.
const fn after_root(notice: AccessibleNotice) -> Step {
    match notice {
        AccessibleNotice::Popup => Step::Relations,
        AccessibleNotice::LegacyNotification => Step::Children,
        _ => Step::Name,
    }
}
