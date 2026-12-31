//! How long and how many times the output tries to come back.

use std::time::{Duration, Instant};

use super::ErrorRecovery;

#[derive(Debug, Clone, Copy)]
pub struct PolicyRecovery {
    pub(super) spacing_interval: Duration,
    pub(super) timeout_total: Duration,
    pub(super) timeout_connection: Duration,
    pub(super) maximum_attempts: u32,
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
pub(super) enum Step {
    Wait,
    Attempt,
    ExpireConnection,
}

/// The time and the attempts of one episode without sound.
pub(super) struct Pane {
    pub(super) expires: Instant,
    pub(super) upcoming: Instant,
    pub(super) connection: Option<Instant>,
    pub(super) attempts: u32,
    pub(super) action_executed: bool,
}

impl Pane {
    pub(super) fn new(currently: Instant, policy: PolicyRecovery) -> Result<Self, ErrorRecovery> {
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

    pub(super) fn check_timeout(&self, currently: Instant) -> Result<(), ErrorRecovery> {
        if currently >= self.expires {
            Err(ErrorRecovery::TimeoutExhausted)
        } else {
            Ok(())
        }
    }

    pub(super) fn step(
        &self,
        currently: Instant,
        policy: PolicyRecovery,
    ) -> Result<Step, ErrorRecovery> {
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

    pub(super) fn start_attempt(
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
