//! The loss of the accessibility bus and the change to a new one.

use crate::application_latency::add_to;
use accessible_mirror::Mirror;

use super::{ErrorAtspi, ServiceMirror, labels};
use crate::session::SessionBus;

impl ServiceMirror {
    /// Notes that the connection to the accessibility bus was lost.
    pub const fn note_bus_lost(&mut self) {
        add_to(&mut self.summary_statistics.lost_buses, 1);
    }

    /// Notes a reconnection attempt that failed.
    pub const fn note_reconnection_failed(&mut self) {
        add_to(&mut self.summary_statistics.reconnections_failed, 1);
    }

    /// Replaces the bus session with a new one, because the bus restarted. What depended on the old
    /// session stops being valid and is discarded: direct connections are closed, the mirror is
    /// emptied (the unique names of the applications belonged to the previous bus), and the notes
    /// of applications without cache or that were slow are erased. Registry recovery is scheduled
    /// for the following rounds. It can also be called via [`discover`](Self::discover).
    ///
    /// # Errors
    /// The new mirror could not be built; in that case the old session is kept.
    pub(crate) fn replace_bus(
        &mut self,
        bus: SessionBus,
        bus_address: String,
    ) -> Result<(), ErrorAtspi> {
        let mirror = Mirror::new(self.limits)?;
        let open_items: Vec<String> = self
            .direct_routes
            .iter()
            .map(|d| d.bus_application.clone())
            .collect();
        for application_layer in open_items {
            self.close_direct(&application_layer);
        }
        let former = std::mem::replace(&mut self.bus, bus);
        // The old session was already down: its close error changes nothing.
        let _ = former.shut();
        self.mirror = mirror;
        self.bus_address = bus_address;
        self.without_cache.clear();
        self.latencies.clear();
        self.labels = labels::Labels::default();
        self.deferred_cache.replace_session();
        self.deferred_registration.replace_session();
        self.registration_deferred.replace_session();
        self.focus_reconnection.begin_state();
        self.bus.set_timeout(self.configuration.timeout_request);
        add_to(&mut self.summary_statistics.reconnected_buses, 1);
        Ok(())
    }
}
