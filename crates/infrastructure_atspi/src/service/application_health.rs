//! Which applications answer in time, and what to do when one of them answers again.

use crate::application_latency::add_to;
use std::time::Instant;

use infrastructure_dbus::MessageText;

use super::ServiceMirror;

impl ServiceMirror {
    /// A request to the application timed out: it is skipped during the pause.
    pub(crate) fn mark_without_response(&mut self, bus: &str) {
        let pause = self.configuration.pause_without_response;
        if let Some(latency) = self.latency_of(bus) {
            let was = latency.without_response();
            latency.health.to_the_expire(Instant::now(), pause);
            if !was {
                add_to(&mut self.summary_statistics.marked_without_response, 1);
            }
        }
    }

    /// The application answered or sent a signal. What it did not say while it was busy, such as
    /// its toolkit or its address, is asked again.
    pub(crate) fn give_life(&mut self, bus: &str) {
        let unnamed = |service: &Self| {
            let label = service.label_of(bus);
            label.and_then(|label| label.toolkit()).is_none()
        };
        if self.restore_health(bus)
            && (self.deferred_registration.take_unfinished(bus) || unnamed(self))
            && self.mirror.application_layer(bus).is_some()
            && !self.deferred_registration.incorporating(bus)
        {
            self.deferred_registration.schedule(bus);
        }
    }

    /// The application replied or sent a signal: if it was marked, it returns to normal.
    pub(crate) fn restore_health(&mut self, bus: &str) -> bool {
        let recovered_state = self
            .latencies
            .iter_mut()
            .find(|l| l.without_response() && l.bus == bus)
            .is_some_and(|latency| {
                add_to(&mut latency.recoveries, 1);
                latency.health.to_the_give_life()
            });
        add_to(
            &mut self.summary_statistics.restored_items,
            u32::from(recovered_state),
        );
        recovered_state
    }

    /// A signal from a marked application is a sign of life. Without reservations: it checks the
    /// header and, only among the marked ones, compares the sender.
    pub(super) fn give_life_per_signal(&mut self, correspondence: &MessageText<'_>) {
        let sender = correspondence
            .masthead()
            .data_fields
            .sender
            .and_then(|r| r.text().ok());
        if let Some(sender) = sender {
            self.give_life(sender);
        }
    }
}
