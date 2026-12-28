//! Learning with its own monitor: describes associations and never delivers execution.
//!
//! Building requires a known initial physical rest, which the caller provides. An empty queue does
//! not prove that rest or identify physical keyboards. From building on, all events must be
//! consumed through this session, also in Normal. The source mode stays in the processor; changing
//! the capture does not create a physical boundary within the queue. The state is applied on
//! consumption. Normal does not enable command execution either.
//!
//! Escape, even with Control or other modifiers, requests exit. The capture is kept until the
//! observed presses are released, before scheduling `UngrabKeyboard`. A new key during that RPC may
//! cross its boundary; there is no physical barrier. The specific shortcuts stay installed. The
//! caller serves control and the deadline of `siguiente_atencion`; if it stops doing so, the
//! monitor's guard closes the capture. Close and Drop wait for the monitor's thread: they belong to
//! the control thread.

#![allow(clippy::result_large_err)] // Errores completos inline, sin reservar en entrada.

use std::os::fd::BorrowedFd;
use std::time::{Duration, Instant};

use application_layer::CutoffImmediate;
use domain::{OperatingMode, PolicyCutoffKeyboard, ReaderCommand};
use infrastructure_dbus::ErrorLoop;
use thiserror::Error;

use crate::modifiers::ErrorModifiersVirtual;
use crate::{
    ErrorMonitorKeyboard, ErrorShutdownMonitor, EventWithCutoff, MonitorKeyboard,
    ProcessorShortcuts,
};

mod current_status;
mod presses;
#[cfg(test)]
mod test_suite;

use current_status::CycleLearning;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StateLearning {
    Normal,
    Requesting,
    ActiveState,
    Exiting,
    Failure,
}

/// A command contained here is information to describe, never an order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecisionLearning {
    WithoutDescription,
    Describe(Option<ReaderCommand>),
    OutputRequested,
}

#[derive(Debug)]
pub struct EventLearning<V, A> {
    pub plot: EventWithCutoff<V, A>,
    /// An interpretation failure keeps the event and both cut results.
    pub decision: Result<DecisionLearning, ErrorLearning>,
}

#[derive(Debug, Error)]
#[allow(clippy::large_enum_variant)] // Conserva el fallo del monitor sin heap en entrada.
pub enum CauseLearning {
    #[error("teclado.aprendizaje.monitor")]
    Monitor(#[source] ErrorMonitorKeyboard),
    #[error("teclado.aprendizaje.modificadores")]
    Modifiers(#[source] ErrorModifiersVirtual),
    #[error("teclado.aprendizaje.codigo_ausente")]
    CodeAbsent,
    #[error("teclado.aprendizaje.capacidad_presiones")]
    CapacityPressures,
    #[error("teclado.aprendizaje.transicion_invalida")]
    TransitionInvalidates,
    #[error("teclado.aprendizaje.configuracion_inicial")]
    ConfigurationInitial,
    #[error("teclado.aprendizaje.plazo_invalido")]
    TimeoutInvalid,
    #[error("teclado.aprendizaje.sesion_terminada")]
    SessionFinished,
}

/// Keeps the cause and the independent failures of both close attempts.
#[derive(Debug, Error)]
#[error("teclado.aprendizaje: {cause}")]
pub struct ErrorLearning {
    #[source]
    pub cause: CauseLearning,
    pub close_out: Option<ErrorShutdownMonitor>,
    pub stopping: Option<ErrorLoop>,
}

impl From<CauseLearning> for ErrorLearning {
    fn from(cause: CauseLearning) -> Self {
        Self {
            cause,
            close_out: None,
            stopping: None,
        }
    }
}

/// Owns both resources, so dropping the session also closes its capture.
pub struct LearningKeyboard<'a> {
    monitor: MonitorKeyboard,
    processor: ProcessorShortcuts<'a>,
    cycle: CycleLearning,
}

pub type ResultEventLearning<V, A> = Result<Option<EventLearning<V, A>>, ErrorLearning>;

impl<'a> LearningKeyboard<'a> {
    /// Requires a known initial rest, inactive capture and control with nothing pending. Resets the
    /// virtual presses; keeps the table and the source mode.
    /// # Errors
    /// Rejects transient modes, or a previous capture or control, without reconciling.
    pub fn new_item(
        mut monitor: MonitorKeyboard,
        mut processor: ProcessorShortcuts<'a>,
    ) -> Result<Self, ErrorLearning> {
        if let Err(error) = monitor.check_reception() {
            return Err(close_per_failure(
                &mut monitor,
                CauseLearning::Monitor(error),
            ));
        }
        let control = monitor.state_control();
        let operation_mode = processor.operation_mode();
        let invalid_value = control.capture.confirmed_item
            || control.capture.goal
            || control.capture_expired
            || control.in_flight.is_some()
            || control.shortcuts.limit_pending.is_some()
            || matches!(
                operation_mode,
                OperatingMode::Learning | OperatingMode::PassThrough
            );
        if invalid_value {
            return Err(close_per_failure(
                &mut monitor,
                CauseLearning::ConfigurationInitial,
            ));
        }
        processor.restart_service();
        Ok(Self {
            monitor,
            processor,
            cycle: CycleLearning::new_item(),
        })
    }

    /// Schedules `GrabKeyboard`; does not yet confirm the active mode.
    /// # Errors
    /// An invalid transition does not change the state; a monitor failure closes the session.
    pub fn enter(&mut self) -> Result<(), ErrorLearning> {
        if self.cycle.current_status != StateLearning::Normal {
            return Err(CauseLearning::TransitionInvalidates.into());
        }
        if let Err(error) = self.monitor.schedule_capture_total(true) {
            return Err(self.fail_operation(CauseLearning::Monitor(error)));
        }
        self.cycle.enter().map_err(Into::into)
    }

    /// Requests exit without splitting the combinations still held.
    /// # Errors
    /// Rejects a normal or failed session; repeating a pending exit is idempotent.
    pub fn request_output(&mut self) -> Result<(), ErrorLearning> {
        self.check_validity()?;
        self.cycle.request_output().map_err(Into::into)
    }

    /// Serves RPC and renews the capture every second while it is active or in flight. `ahora` must
    /// be monotonic; the physical guard uses the monitor's own clock.
    /// # Errors
    /// Any control failure closes and resets tracking, without hiding its cause.
    pub fn manage(
        &mut self,
        currently: Instant,
        deadline: Duration,
    ) -> Result<StateLearning, ErrorLearning> {
        self.check_validity()?;
        if let Err(cause) = self.handle_cycle(currently, deadline) {
            return Err(self.fail_operation(cause));
        }
        Ok(self.cycle.current_status)
    }

    /// Cuts before interpreting. Releases and repeats produce no descriptions. The code of a
    /// release identifies its press even if the symbol changes.
    /// # Errors
    /// A failure without an event returns here; with an event it stays in decision and keeps the
    /// frame.
    pub fn next_event_with_cutoff<V: CutoffImmediate, A: CutoffImmediate>(
        &mut self,
        policy: PolicyCutoffKeyboard,
        voice: &V,
        audio: &A,
    ) -> ResultEventLearning<V::Error, A::Error> {
        self.check_validity()?;
        let plot = match self.monitor.next_event_with_cutoff(policy, voice, audio) {
            Ok(Some(plot)) => plot,
            Ok(None) => return Ok(None),
            Err(error) => return Err(self.fail_operation(CauseLearning::Monitor(error))),
        };
        self.cycle.confirm(self.monitor.state_control());
        let decision = match self
            .cycle
            .interpretar(&mut self.processor, plot.input_event)
        {
            Ok(decision) => Ok(decision),
            Err(cause) => Err(self.fail_operation(cause)),
        };
        Ok(Some(EventLearning { plot, decision }))
    }

    /// Last transition handled; does not confirm the physical validity of the capture.
    #[must_use]
    pub const fn current_status(&self) -> StateLearning {
        self.cycle.current_status
    }

    /// Immediate attention when arming or releasing; afterwards, the next renewal expiry.
    #[must_use]
    pub fn next_attention(&self) -> Option<Instant> {
        if self.cycle.must_release()
            || (self.cycle.current_status == StateLearning::Requesting
                && self.cycle.renew.is_none())
        {
            return Some(Instant::now());
        }
        self.cycle.renew
    }

    #[must_use]
    pub fn descriptor_results_control(&self) -> BorrowedFd<'_> {
        self.monitor.descriptor_results_control()
    }

    /// Closes its own connection even if there was still a capture or held keys.
    /// # Errors
    /// Keeps the result of closing the monitor; does not promise a hard deadline for the join.
    pub fn shut(self) -> Result<(), ErrorLearning> {
        self.monitor
            .shut()
            .map_err(|error| CauseLearning::Monitor(error).into())
    }

    fn check_validity(&mut self) -> Result<(), ErrorLearning> {
        if self.cycle.current_status == StateLearning::Failure {
            return Err(CauseLearning::SessionFinished.into());
        }
        if let Err(error) = self.monitor.check_reception() {
            return Err(self.fail_operation(CauseLearning::Monitor(error)));
        }
        Ok(())
    }

    fn handle_cycle(
        &mut self,
        currently: Instant,
        deadline: Duration,
    ) -> Result<(), CauseLearning> {
        if self.cycle.forget_lost_releases(currently) {
            self.processor.restart_service();
        }
        if self.cycle.must_release() {
            self.monitor
                .schedule_capture_total(false)
                .map_err(CauseLearning::Monitor)?;
            self.cycle.release_scheduled = true;
        }
        let control = self
            .monitor
            .handle_control(currently, deadline)
            .map_err(CauseLearning::Monitor)?;
        self.cycle.confirm(control);
        if self.cycle.renew_now(control, currently) {
            self.monitor
                .renew_capture_total()
                .map_err(CauseLearning::Monitor)?;
            self.cycle.renewed(currently)?;
        }
        Ok(())
    }

    fn fail_operation(&mut self, cause: CauseLearning) -> ErrorLearning {
        self.cycle.fail_operation(&mut self.processor);
        close_per_failure(&mut self.monitor, cause)
    }
}

fn close_per_failure(monitor: &mut MonitorKeyboard, cause: CauseLearning) -> ErrorLearning {
    let (close_out, stopping) = monitor.request_shutdown_service();
    ErrorLearning {
        cause,
        close_out,
        stopping,
    }
}
