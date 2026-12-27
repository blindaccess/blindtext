//! Health of an application: whether it responds or is hung (f04.023).
//!
//! AT-SPI marks as "hung" the application whose request expires and stops waiting for it; here the
//! same, with three states and without querying anything:
//!
//! - `Responde`: no request has ever expired, or it has shown signs of life again.
//! - `Omitida`: it expired recently. Nothing is requested from it until the pause is over.
//! - `APrueba`: the pause is over. One attempt is allowed; if it expires again, the pause doubles
//!   (up to a cap), and if it answers it goes back to `Responde`.
//!
//! Signs of life also come on their own: a signal from the application takes it out of the skip
//! without waiting for the pause. The state machine reserves no memory and does not block; the
//! clock comes in as a parameter to test it.

use std::time::{Duration, Instant};

/// How many times the pause can double: with a base of 2 s, the cap is 32 s.
const DUPLICATIONS_MAXIMUM: u32 = 4;

/// The state an application is in with respect to its requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateHealth {
    Responds,
    /// It is skipped until the pause is over.
    Omitted,
    /// The pause is over: one attempt decides whether it comes back or stays skipped.
    TOTest,
}

/// History of expirations of an application.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HealthApplication {
    /// Expirations in a row, without a reply or a signal in between.
    expirations_consecutive: u32,
    hasta: Option<Instant>,
}

impl HealthApplication {
    /// A healthy application.
    #[must_use]
    pub const fn new_instance() -> Self {
        Self {
            expirations_consecutive: 0,
            hasta: None,
        }
    }

    /// estado a la hora `ahora`.
    #[must_use]
    pub fn current_status(&self, currently: Instant) -> StateHealth {
        match self.hasta {
            None => StateHealth::Responds,
            Some(hasta) if currently < hasta => StateHealth::Omitted,
            Some(_) => StateHealth::TOTest,
        }
    }

    /// `true` if it expired and has not sent a signal since: skipped or on trial.
    #[must_use]
    pub const fn flagged(&self) -> bool {
        self.expirations_consecutive > 0
    }

    /// A request expired: it is skipped during the pause, which grows with consecutive expirations.
    pub fn to_the_expire(&mut self, currently: Instant, pause_base: Duration) {
        self.expirations_consecutive = self.expirations_consecutive.saturating_add(1);
        let duplications = (self.expirations_consecutive - 1).min(DUPLICATIONS_MAXIMUM);
        let pause = pause_base.saturating_mul(1_u32 << duplications);
        // A clock that does not support addition leaves the mark without a deadline: it is not
        // skipped.
        self.hasta = currently.checked_add(pause);
    }

    /// It answered a request or sent a signal. Returns `true` if it was marked.
    pub fn to_the_give_life(&mut self) -> bool {
        let was = self.flagged();
        *self = Self::new_instance();
        was
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    const BASE: Duration = Duration::from_secs(2);

    fn en(startup_state: Instant, seconds: u64) -> Instant {
        startup_state + Duration::from_secs(seconds)
    }

    #[test]
    fn new_application_gets_a_reply() {
        let currently = Instant::now();
        let health = HealthApplication::new_instance();
        assert_eq!(health.current_status(currently), StateHealth::Responds);
        assert!(!health.flagged());
    }

    #[test]
    fn expired_request_is_skipped_then_pause_and_test_continue() {
        let t0 = Instant::now();
        let mut health = HealthApplication::new_instance();
        health.to_the_expire(t0, BASE);
        assert!(health.flagged());
        assert_eq!(health.current_status(t0), StateHealth::Omitted);
        assert_eq!(health.current_status(en(t0, 1)), StateHealth::Omitted);
        assert_eq!(health.current_status(en(t0, 2)), StateHealth::TOTest);
        // On trial, it stays marked until it answers.
        assert!(health.flagged());
    }

    #[test]
    fn test_reply_recovers_application() {
        let t0 = Instant::now();
        let mut health = HealthApplication::new_instance();
        health.to_the_expire(t0, BASE);
        assert!(health.to_the_give_life());
        assert_eq!(health.current_status(t0), StateHealth::Responds);
        assert!(!health.flagged());
        // A healthy application that shows signs of life does not count as recovered.
        assert!(!health.to_the_give_life());
    }

    #[test]
    fn alive_transition_exits_default_without_waiting_for_pause() {
        let t0 = Instant::now();
        let mut health = HealthApplication::new_instance();
        health.to_the_expire(t0, BASE);
        assert_eq!(health.current_status(en(t0, 1)), StateHealth::Omitted);
        assert!(health.to_the_give_life());
        assert_eq!(health.current_status(en(t0, 1)), StateHealth::Responds);
    }

    #[test]
    fn test_expiry_doubles_pause_up_to_limit() {
        let t0 = Instant::now();
        let mut health = HealthApplication::new_instance();
        let mut currently = t0;
        let mut expected_items = Vec::new();
        for _ in 0..7 {
            health.to_the_expire(currently, BASE);
            let hasta = health.hasta.unwrap();
            expected_items.push(hasta.duration_since(currently).as_secs());
            currently = hasta;
            assert_eq!(health.current_status(currently), StateHealth::TOTest);
        }
        // 2, 4, 8, 16, 32, and the cap stays the same.
        assert_eq!(expected_items, [2, 4, 8, 16, 32, 32, 32]);
    }

    #[test]
    fn pause_returns_to_baseline_after_recovery() {
        let t0 = Instant::now();
        let mut health = HealthApplication::new_instance();
        health.to_the_expire(t0, BASE);
        health.to_the_expire(en(t0, 2), BASE);
        health.to_the_give_life();
        health.to_the_expire(en(t0, 10), BASE);
        assert_eq!(health.current_status(en(t0, 11)), StateHealth::Omitted);
        assert_eq!(health.current_status(en(t0, 12)), StateHealth::TOTest);
    }
}
