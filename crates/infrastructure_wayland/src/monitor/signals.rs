//! The callback of the loop: keys and changes of owner.

use std::sync::OnceLock;

use super::ReceivedKey;
use super::failures::{ErrorReceptionMonitor, ErrorShutdownMonitor, FailureReceptionMonitor};
use super::owner_names::{ChangeOwnerInline, NameUniqueInline};
use crate::chords::ExplicitChords;
use crate::keyboard;
use concurrency::{ErrorSending, Producer};
use infrastructure_dbus::{AnswerCount, MessageText, decode_change_owner};

pub(super) const NAME_MANAGER: &str = "org.freedesktop.a11y.Manager";

#[derive(Default)]
pub(super) struct StateMonitor {
    pub(super) own_service: bool,
    pub(super) explicit_chords: ExplicitChords,
    pub(super) answers: OnceLock<AnswerCount>,
    pub(super) asset_owner: OnceLock<NameUniqueInline>,
    // Only the callback writes; get does not block and set has no other writer.
    pub(super) error: OnceLock<FailureReceptionMonitor>,
}

impl StateMonitor {
    pub(super) fn served_by(own_service: bool) -> Self {
        Self {
            own_service,
            ..Self::default()
        }
    }

    pub(super) fn fail_operation(
        &self,
        failure: &ErrorReceptionMonitor,
        shut: impl FnOnce() -> std::io::Result<()>,
    ) {
        // Sole writer: asks for the shutdown, then publishes the failure and the result together.
        // It does not wait for the peer nor join the thread: the loop sees the end and the control
        // joins it.
        let close_out = shut().err().map(ErrorShutdownMonitor::from);
        let _ = self.error.set(FailureReceptionMonitor {
            failure: *failure,
            close_out,
        });
    }
}

/// The failure that a change of owner of the manager is, or that a malformed one is.
pub(super) fn failure_of_owner(correspondence: &MessageText<'_>) -> Option<ErrorReceptionMonitor> {
    match decode_change_owner(correspondence) {
        Ok(Some(change_event)) if change_event.object_name == NAME_MANAGER => {
            Some(match ChangeOwnerInline::from(change_event) {
                Ok(change_event) => ErrorReceptionMonitor::ChangeOwner(change_event),
                Err(error) => ErrorReceptionMonitor::NameOwner(error),
            })
        }
        Err(error) => Some(ErrorReceptionMonitor::Proprietor(error)),
        _ => None,
    }
}

pub(super) fn process_signal(
    correspondence: &MessageText<'_>,
    current_status: &StateMonitor,
    events: &mut Producer<ReceivedKey>,
    shut: impl FnOnce() -> std::io::Result<()>,
) {
    if current_status.error.get().is_some() {
        return;
    }
    if let Some(failure) = failure_of_owner(correspondence) {
        current_status.fail_operation(&failure, shut);
        return;
    }
    let Some(asset_owner) = current_status.asset_owner.get() else {
        return;
    };
    match keyboard::decode_message(correspondence, asset_owner.spoken_text()) {
        Ok(Some(input_event)) => {
            let key = ReceivedKey::new(input_event, current_status);
            if let Err(error) = events.transmit_message(key) {
                let failure = match error {
                    ErrorSending::Filled(_) => ErrorReceptionMonitor::Overflowed,
                    ErrorSending::ConsumerClosed(_) => ErrorReceptionMonitor::ReceiverClosed,
                };
                current_status.fail_operation(&failure, shut);
            }
        }
        Ok(None) => {}
        Err(error) => {
            current_status.fail_operation(&ErrorReceptionMonitor::EventValue(error), shut);
        }
    }
}

// The loop's callback remains the only writer of the reception failure.
pub(super) fn process_signal_with_notice(
    correspondence: &MessageText<'_>,
    current_status: &StateMonitor,
    events: &mut Producer<ReceivedKey>,
    mut shut: impl FnMut() -> std::io::Result<()>,
    notify: &mut impl FnMut() -> std::io::Result<()>,
) {
    process_signal(correspondence, current_status, events, &mut shut);
    if let Err(error) = notify()
        && current_status.error.get().is_none()
    {
        current_status.fail_operation(&ErrorReceptionMonitor::Notice(error.into()), shut);
    }
}
