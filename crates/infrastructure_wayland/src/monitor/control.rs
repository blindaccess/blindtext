//! Shortcuts and total capture: what is asked for, sent and confirmed without waiting.

use std::os::fd::BorrowedFd;
use std::time::{Duration, Instant};

use super::MonitorKeyboard;
use super::failures::{ErrorMonitorKeyboard, ErrorShutdownMonitor, FailureUpdateMonitor};
use super::requests::response_of_destination;
use crate::capture::{CaptureTotal, StateCaptureKeyboard, write_capture_total};
use crate::pane::WindowShortcuts;
use crate::shortcuts::Shortcuts;
use crate::state_snapshot::SnapshotShortcuts;
use crate::update_response;
use crate::update_response::ErrorUpdateShortcuts;
use infrastructure_dbus::{EndRequest, RequestFinished, ThreadLoop};

/// Local state of the change registry, confirmed only when a valid reply is processed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateShortcuts {
    pub limit_pending: Option<Instant>,
    pub in_flight: bool,
    pub sent_items: u64,
    pub confirmed_items: u64,
}

/// Operation sent to the compositor, still pending a valid reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationControlKeyboard {
    Shortcuts,
    CaptureTotal(bool),
}

/// States already observed for both operations; it is not a query to the compositor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateControlKeyboard {
    pub shortcuts: StateShortcuts,
    pub capture: StateCaptureKeyboard,
    /// The expiry invalidates the last confirmation without asserting that `UngrabKeyboard`
    /// arrived. It signals that the last confirmation no longer guarantees a current capture.
    pub capture_expired: bool,
    /// Class/errno of the shutdown that closed the expired capture, if it failed.
    pub shutdown_capture: Option<ErrorShutdownMonitor>,
    pub in_flight: Option<OperationControlKeyboard>,
    pub sent_items: u64,
    pub confirmed_items: u64,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct RequestControlKeyboard {
    pub(super) context: u64,
    pub(super) operation: OperationControlKeyboard,
}

/// What was ordered to the compositor, what it accepted and what waits.
#[derive(Default)]
pub(super) struct ControlRecord {
    pub(super) pending: SnapshotShortcuts,
    pub(super) pane: WindowShortcuts,
    pub(super) control_in_flight: Option<RequestControlKeyboard>,
    pub(super) capture: CaptureTotal,
    pub(super) control_sent: u64,
    pub(super) control_confirmed: u64,
    pub(super) sent_items: u64,
    pub(super) confirmed_items: u64,
    pub(super) confirmed_at: u64,
    pub(super) failure_update: Option<FailureUpdateMonitor>,
}

impl MonitorKeyboard {
    /// Replaces the last pending change without postponing its original ten-ms window.
    ///
    /// Belongs to control. Stores at most 256 original entries of each list; the full expanded
    /// message must also fit in 4096 bytes with the real destination. Excess returns the required
    /// bytes and the emitted pairs without modifying what is pending. `None` keeps exact pairs;
    /// `Some` expands masks. Does not query the compositor nor send yet. `currently` must be monotonic.
    ///
    /// # Errors
    /// Keeps the previous change on invalid capacity or deadline, or on a serialization error.
    pub fn schedule_shortcuts(
        &mut self,
        shortcuts: Shortcuts<'_>,
        currently: Instant,
    ) -> Result<(), ErrorMonitorKeyboard> {
        self.check_reception()?;
        let asset_owner = self.owner()?;
        let mut candidate = Self::prepare_shortcuts(asset_owner.spoken_text(), shortcuts)?;
        candidate.set_explicit_chords(self.current_status.explicit_chords.needed());
        self.control
            .pane
            .schedule(currently)
            .map_err(|_| ErrorMonitorKeyboard::Deadline)?;
        self.control.pending = candidate;
        Ok(())
    }

    /// Sets the last total-capture target without waiting or sending it yet.
    ///
    /// Belongs to control. Keeps changes made during an in-flight request. Releasing total capture
    /// keeps the initial grabs and watch; it does not by itself implement the learning modes.
    ///
    /// # Errors
    /// Returns the monitor's terminal failure, without changing the target.
    pub fn schedule_capture_total(&mut self, activate: bool) -> Result<(), ErrorMonitorKeyboard> {
        self.check_reception()?;
        let in_flight = self.capture_in_flight();
        self.control.capture.schedule(activate, in_flight);
        Ok(())
    }

    /// Explicitly renews the deadline of an active or in-flight capture.
    /// # Errors
    /// Rejects renewals with no capture, expired, or when notifying the loop fails.
    pub fn renew_capture_total(&mut self) -> Result<(), ErrorMonitorKeyboard> {
        self.check_reception()?;
        self.guard.renew(false)?;
        if let Err(source_object) = self.client.wake_guard() {
            return Err(self.failure_of_sending(source_object));
        }
        Ok(())
    }

    /// Compatibility: serves all control and returns only the grab state.
    ///
    /// Whoever programs total capture must use `state_control` to learn the global occupancy.
    /// # Errors
    /// Keeps the errors of `handle_control`.
    pub fn handle_shortcuts(
        &mut self,
        currently: Instant,
        timeout_rpc: Duration,
    ) -> Result<StateShortcuts, ErrorMonitorKeyboard> {
        self.handle_control(currently, timeout_rpc)?;
        Ok(self.state_shortcuts())
    }

    /// Collects results and sends at most one operation, without waiting for a reply.
    ///
    /// Pending capture takes precedence over expired grabs, but does not interrupt the in-flight
    /// request. Even releasing may wait for the reply, the deadline and the owner's service. The
    /// getter does not start sends: the owner must attend the result descriptor and grab expiry.
    /// The capture expires without owner intervention and must be renewed explicitly. The loop
    /// closes the connection on expiry. Close and drop belong to control.
    ///
    /// # Errors
    /// A terminal failure requests the monitor's own shutdown before publishing the error. A zero
    /// or unrepresentable deadline is rejected locally without changing pending items.
    pub fn handle_control(
        &mut self,
        currently: Instant,
        timeout_rpc: Duration,
    ) -> Result<StateControlKeyboard, ErrorMonitorKeyboard> {
        self.check_reception()?;
        if timeout_rpc.is_zero() || Instant::now().checked_add(timeout_rpc).is_none() {
            return Err(ErrorMonitorKeyboard::Deadline);
        }
        if let Err(source_object) = self.client.consume_notice() {
            return Err(self.failure_of_sending(source_object));
        }
        self.collect_control()?;
        if self.control.control_in_flight.is_none() {
            let operation = self
                .control
                .capture
                .pending()
                .map(OperationControlKeyboard::CaptureTotal)
                .or_else(|| {
                    self.control
                        .pane
                        .expired_deadline(currently)
                        .then_some(OperationControlKeyboard::Shortcuts)
                });
            if let Some(operation) = operation {
                self.send_control(operation, timeout_rpc)?;
            }
        }
        Ok(self.state_control())
    }

    pub(super) fn send_control(
        &mut self,
        operation: OperationControlKeyboard,
        deadline: Duration,
    ) -> Result<(), ErrorMonitorKeyboard> {
        let Some(context) = self.context.checked_add(1) else {
            return Err(self.fail_update(&ErrorUpdateShortcuts::ContextExhausted));
        };
        let asset_owner = self.owner()?;
        if operation == OperationControlKeyboard::CaptureTotal(true) {
            self.guard.renew(true)?;
            if let Err(source_object) = self.client.wake_guard() {
                return Err(self.failure_of_sending(source_object));
            }
        }
        let pending = &self.control.pending;
        if let Err(source_object) = self.client.send_request(
            context,
            Some(deadline),
            |buffer_data, serial| match operation {
                OperationControlKeyboard::Shortcuts => {
                    pending.author(buffer_data, serial, asset_owner.spoken_text())
                }
                OperationControlKeyboard::CaptureTotal(activate) => {
                    write_capture_total(buffer_data, serial, asset_owner.spoken_text(), activate)
                }
            },
        ) {
            return Err(self.failure_of_sending(source_object));
        }
        self.context = context;
        self.control.control_in_flight = Some(RequestControlKeyboard { context, operation });
        self.control.control_sent = self.control.control_sent.saturating_add(1);
        match operation {
            OperationControlKeyboard::Shortcuts => {
                self.control.sent_items = self.control.sent_items.saturating_add(1);
                self.control.pane.confirm_sending();
            }
            OperationControlKeyboard::CaptureTotal(_) => self.control.capture.sent_item(),
        }
        Ok(())
    }

    /// Grab state already observed; counters and in-flight include only `SetKeyGrabs`.
    #[must_use]
    pub fn state_shortcuts(&self) -> StateShortcuts {
        StateShortcuts {
            limit_pending: self.control.pane.upper_bound(),
            in_flight: self
                .control
                .control_in_flight
                .is_some_and(|request| request.operation == OperationControlKeyboard::Shortcuts),
            sent_items: self.control.sent_items,
            confirmed_items: self.control.confirmed_items,
        }
    }

    /// Last valid confirmation and current target; does not collect nor query the compositor. A
    /// terminal error invalidates its use as a description of a live connection.
    #[must_use]
    pub fn state_control(&self) -> StateControlKeyboard {
        StateControlKeyboard {
            shortcuts: self.state_shortcuts(),
            capture: self
                .control
                .capture
                .current_status(self.capture_in_flight()),
            capture_expired: self.guard.expired_deadline(),
            shutdown_capture: self.guard.close_out.get().copied().flatten(),
            in_flight: self
                .control
                .control_in_flight
                .map(|request| request.operation),
            sent_items: self.control.control_sent,
            confirmed_items: self.control.control_confirmed,
        }
    }

    pub(super) fn capture_in_flight(&self) -> Option<bool> {
        self.control
            .control_in_flight
            .and_then(|request| match request.operation {
                OperationControlKeyboard::CaptureTotal(activate) => Some(activate),
                OperationControlKeyboard::Shortcuts => None,
            })
    }

    /// Compatibility: result descriptor shared by grabs and capture.
    #[must_use]
    pub fn descriptor_results_shortcuts(&self) -> BorrowedFd<'_> {
        self.descriptor_results_control()
    }

    /// Descriptor to wake control; `handle_control` consumes the notice without waiting.
    #[must_use]
    pub fn descriptor_results_control(&self) -> BorrowedFd<'_> {
        self.client.descriptor_results()
    }

    pub(super) fn collect_control(&mut self) -> Result<(), ErrorMonitorKeyboard> {
        let active_state = self.control.control_in_flight;
        let asset_owner = self
            .current_status
            .asset_owner
            .get()
            .map(|object_name| object_name.spoken_text().as_bytes());
        let mut outcome = None;
        let pickup = self.client.gather(|completed_record| {
            let expected = active_state.filter(|request| {
                request.context == completed_record.context() && outcome.is_none()
            });
            outcome = Some(match expected {
                Some(request) => check_answer(completed_record, asset_owner)
                    .map(|()| (request.operation, completed_record.order())),
                None => Err(ErrorUpdateShortcuts::ContextUnexpected {
                    anticipated: active_state.map(|request| request.context),
                    delivered_value: completed_record.context(),
                }),
            });
        });
        if let Some(outcome) = outcome {
            self.control.control_in_flight = None;
            match outcome {
                Ok((operation, order)) => self.confirm_control(operation, order)?,
                Err(failure) => return Err(self.fail_update(&failure)),
            }
        }
        if pickup.closed_item {
            return Err(self.failure_of_closing());
        }
        self.check_reception()
    }

    // Why the loop closed. The channel's acquire-close makes the failure published by the callback
    // visible.
    pub(super) fn failure_of_closing(&mut self) -> ErrorMonitorKeyboard {
        if let Err(error) = self.check_reception() {
            return error;
        }
        if self.control.control_sent > 0 {
            return self.fail_update(&ErrorUpdateShortcuts::ClosedState);
        }
        self.unsuccessful = true;
        match self.threadlet.as_ref().map(ThreadLoop::halt) {
            Some(Err(error)) => error.into(),
            _ => ErrorMonitorKeyboard::ClosedState,
        }
    }

    // Take over what the desktop accepted.
    pub(super) fn confirm_control(
        &mut self,
        operation: OperationControlKeyboard,
        order: u64,
    ) -> Result<(), ErrorMonitorKeyboard> {
        match operation {
            OperationControlKeyboard::Shortcuts => {
                self.control.confirmed_at = order;
                self.control.confirmed_items = self.control.confirmed_items.saturating_add(1);
            }
            OperationControlKeyboard::CaptureTotal(activate) => {
                if self.guard.expired_deadline() || (!activate && !self.guard.disarm()) {
                    return Err(self.guard.error_expiry());
                }
                self.control.capture.confirm(activate);
            }
        }
        self.control.control_confirmed = self.control.control_confirmed.saturating_add(1);
        Ok(())
    }
}

/// Checks that the manager itself accepted the operation.
pub(super) fn check_answer(
    completed_record: &RequestFinished<'_>,
    asset_owner: Option<&[u8]>,
) -> Result<(), ErrorUpdateShortcuts> {
    let end_point = completed_record.end_point();
    if !matches!(end_point, EndRequest::Response | EndRequest::ErrorRemote) {
        return update_response::decode_message(end_point, None);
    }
    let correspondence = completed_record
        .correspondence()
        .map_err(ErrorUpdateShortcuts::Cable)?;
    if !response_of_destination(&correspondence, asset_owner) {
        return Err(ErrorUpdateShortcuts::SenderUnexpected);
    }
    update_response::decode_message(end_point, Some(&correspondence))
}
