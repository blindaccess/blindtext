//! How long each application takes to answer, and which ones are left alone for a while.

use crate::application_latency::add_to;
use std::time::{Duration, Instant};

use application_layer::queries::ResultBatch;
use infrastructure_dbus::ErrorCable;

use super::{ErrorAtspi, ServiceMirror};
use crate::application_latency::{BatchMeasured, LatencyApplication};
use crate::batch::Query;
use crate::health::StateHealth;
use crate::session::{Call, ErrorSession};

/// Most applications with a known latency. A healthy one makes room.
const LATENCIES_MAXIMUM: usize = 128;

impl ServiceMirror {
    /// How each application responded to a batch it was sent.
    #[must_use]
    pub fn latencies(&self) -> &[LatencyApplication] {
        &self.latencies
    }

    /// The application's latency entry, creating it if needed. With the list full, it releases the
    /// first healthy application; if all are marked, it notes nothing and returns `None`.
    pub(super) fn latency_of(&mut self, bus: &str) -> Option<&mut LatencyApplication> {
        let item_position =
            if let Some(item_position) = self.latencies.iter().position(|l| l.bus == bus) {
                item_position
            } else {
                if self.latencies.len() >= LATENCIES_MAXIMUM {
                    let healthy = self.latencies.iter().position(|l| !l.without_response())?;
                    self.latencies.swap_remove(healthy);
                }
                let ceiling = self.configuration.timeout_batch;
                self.latencies.push(LatencyApplication::new(bus, ceiling));
                self.latencies.len() - 1
            };
        self.latencies.get_mut(item_position)
    }

    /// `true` if the application timed out a request recently and is still being skipped.
    #[must_use]
    pub fn omitted_item(&self, bus: &str) -> bool {
        let currently = Instant::now();
        self.latencies
            .iter()
            .any(|l| l.bus == bus && l.current_status(currently) == StateHealth::Omitted)
    }

    /// Applications currently skipped, for diagnostics.
    pub fn applications_omitted(&self) -> impl Iterator<Item = &LatencyApplication> {
        let currently = Instant::now();
        self.latencies
            .iter()
            .filter(move |l| l.current_status(currently) == StateHealth::Omitted)
    }

    pub(super) fn note_latency(&mut self, bus: &str, batch: BatchMeasured, outcome: &ResultBatch) {
        let threshold = self.configuration.threshold_slow;
        let limits = self.configuration.limits_timeout_batch();
        let deadline_elapsed = outcome.deadline_elapsed;
        if let Some(latency) = self.latency_of(bus) {
            latency.note_batch(batch, threshold, &limits);
        }
        if deadline_elapsed {
            self.mark_without_response(bus);
        } else if outcome.replies_received > 0 {
            self.give_life(bus);
        }
    }

    /// Applications that responded late, from the slowest to the least slow.
    #[must_use]
    pub fn applications_slow(&self) -> Vec<&LatencyApplication> {
        let mut slow_responses: Vec<_> = self
            .latencies
            .iter()
            .filter(|l| {
                l.sluggish_items > 0
                    || l.expired_items > 0
                    || l.without_response()
                    || l.recoveries > 0
            })
            .collect();
        slow_responses.sort_by_key(|latency| std::cmp::Reverse(latency.worse));
        slow_responses
    }

    /// The application's deadline based on its latest batches; without history, the ceiling.
    pub(super) fn timeout_of_next_batch(&self, bus: &str) -> Duration {
        self.latencies
            .iter()
            .find(|l| l.bus == bus)
            .map_or(self.configuration.timeout_batch, |l| l.timeout_next)
    }

    /// Measures a finished batch, for the statistics and for its application.
    pub(super) fn close_batch(
        &mut self,
        bus: &str,
        startup_state: Instant,
        deadline: Duration,
        outcome: &mut ResultBatch,
    ) {
        outcome.duration = startup_state.elapsed();
        add_to(&mut self.summary_statistics.lots, 1);
        add_to(
            &mut self.summary_statistics.round_trips,
            u32::try_from(outcome.round_trips).unwrap_or(u32::MAX),
        );
        let measured = BatchMeasured {
            duration: outcome.duration,
            timeout_used: deadline,
            deadline_elapsed: outcome.deadline_elapsed,
            with_round_trips: outcome.round_trips > 0,
        };
        self.note_latency(bus, measured, outcome);
    }

    /// Measures `quantity` round trips of `GetRole` to an object, over the direct connection or
    /// over the bus. Returns the duration of each.
    ///
    /// # Errors
    /// The application has no direct connection, or some request failed.
    pub fn measure_round_trips(
        &mut self,
        bus: &str,
        path: &str,
        quantity: usize,
        per_direct: bool,
    ) -> Result<Vec<Duration>, ErrorAtspi> {
        let Self {
            bus: session_bus,
            direct_routes,
            ..
        } = self;
        let (session, destination) = if per_direct {
            let connection = direct_routes
                .iter_mut()
                .find(|d| d.bus_application == bus)
                .ok_or(ErrorSession::WithoutDirection("conexión directa"))?;
            (&mut connection.session, None)
        } else {
            (session_bus, Some(bus))
        };
        let mut durations = Vec::new();
        durations
            .try_reserve_exact(quantity)
            .map_err(|_| accessible_mirror::ErrorMirror::WithoutMemory)?;
        for _ in 0..quantity {
            let startup_state = Instant::now();
            session.invoke(
                Call {
                    destination,
                    path: path.as_bytes(),
                    interface: Query::Role.interface(),
                    member: Query::Role.member(),
                    signature: b"",
                },
                |_| Ok::<(), ErrorCable>(()),
                |_| Ok(()),
            )?;
            durations.push(startup_state.elapsed());
        }
        Ok(durations)
    }
}
