//! Recovery driven by the owner, without thread or internal waits. The deadlines limit the policy
//! between calls; native calls may block. Integrate this module only under `cfg(target_os =
//! "linux")`.

use std::time::{Duration, Instant};

use ffi_pipewire::{
    ConfigurationOutput, ErrorStream, FailureOutput, LibraryPipewire, ProcessAudio, StateOutput,
    StreamOutput, TimeOutput,
};

mod progress;
mod retries;

pub use retries::{allows_retry, needs_direct_output};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateRecovery {
    Waiting,
    Connecting,
    AvailableStatus,
    Terminal,
}

#[derive(Debug, thiserror::Error)]
pub enum ErrorRecovery {
    #[error("audio.politica_recuperacion_invalida")]
    PolicyInvalidates,
    #[error("audio.reloj_recuperacion_invalido")]
    ClockInvalid,
    #[error("audio.plazo_recuperacion_agotado")]
    TimeoutExhausted,
    #[error("audio.intentos_recuperacion_agotados")]
    AttemptsExhausted,
    #[error("audio.fallos_salida_persistentes: {cause:?}")]
    FailuresPersistent { cause: Option<FailureOutput> },
    #[error("audio.procesador_no_recuperable")]
    ProcessorNoRecoverable,
    #[error("audio.procesador_en_cuarentena: {0}")]
    Quarantine(#[source] ErrorStream),
    #[error(transparent)]
    Backend(#[from] ErrorStream),
}

fn error_failure(cause: FailureOutput) -> ErrorStream {
    match cause {
        FailureOutput::Processor { faults } => ErrorStream::Processor { faults },
        another_item => ErrorStream::FailureOutput(another_item),
    }
}

/// An error notification may be transient: always check `current_status`. In terminal state, later calls do
/// not repeat the error nor rebuild.
#[derive(Debug)]
pub struct UpdateRecovery {
    pub current_status: StateRecovery,
    pub error: Option<ErrorRecovery>,
}

#[derive(Debug, Clone, Copy)]
pub struct PolicyRecovery {
    spacing_interval: Duration,
    timeout_total: Duration,
    timeout_connection: Duration,
    maximum_attempts: u32,
}

impl PolicyRecovery {
    /// # Errors
    /// Rejects zero durations or a maximum of zero attempts.
    pub fn new(
        spacing_interval: Duration,
        timeout_total: Duration,
        timeout_connection: Duration,
        maximum_attempts: u32,
    ) -> Result<Self, ErrorRecovery> {
        if spacing_interval.is_zero()
            || timeout_total.is_zero()
            || timeout_connection.is_zero()
            || maximum_attempts == 0
        {
            return Err(ErrorRecovery::PolicyInvalidates);
        }
        Ok(Self {
            spacing_interval,
            timeout_total,
            timeout_connection,
            maximum_attempts,
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Wait,
    Attempt,
    ExpireConnection,
}

struct Pane {
    expires: Instant,
    upcoming: Instant,
    connection: Option<Instant>,
    attempts: u32,
    action_executed: bool,
}

impl Pane {
    fn new(currently: Instant, policy: PolicyRecovery) -> Result<Self, ErrorRecovery> {
        Ok(Self {
            expires: currently
                .checked_add(policy.timeout_total)
                .ok_or(ErrorRecovery::ClockInvalid)?,
            upcoming: currently,
            connection: None,
            attempts: 0,
            action_executed: false,
        })
    }

    fn check_timeout(&self, currently: Instant) -> Result<(), ErrorRecovery> {
        if currently >= self.expires {
            Err(ErrorRecovery::TimeoutExhausted)
        } else {
            Ok(())
        }
    }

    fn step(&self, currently: Instant, policy: PolicyRecovery) -> Result<Step, ErrorRecovery> {
        self.check_timeout(currently)?;
        if let Some(expires) = self.connection {
            return Ok(if currently >= expires {
                Step::ExpireConnection
            } else {
                Step::Wait
            });
        }
        if self.attempts >= policy.maximum_attempts {
            return Err(ErrorRecovery::AttemptsExhausted);
        }
        Ok(if currently >= self.upcoming {
            Step::Attempt
        } else {
            Step::Wait
        })
    }

    fn start_attempt(
        &mut self,
        currently: Instant,
        policy: PolicyRecovery,
    ) -> Result<(), ErrorRecovery> {
        let upcoming = currently
            .checked_add(policy.spacing_interval)
            .ok_or(ErrorRecovery::ClockInvalid)?;
        let connection = currently
            .checked_add(policy.timeout_connection)
            .ok_or(ErrorRecovery::ClockInvalid)?;
        self.attempts = self
            .attempts
            .checked_add(1)
            .ok_or(ErrorRecovery::AttemptsExhausted)?;
        self.upcoming = upcoming;
        self.connection = Some(connection);
        Ok(())
    }
}

/// Keeps the same consumer and its queue between attempts, never two callbacks with `P`.
/// `action_to_the_lose` runs once per episode, after recovering `P` with a barrier. It must
/// invalidate work/dsp according to the owner's contract and must not panic. This owner must not be
/// moved or destroyed from the audio callback.
pub struct OutputRecoverable<P: ProcessAudio> {
    library: LibraryPipewire,
    configuration: ConfigurationOutput,
    policy: PolicyRecovery,
    action_to_the_lose: fn(&mut P),
    audio_stream: Option<StreamOutput<P>>,
    processor: Option<P>,
    pane: Option<Pane>,
    last_update: Option<Instant>,
    failures_without_progress: u32,
    current_status: StateRecovery,
}

impl<P: ProcessAudio> OutputRecoverable<P> {
    /// Parks the processor. The first update starts the window and the first attempt.
    #[must_use]
    pub fn new(
        library: LibraryPipewire,
        configuration: ConfigurationOutput,
        policy: PolicyRecovery,
        processor: P,
        action_to_the_lose: fn(&mut P),
    ) -> Self {
        Self {
            library,
            configuration,
            policy,
            action_to_the_lose,
            audio_stream: None,
            processor: Some(processor),
            pane: None,
            last_update: None,
            failures_without_progress: 0,
            current_status: StateRecovery::Waiting,
        }
    }

    #[must_use]
    pub fn current_status(&self) -> StateRecovery {
        self.current_status
    }

    /// Counter of the current transport; resets to zero when it is replaced.
    #[must_use]
    pub fn processed_items(&self) -> u64 {
        self.audio_stream
            .as_ref()
            .map_or(0, StreamOutput::processed_items)
    }

    /// # Errors
    /// Returns unavailability if parked; the native query may block.
    pub fn time_elapsed(&mut self) -> Result<TimeOutput, ErrorStream> {
        self.audio_stream
            .as_mut()
            .ok_or(ErrorStream::NoAvailable)?
            .time_elapsed()
    }

    /// With a transport, applies and keeps only on success; while waiting, stores the request for
    /// the next attempt. Success while waiting does not confirm propagation to the server.
    /// # Errors
    /// Keeps native errors and rejects a terminal session.
    pub fn maintain_awake(&mut self, maintain: bool) -> Result<(), ErrorStream> {
        if self.current_status == StateRecovery::Terminal {
            return Err(ErrorStream::NoAvailable);
        }
        if let Some(audio_stream) = self.audio_stream.as_mut() {
            audio_stream.maintain_awake(maintain)?;
        }
        self.configuration = self.configuration.with_maintain_awake(maintain);
        Ok(())
    }

    fn newness(&self, error: Option<ErrorRecovery>) -> UpdateRecovery {
        UpdateRecovery {
            current_status: self.current_status,
            error,
        }
    }

    // Also keeps P when terminating, and the diagnostic obtained after joining RT.
    fn retrieve(&mut self) -> Result<(Option<FailureOutput>, u64), ErrorRecovery> {
        let mut cause_final = None;
        let mut provided = 0;
        if let Some(mut audio_stream) = self.audio_stream.take() {
            let processor = audio_stream
                .close_and_recover()?
                .ok_or(ErrorRecovery::ProcessorNoRecoverable)?;
            cause_final = audio_stream.cause_failure();
            provided = audio_stream.provided();
            self.processor = Some(processor);
        }
        if self.processor.is_none() {
            return Err(ErrorRecovery::ProcessorNoRecoverable);
        }
        Ok((cause_final, provided))
    }

    fn complete(&mut self, error: ErrorRecovery) -> UpdateRecovery {
        self.current_status = StateRecovery::Terminal;
        self.pane = None;
        let error = if self.audio_stream.is_some() {
            match self.retrieve() {
                Err(close_out) => close_out,
                Ok((Some(cause), _)) if !cause.recoverable() => error_failure(cause).into(),
                _ => error,
            }
        } else {
            error
        };
        self.newness(Some(error))
    }

    #[cfg(test)]
    fn finish_per_error_output(&mut self, faults: u64) -> UpdateRecovery {
        let error = if faults == 0 {
            ErrorStream::NoAvailable
        } else {
            ErrorStream::Processor { faults }
        };
        self.complete(error.into())
    }

    fn open_window(&mut self, currently: Instant) -> Result<(), ErrorRecovery> {
        if self.pane.is_none() {
            self.pane = Some(Pane::new(currently, self.policy)?);
        }
        Ok(())
    }

    // All closings, timeouts and remote failures share the same budget.
    fn handle_loss(
        &mut self,
        cause: Option<FailureOutput>,
        notify_if_no_there_is_cause: bool,
        currently: Instant,
    ) -> UpdateRecovery {
        if let Some(cause) = cause
            && !cause.recoverable()
        {
            return self.complete(error_failure(cause).into());
        }
        if let Err(error) = self.open_window(currently) {
            return self.complete(error);
        }
        // The first loss after a healthy pause starts the recovery deadline, but not the next
        // attempt. Later pauses without delivery do not reopen it.
        if self.current_status == StateRecovery::AvailableStatus
            && let Some(pane) = &mut self.pane
            && !pane.action_executed
        {
            let Some(expires) = currently.checked_add(self.policy.timeout_total) else {
                return self.complete(ErrorRecovery::ClockInvalid);
            };
            pane.expires = expires;
        }
        if let Some(pane) = &self.pane
            && let Err(error) = pane.check_timeout(currently)
        {
            return self.complete(error);
        }
        // If the closing or the action panics, another connection is never continued.
        self.current_status = StateRecovery::Terminal;
        let (cause_final, provided) = match self.retrieve() {
            Ok(outcome) => outcome,
            Err(error) => return self.complete(error),
        };
        self.observe_progress(StateOutput::ClosedItem, provided, currently);
        if let Some(cause) = cause_final
            && !cause.recoverable()
        {
            return self.complete(error_failure(cause).into());
        }
        let cause = cause_final.or(cause);
        if self.failures_without_progress >= self.policy.maximum_attempts {
            return self.complete(ErrorRecovery::FailuresPersistent { cause });
        }
        self.failures_without_progress += 1;
        if let (Some(pane), Some(processor)) = (&mut self.pane, &mut self.processor) {
            pane.connection = None;
            if !pane.action_executed {
                pane.action_executed = true;
                (self.action_to_the_lose)(processor);
            }
        }
        self.current_status = StateRecovery::Waiting;
        let error = cause
            .map(error_failure)
            .or_else(|| notify_if_no_there_is_cause.then_some(ErrorStream::NoAvailable));
        self.newness(error.map(Into::into))
    }

    // In production it is invoked only with the state of a transport that actually exists.
    fn handle_state(
        &mut self,
        current_status: StateOutput,
        cause: Option<FailureOutput>,
        provided: u64,
        currently: Instant,
    ) -> Option<UpdateRecovery> {
        self.observe_progress(current_status, provided, currently);
        match current_status {
            StateOutput::Error => Some(self.handle_loss(
                Some(cause.unwrap_or(FailureOutput::Protocol)),
                true,
                currently,
            )),
            StateOutput::ClosedItem => Some(self.handle_loss(None, false, currently)),
            StateOutput::Paused | StateOutput::Playing => {
                let expired_deadline = self
                    .pane
                    .as_ref()
                    .and_then(|v| v.connection)
                    .is_some_and(|expires| currently >= expires);
                if expired_deadline {
                    return Some(self.handle_loss(None, true, currently));
                }
                if provided > 0 {
                    self.pane = None;
                } else if let Some(pane) = &mut self.pane {
                    // Negotiating is enough without a sink; it does not confirm delivery.
                    pane.connection = None;
                }
                self.current_status = StateRecovery::AvailableStatus;
                Some(self.newness(None))
            }
            StateOutput::Connecting if self.current_status == StateRecovery::AvailableStatus => {
                Some(self.complete(ErrorStream::NoAvailable.into()))
            }
            StateOutput::Connecting => None,
        }
    }

    /// Polls from control, with an injected monotonic clock. Makes at most one attempt; transient
    /// errors return `Waiting` and the error of the failed attempt. `Paused` without a sink is
    /// also available: it never rebuilds for lack of callbacks.
    pub fn refresh_configuration(&mut self, currently: Instant) -> UpdateRecovery {
        if self.current_status == StateRecovery::Terminal {
            return self.newness(None);
        }
        if self
            .last_update
            .is_some_and(|previous| currently < previous)
        {
            return self.complete(ErrorRecovery::ClockInvalid);
        }
        self.last_update = Some(currently);
        if self.current_status != StateRecovery::AvailableStatus
            && let Some(pane) = &self.pane
            && let Err(error) = pane.check_timeout(currently)
        {
            return self.complete(error);
        }
        // The count goes first: a stream that has given something is already past its connection, and
        // the other way round it could start between both looks.
        let provided = self.audio_stream.as_ref().map_or(0, StreamOutput::provided);
        if let Some(current_status) = self.audio_stream.as_ref().map(StreamOutput::current_status) {
            let cause = self
                .audio_stream
                .as_ref()
                .and_then(StreamOutput::cause_failure);
            if let Some(outcome) = self.handle_state(current_status, cause, provided, currently) {
                return outcome;
            }
        }
        if let Err(error) = self.open_window(currently) {
            return self.complete(error);
        }
        let step = self.pane.as_ref().map(|v| v.step(currently, self.policy));
        match step {
            Some(Ok(Step::Wait)) => self.newness(None),
            Some(Ok(Step::ExpireConnection)) => self.handle_loss(None, true, currently),
            Some(Ok(Step::Attempt)) => self.try_action(currently),
            Some(Err(error)) => self.complete(error),
            None => self.complete(ErrorRecovery::ProcessorNoRecoverable),
        }
    }

    fn try_action(&mut self, currently: Instant) -> UpdateRecovery {
        if let Some(pane) = &mut self.pane
            && let Err(error) = pane.start_attempt(currently, self.policy)
        {
            return self.complete(error);
        }
        let Some(processor) = self.processor.take() else {
            return self.complete(ErrorRecovery::ProcessorNoRecoverable);
        };
        match StreamOutput::new_recoverable(&self.library, self.configuration, processor) {
            Ok(audio_stream) => {
                self.audio_stream = Some(audio_stream);
                self.current_status = StateRecovery::Connecting;
                self.newness(None)
            }
            Err(failure) => {
                self.processor = failure.processor;
                if let Some(pane) = &mut self.pane {
                    pane.connection = None;
                }
                if self.processor.is_none() {
                    return self.complete(ErrorRecovery::Quarantine(failure.error));
                }
                if !allows_retry(&failure.error) {
                    return self.complete(failure.error.into());
                }
                self.current_status = StateRecovery::Waiting;
                self.newness(Some(failure.error.into()))
            }
        }
    }

    /// Cancels definitively and delivers P once, always outside rt.
    /// # Errors
    /// If the barrier fails it does not obtain P; the session stays terminal with no retries.
    pub fn close_and_recover(&mut self) -> Result<Option<P>, ErrorStream> {
        self.current_status = StateRecovery::Terminal;
        self.pane = None;
        if let Some(mut audio_stream) = self.audio_stream.take() {
            self.processor = audio_stream.close_and_recover()?;
        }
        Ok(self.processor.take())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    fn policy() -> PolicyRecovery {
        PolicyRecovery {
            spacing_interval: Duration::from_secs(2),
            timeout_total: Duration::from_secs(12),
            timeout_connection: Duration::from_secs(3),
            maximum_attempts: 2,
        }
    }

    #[test]
    fn spacing_and_maximum_do_not_reset_on_probes() {
        let startup_state = Instant::now();
        let p = policy();
        let mut v = Pane::new(startup_state, p).unwrap();
        assert_eq!(v.step(startup_state, p).unwrap(), Step::Attempt);
        v.start_attempt(startup_state, p).unwrap();
        v.connection = None; // the constructor is refused without consuming P.
        for ms_count in [0, 100, 500, 1999] {
            assert_eq!(
                v.step(startup_state + Duration::from_millis(ms_count), p)
                    .unwrap(),
                Step::Wait
            );
        }
        assert_eq!(v.attempts, 1);
        let second_item = startup_state + Duration::from_secs(2);
        assert_eq!(v.step(second_item, p).unwrap(), Step::Attempt);
        v.start_attempt(second_item, p).unwrap();
        v.connection = None;
        assert!(matches!(
            v.step(second_item, p),
            Err(ErrorRecovery::AttemptsExhausted)
        ));
    }

    #[test]
    fn pending_connection_has_timeout_and_no_retry() {
        let startup_state = Instant::now();
        let p = policy();
        let mut v = Pane::new(startup_state, p).unwrap();
        v.start_attempt(startup_state, p).unwrap();
        assert_eq!(
            v.step(startup_state + Duration::from_millis(2999), p)
                .unwrap(),
            Step::Wait
        );
        assert_eq!(
            v.step(startup_state + Duration::from_secs(3), p).unwrap(),
            Step::ExpireConnection
        );
        assert_eq!(v.attempts, 1);
        v.connection = None; // only after a safe closing and recovery.
        assert_eq!(
            v.step(startup_state + Duration::from_secs(3), p).unwrap(),
            Step::Attempt
        );
    }

    #[test]
    fn total_timeout_wins_even_with_pending_connection() {
        let startup_state = Instant::now();
        let p = policy();
        let mut v = Pane::new(startup_state, p).unwrap();
        v.start_attempt(startup_state + Duration::from_secs(10), p)
            .unwrap();
        assert_eq!(
            v.step(startup_state + Duration::from_millis(11999), p)
                .unwrap(),
            Step::Wait
        );
        assert!(matches!(
            v.step(startup_state + Duration::from_secs(12), p),
            Err(ErrorRecovery::TimeoutExhausted)
        ));
    }

    #[test]
    fn whitelist_does_not_retry_rt_or_configuration_failures() {
        use std::io::ErrorKind;

        for source_code in [-2, -111, -112, -32] {
            assert!(allows_retry(&ErrorStream::Operation(source_code)));
        }
        for source_code in [-104, -12, -22, 0] {
            assert!(!allows_retry(&ErrorStream::Operation(source_code)));
        }
        for value_type in [
            ErrorKind::NotFound,
            ErrorKind::ConnectionRefused,
            ErrorKind::BrokenPipe,
        ] {
            assert!(allows_retry(&ErrorStream::Creation(std::io::Error::from(
                value_type
            ))));
        }
        assert!(!allows_retry(&ErrorStream::Creation(std::io::Error::from(
            ErrorKind::OutOfMemory
        ))));
        for error in [
            ErrorStream::Obstacle,
            ErrorStream::NoAvailable,
            ErrorStream::Configuration,
            ErrorStream::PropertyNoApplied,
            ErrorStream::RuntimeIncompatible,
        ] {
            assert!(!allows_retry(&error));
        }
        assert!(
            PolicyRecovery::new(
                Duration::ZERO,
                Duration::from_secs(1),
                Duration::from_secs(1),
                1
            )
            .is_err()
        );
    }
    // Insert inside `mod pruebas` of recuperacion.rs.

    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct OwnerTest {
        destructions: Arc<AtomicUsize>,
    }

    impl ProcessAudio for OwnerTest {
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            output_result.fill(0.0);
        }
    }

    impl Drop for OwnerTest {
        fn drop(&mut self) {
            self.destructions.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn without_action(_: &mut OwnerTest) {}

    fn create_owner() -> (OwnerTest, Arc<AtomicUsize>) {
        let destructions = Arc::new(AtomicUsize::new(0));
        (
            OwnerTest {
                destructions: Arc::clone(&destructions),
            },
            destructions,
        )
    }

    fn count_loss(processor: &mut OwnerTest) {
        processor.destructions.fetch_add(1, Ordering::SeqCst);
    }

    #[test]
    fn park_uses_window_and_discards_once_per_episode() {
        let library = LibraryPipewire::load_data().unwrap();
        let configuration = ConfigurationOutput::new(48_000, 128, 4096).unwrap();
        let (processor, count_value) = create_owner();
        let mut output_result =
            OutputRecoverable::new(library, configuration, policy(), processor, count_loss);
        let startup_state = Instant::now();
        assert_eq!(
            output_result
                .handle_loss(None, false, startup_state)
                .current_status,
            StateRecovery::Waiting
        );
        assert_eq!(
            output_result
                .handle_loss(None, false, startup_state)
                .current_status,
            StateRecovery::Waiting
        );
        assert_eq!(count_value.load(Ordering::SeqCst), 1);
        let pane = output_result.pane.as_mut().unwrap();
        pane.start_attempt(startup_state, policy()).unwrap();
        pane.connection = None;
        assert_eq!(
            pane.step(startup_state + Duration::from_millis(1999), policy())
                .unwrap(),
            Step::Wait
        );
        drop(output_result.close_and_recover().unwrap());
    }

    #[test]
    fn remote_failure_uses_real_path_and_keeps_error() {
        let library = LibraryPipewire::load_data().unwrap();
        let config = ConfigurationOutput::new(48_000, 128, 4096).unwrap();
        let (processor, count_value) = create_owner();
        let mut output_result =
            OutputRecoverable::new(library, config, policy(), processor, count_loss);
        let startup_state = Instant::now();
        let newness =
            output_result.handle_loss(Some(FailureOutput::Queue(-32)), true, startup_state);
        assert_eq!(newness.current_status, StateRecovery::Waiting);
        assert!(matches!(
            newness.error,
            Some(ErrorRecovery::Backend(ErrorStream::FailureOutput(
                FailureOutput::Queue(-32)
            )))
        ));
        assert_eq!(count_value.load(Ordering::SeqCst), 1);
        assert!(output_result.pane.is_some());
        assert!(output_result.processor.is_some());
        drop(output_result.close_and_recover().unwrap());
    }

    #[test]
    fn terminal_internal_failure_does_not_reconnect() {
        let library = LibraryPipewire::load_data().unwrap();
        let config = ConfigurationOutput::new(48_000, 128, 4096).unwrap();
        let (processor, count_value) = create_owner();
        let mut output_result =
            OutputRecoverable::new(library, config, policy(), processor, count_loss);
        let newness = output_result.handle_loss(
            Some(FailureOutput::Processor { faults: 2 }),
            true,
            Instant::now(),
        );
        assert_eq!(newness.current_status, StateRecovery::Terminal);
        assert!(matches!(
            newness.error,
            Some(ErrorRecovery::Backend(ErrorStream::Processor { faults: 2 }))
        ));
        assert_eq!(count_value.load(Ordering::SeqCst), 0);
        drop(output_result.close_and_recover().unwrap());
    }

    #[test]
    fn repeated_no_progress_failure_uses_budget_even_when_pause_is_available() {
        let library = LibraryPipewire::load_data().unwrap();
        let config = ConfigurationOutput::new(48_000, 128, 4096).unwrap();
        let (processor, count_value) = create_owner();
        let mut output_result =
            OutputRecoverable::new(library, config, policy(), processor, count_loss);
        let startup_state = Instant::now();
        for step in 0..2 {
            let newness = output_result.handle_loss(
                Some(FailureOutput::FormatDifferent),
                true,
                startup_state + Duration::from_secs(step),
            );
            assert_eq!(newness.current_status, StateRecovery::Waiting);
        }
        let newness = output_result.handle_loss(
            Some(FailureOutput::FormatDifferent),
            true,
            startup_state + Duration::from_secs(2),
        );
        assert_eq!(newness.current_status, StateRecovery::Terminal);
        assert!(matches!(
            newness.error,
            Some(ErrorRecovery::FailuresPersistent {
                cause: Some(FailureOutput::FormatDifferent)
            })
        ));
        assert_eq!(count_value.load(Ordering::SeqCst), 1);
        drop(output_result.close_and_recover().unwrap());
    }

    // The stream gave its first block between the two looks of a poll. Its attempt goes on, and no other
    // one starts while it is open.
    #[test]
    fn a_first_block_during_the_connection_starts_no_other_attempt() {
        let library = LibraryPipewire::load_data().unwrap();
        let config = ConfigurationOutput::new(48_000, 128, 4096).unwrap();
        let (processor, _count) = create_owner();
        let mut output_result =
            OutputRecoverable::new(library, config, policy(), processor, count_loss);
        let start = Instant::now();
        output_result.open_window(start).unwrap();
        let pane = output_result.pane.as_mut().unwrap();
        pane.start_attempt(start, policy()).unwrap();
        output_result.current_status = StateRecovery::Connecting;
        let later = start + Duration::from_millis(1);
        let update = output_result.handle_state(StateOutput::Connecting, None, 1, later);
        assert!(update.is_none());
        let step = output_result.pane.as_ref().unwrap().step(later, policy());
        assert!(matches!(step, Ok(Step::Wait)));
        let update = output_result.handle_state(StateOutput::Playing, None, 1, later);
        assert_eq!(
            update.unwrap().current_status,
            StateRecovery::AvailableStatus
        );
    }

    #[test]
    fn pausing_without_delivery_does_not_advance_attempts_or_renew_deadline() {
        let library = LibraryPipewire::load_data().unwrap();
        let config = ConfigurationOutput::new(48_000, 128, 4096).unwrap();
        let (processor, count_value) = create_owner();
        let mut output_result =
            OutputRecoverable::new(library, config, policy(), processor, count_loss);
        let startup_state = Instant::now();
        output_result.open_window(startup_state).unwrap();
        output_result
            .pane
            .as_mut()
            .unwrap()
            .start_attempt(startup_state, policy())
            .unwrap();
        output_result.handle_state(
            StateOutput::Paused,
            None,
            0,
            startup_state + Duration::from_millis(100),
        );
        let lost = output_result.handle_loss(
            Some(FailureOutput::Queue(-32)),
            true,
            startup_state + Duration::from_millis(200),
        );
        assert_eq!(lost.current_status, StateRecovery::Waiting);
        let expires = output_result.pane.as_ref().unwrap().expires;
        assert_eq!(
            output_result.pane.as_ref().unwrap().upcoming,
            startup_state + policy().spacing_interval
        );
        assert_eq!(
            output_result
                .refresh_configuration(startup_state + Duration::from_millis(300))
                .current_status,
            StateRecovery::Waiting
        );
        assert_eq!(output_result.pane.as_ref().unwrap().attempts, 1);
        output_result.handle_state(
            StateOutput::Paused,
            None,
            0,
            startup_state + Duration::from_millis(400),
        );
        output_result.handle_state(
            StateOutput::ClosedItem,
            None,
            0,
            startup_state + Duration::from_millis(500),
        );
        assert_eq!(output_result.pane.as_ref().unwrap().expires, expires);
        assert_eq!(count_value.load(Ordering::SeqCst), 1);
        // A healthy pause may last without a sink; a new loss does not extend its deadline.
        output_result.handle_state(StateOutput::Paused, None, 0, expires);
        let exhausted = output_result
            .handle_state(StateOutput::ClosedItem, None, 0, expires)
            .unwrap();
        assert_eq!(exhausted.current_status, StateRecovery::Terminal);
        assert!(matches!(
            exhausted.error,
            Some(ErrorRecovery::TimeoutExhausted)
        ));
        drop(output_result.close_and_recover().unwrap());
    }

    #[test]
    fn repeated_pause_and_close_exhaust_budget_on_real_path() {
        let library = LibraryPipewire::load_data().unwrap();
        let config = ConfigurationOutput::new(48_000, 128, 4096).unwrap();
        let (processor, count_value) = create_owner();
        let mut output_result =
            OutputRecoverable::new(library, config, policy(), processor, count_loss);
        let startup_state = Instant::now();
        for attempt in 0..3 {
            let currently = startup_state + Duration::from_secs(attempt);
            let paused = output_result
                .handle_state(StateOutput::Paused, None, 0, currently)
                .unwrap();
            assert_eq!(paused.current_status, StateRecovery::AvailableStatus);
            let closed_item = output_result
                .handle_state(StateOutput::ClosedItem, None, 0, currently)
                .unwrap();
            if attempt < 2 {
                assert_eq!(closed_item.current_status, StateRecovery::Waiting);
            } else {
                assert_eq!(closed_item.current_status, StateRecovery::Terminal);
                assert!(matches!(
                    closed_item.error,
                    Some(ErrorRecovery::FailuresPersistent { cause: None })
                ));
            }
        }
        assert_eq!(count_value.load(Ordering::SeqCst), 1);
        drop(output_result.close_and_recover().unwrap());
    }

    #[test]
    fn repeated_pause_and_connection_timeout_exhaust_refresh_budget() {
        let library = LibraryPipewire::load_data().unwrap();
        let config = ConfigurationOutput::new(48_000, 128, 4096).unwrap();
        let (processor, _) = create_owner();
        let mut output_result =
            OutputRecoverable::new(library, config, policy(), processor, without_action);
        let startup_state = Instant::now();
        for attempt in 0..3 {
            let currently = startup_state + Duration::from_secs(attempt * 4);
            assert_eq!(
                output_result
                    .handle_state(StateOutput::Paused, None, 0, currently)
                    .unwrap()
                    .current_status,
                StateRecovery::AvailableStatus
            );
            let mut pane = Pane::new(currently, policy()).unwrap();
            pane.start_attempt(currently, policy()).unwrap();
            output_result.pane = Some(pane);
            output_result.current_status = StateRecovery::Connecting;
            let outcome = output_result.refresh_configuration(currently + Duration::from_secs(3));
            if attempt < 2 {
                assert_eq!(outcome.current_status, StateRecovery::Waiting);
                assert!(matches!(
                    outcome.error,
                    Some(ErrorRecovery::Backend(ErrorStream::NoAvailable))
                ));
            } else {
                assert_eq!(outcome.current_status, StateRecovery::Terminal);
                assert!(matches!(
                    outcome.error,
                    Some(ErrorRecovery::FailuresPersistent { cause: None })
                ));
            }
        }
        drop(output_result.close_and_recover().unwrap());
    }

    #[test]
    fn shutdown_after_progress_starts_new_budget() {
        let library = LibraryPipewire::load_data().unwrap();
        let config = ConfigurationOutput::new(48_000, 128, 4096).unwrap();
        let (processor, _) = create_owner();
        let mut output_result =
            OutputRecoverable::new(library, config, policy(), processor, without_action);
        let currently = Instant::now();
        output_result.failures_without_progress = policy().maximum_attempts;
        assert_eq!(
            output_result
                .handle_state(StateOutput::Playing, None, 1, currently)
                .unwrap()
                .current_status,
            StateRecovery::AvailableStatus
        );
        assert_eq!(
            output_result
                .handle_state(StateOutput::ClosedItem, None, 0, currently)
                .unwrap()
                .current_status,
            StateRecovery::Waiting
        );
        drop(output_result.close_and_recover().unwrap());
    }

    #[test]
    fn progress_and_shutdown_between_probes_reset_budget() {
        let library = LibraryPipewire::load_data().unwrap();
        let config = ConfigurationOutput::new(48_000, 128, 4096).unwrap();
        let (processor, _) = create_owner();
        let mut output_result =
            OutputRecoverable::new(library, config, policy(), processor, without_action);
        output_result.failures_without_progress = policy().maximum_attempts;
        let now = Instant::now();
        let mut spent = Pane::new(now, policy()).unwrap();
        spent.attempts = policy().maximum_attempts;
        spent.action_executed = true;
        output_result.pane = Some(spent);
        let outcome = output_result
            .handle_state(StateOutput::ClosedItem, None, 1, now)
            .unwrap();
        assert_eq!(outcome.current_status, StateRecovery::Waiting);
        assert_eq!(output_result.failures_without_progress, 1);
        // the last attempt gave sound, so this loss tries again
        let pane = output_result.pane.as_ref().unwrap();
        assert!(pane.action_executed);
        assert!(matches!(pane.step(now, policy()), Ok(Step::Attempt)));
        drop(output_result.close_and_recover().unwrap());
    }

    #[test]
    fn process_buffer_alone_resets_budget() {
        let library = LibraryPipewire::load_data().unwrap();
        let config = ConfigurationOutput::new(48_000, 128, 4096).unwrap();
        let (processor, _) = create_owner();
        let mut output_result =
            OutputRecoverable::new(library, config, policy(), processor, without_action);
        output_result.failures_without_progress = 2;
        output_result.observe_progress(StateOutput::Playing, 0, Instant::now());
        assert_eq!(output_result.failures_without_progress, 2);
        output_result.observe_progress(StateOutput::Playing, 1, Instant::now());
        assert_eq!(output_result.failures_without_progress, 0);
        drop(output_result.close_and_recover().unwrap());
    }

    #[test]
    fn policy_distinguishes_transport_and_internal_failures() {
        for cause in [
            FailureOutput::FormatDifferent,
            FailureOutput::BufferNotWritable,
            FailureOutput::Queue(-32),
        ] {
            assert!(cause.recoverable());
            assert!(matches!(
                error_failure(cause),
                ErrorStream::FailureOutput(_)
            ));
        }
        for cause in [
            FailureOutput::StateNative,
            FailureOutput::QueueInvalidates(-22),
            FailureOutput::Return(-5),
            FailureOutput::Protocol,
            FailureOutput::Panic,
            FailureOutput::Bridge,
            FailureOutput::Processor { faults: 1 },
        ] {
            assert!(!cause.recoverable());
        }
        assert!(matches!(
            error_failure(FailureOutput::Processor { faults: 2 }),
            ErrorStream::Processor { faults: 2 }
        ));
    }

    #[test]
    fn terminal_configuration_error_is_not_retried_and_keeps_processor() {
        let library = LibraryPipewire::load_data().unwrap();
        let configuration = ConfigurationOutput::stereo(48_000, 128, 4096).unwrap();
        let (processor, destructions) = create_owner();
        let mut output_result =
            OutputRecoverable::new(library, configuration, policy(), processor, without_action);
        let startup_state = Instant::now();

        let first_element = output_result.refresh_configuration(startup_state);
        assert_eq!(first_element.current_status, StateRecovery::Terminal);
        assert!(matches!(
            first_element.error,
            Some(ErrorRecovery::Backend(ErrorStream::Configuration))
        ));
        assert_eq!(destructions.load(Ordering::SeqCst), 0);

        let second_item =
            output_result.refresh_configuration(startup_state + Duration::from_secs(1));
        assert_eq!(second_item.current_status, StateRecovery::Terminal);
        assert!(second_item.error.is_none());
        assert_eq!(destructions.load(Ordering::SeqCst), 0);

        let restored = output_result.close_and_recover().unwrap().unwrap();
        assert_eq!(destructions.load(Ordering::SeqCst), 0);
        drop(restored);
        assert_eq!(destructions.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn callback_error_reports_count_instead_of_generic_unavailability() {
        let library = LibraryPipewire::load_data().unwrap();
        let configuration = ConfigurationOutput::new(48_000, 128, 4096).unwrap();
        let (processor, destructions) = create_owner();
        let mut output_result =
            OutputRecoverable::new(library, configuration, policy(), processor, without_action);
        let newness = output_result.finish_per_error_output(2);
        assert_eq!(newness.current_status, StateRecovery::Terminal);
        assert!(matches!(
            newness.error,
            Some(ErrorRecovery::Backend(ErrorStream::Processor { faults: 2 }))
        ));
        assert!(
            output_result
                .refresh_configuration(Instant::now())
                .error
                .is_none()
        );
        assert_eq!(destructions.load(Ordering::SeqCst), 0);
        drop(output_result.close_and_recover().unwrap().unwrap());
        assert_eq!(destructions.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn backward_clock_is_terminal_and_preserves_processor() {
        let library = LibraryPipewire::load_data().unwrap();
        let configuration = ConfigurationOutput::new(48_000, 128, 4096).unwrap();
        let (processor, destructions) = create_owner();
        let mut output_result =
            OutputRecoverable::new(library, configuration, policy(), processor, without_action);
        let last_item = Instant::now();
        // Prepares the temporary state to activate the public invalid-clock branch.
        output_result.last_update = Some(last_item);

        let first_element = output_result
            .refresh_configuration(last_item.checked_sub(Duration::from_millis(1)).unwrap());
        assert_eq!(first_element.current_status, StateRecovery::Terminal);
        assert!(matches!(
            first_element.error,
            Some(ErrorRecovery::ClockInvalid)
        ));
        assert_eq!(destructions.load(Ordering::SeqCst), 0);

        let second_item = output_result.refresh_configuration(last_item + Duration::from_secs(1));
        assert_eq!(second_item.current_status, StateRecovery::Terminal);
        assert!(second_item.error.is_none());
        assert_eq!(destructions.load(Ordering::SeqCst), 0);

        let restored = output_result.close_and_recover().unwrap().unwrap();
        assert_eq!(destructions.load(Ordering::SeqCst), 0);
        drop(restored);
        assert_eq!(destructions.load(Ordering::SeqCst), 1);
    }
}
