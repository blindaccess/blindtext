//! Mirror service: joins the mirror with the connection to the accessibility bus.
//!
//! - Calls `Cache.GetItems` on each application when it is detected or when `Cache.Ready` arrives.
//! - Applies each signal to the mirror, and notices which applications arrive and leave.
//! - Opens the direct connection of each application, and closes it when it leaves.
//! - Builds the focus batch: what is missing to present an object, in a single round of requests.
//!
//! Requests block the thread that makes them, with a deadline. Loading and the batch run on the
//! event consumer's thread; while they wait, events pile up in the channel ring.

use crate::application_latency::add_to;
use std::time::Duration;

use accessible_mirror::{LimitsMirror, Mirror};

use crate::access_path::{
    AccessibleObject, DataApplication, SummaryDeregistration, list_applications,
    read_data_application, unregister_events,
};
pub use crate::application_latency::LatencyApplication;
use crate::session::SessionBus;
use crate::straight::ReasonWithoutDirect;

mod application_health;
mod batch;
mod bus_replacement;
mod connections;
mod deferred_cache;
mod deferred_registration;
mod events;
mod focus_reconnection;
mod labels;
mod latencies;
mod registration_deferred;
mod reports;
#[cfg(all(test, target_os = "linux"))]
mod scripted;
mod startup_discovery;
mod timing_values;
mod without_cache;
pub use batch::*;
use connections::DirectConnection;
pub use events::sort_batch;
pub use reports::{
    AtspiServiceConfig, AtspiServiceStats, ErrorAtspi, ReportLoad, StateDirect, SummaryApplication,
};
pub use timing_values::{HandledSignal, TimeHandler, TimesHandlers};
/// Maximum request rounds in one batch: one for each level that must be discovered.
const ROUNDS_MAXIMUM: usize = 12;
/// Maximum objects per round: what fits in flight at once.
const OBJECTS_PER_ROUND: usize = 8;
/// Maximum height of the walk up through parents.
const HEIGHT_MAXIMUM: usize = 48;
/// Applications that are no longer asked for the cache after failing.
const WITHOUT_CACHE_MAXIMUM: usize = 128;

/// The mirror and everything needed to keep it up to date.
pub struct ServiceMirror {
    mirror: Mirror,
    limits: LimitsMirror,
    bus: SessionBus,
    bus_address: String,
    direct_routes: Vec<DirectConnection>,
    without_cache: Vec<String>,
    latencies: Vec<LatencyApplication>,
    configuration: AtspiServiceConfig,
    draft: Vec<u8>,
    summary_statistics: AtspiServiceStats,
    /// Toolkit or name of each application, to group measurements (f06.037).
    labels: labels::Labels,
    registration_deferred: registration_deferred::RecordDeferred,
    focus_reconnection: focus_reconnection::FocusInReconnection,
    deferred_cache: deferred_cache::CacheDeferred,
    deferred_registration: deferred_registration::AdditionDeferred,
}

impl ServiceMirror {
    /// Creates the service with the accessibility bus session and its address.
    ///
    /// # Errors
    /// Invalid limits, or out of memory.
    pub fn new(
        bus: SessionBus,
        bus_address: String,
        limits: LimitsMirror,
        configuration: AtspiServiceConfig,
    ) -> Result<Self, ErrorAtspi> {
        let mut service = Self {
            mirror: Mirror::new(limits)?,
            limits,
            bus,
            bus_address,
            direct_routes: Vec::new(),
            without_cache: Vec::new(),
            latencies: Vec::new(),
            configuration,
            draft: Vec::new(),
            summary_statistics: AtspiServiceStats::default(),
            labels: labels::Labels::default(),
            registration_deferred: registration_deferred::RecordDeferred::new(),
            focus_reconnection: focus_reconnection::FocusInReconnection::default(),
            deferred_cache: deferred_cache::CacheDeferred::new(limits.applications),
            deferred_registration: deferred_registration::AdditionDeferred::new(
                limits.applications,
            ),
        };
        service.bus.set_timeout(configuration.timeout_request);
        Ok(service)
    }

    /// The mirror, to query it.
    #[must_use]
    pub const fn mirror(&self) -> &Mirror {
        &self.mirror
    }

    /// The accessibility bus session.
    pub fn bus(&mut self) -> &mut SessionBus {
        &mut self.bus
    }

    /// Counters.
    #[must_use]
    pub const fn summary_statistics(&self) -> AtspiServiceStats {
        self.summary_statistics
    }

    /// Lists the desktop applications and adds them to the mirror one by one. One that fails is
    /// listed in the summary with its error and does not stop the others.
    ///
    /// # Errors
    /// The applications could not be listed.
    pub fn discover(&mut self) -> Result<Vec<SummaryApplication>, ErrorAtspi> {
        let applications = list_applications(&mut self.bus)?;
        let mut summaries = Vec::with_capacity(applications.len());
        for application_layer in &applications {
            summaries.push(self.incorporate(application_layer));
        }
        Ok(summaries)
    }

    /// Registers the application, detects its direct connection, and loads its cache.
    pub fn incorporate(&mut self, application_layer: &AccessibleObject) -> SummaryApplication {
        let summary = self.incorporate_without_note(application_layer);
        self.note_label(application_layer, &summary);
        if summary.loading.is_err() {
            // It stays registered without a cache, with its direct connection: its events pass the
            // filter and the focus batch fills its objects.
            self.remember_without_cache(&summary.bus);
        }
        summary
    }

    fn incorporate_without_note(
        &mut self,
        application_layer: &AccessibleObject,
    ) -> SummaryApplication {
        let bus = application_layer.sender.clone();
        let project_data = if self.omitted_item(&bus) {
            DataApplication::default()
        } else {
            read_data_application(&mut self.bus, application_layer)
        };
        if project_data.without_response {
            self.mark_without_response(&bus);
        }
        let (loading, over_threshold) = match self.mirror.register_application(&bus) {
            Ok(_) => {
                let straight = self.detect_direct(&bus);
                let (loading, over_threshold) = self.load_cache_report(&bus);
                return SummaryApplication {
                    bus,
                    project_data,
                    loading,
                    over_threshold,
                    straight,
                };
            }
            Err(error) => (Err(error.to_string()), false),
        };
        SummaryApplication {
            bus,
            project_data,
            loading,
            over_threshold,
            straight: StateDirect::Without(ReasonWithoutDirect::WithoutDirection),
        }
    }

    fn load_cache_report(&mut self, bus: &str) -> (Result<ReportLoad, String>, bool) {
        match self.load_cache(bus) {
            Ok(report) => (Ok(report), false),
            Err(ErrorAtspi::ItemsExceeded(bytes)) => {
                (Err(ErrorAtspi::ItemsExceeded(bytes).to_string()), true)
            }
            Err(error) => (Err(error.to_string()), false),
        }
    }

    /// Closes an application's direct connection. Returns `true` if there was one.
    pub(crate) fn close_direct(&mut self, bus: &str) -> bool {
        let is_its_own = |route: &mut DirectConnection| route.bus_application == bus;
        let mut closed = false;
        for connection in self.direct_routes.extract_if(.., is_its_own) {
            // Closing returns the loop's error, which at this point changes nothing.
            let _ = connection.session.shut();
            add_to(&mut self.summary_statistics.direct_closed, 1);
            closed = true;
        }
        closed
    }

    /// The application has left: it is removed from the mirror and its direct connection is closed.
    pub fn withdraw_application(&mut self, bus: &str) {
        self.deferred_cache.withdraw(&mut self.bus, bus);
        self.deferred_registration.withdraw(&mut self.bus, bus);
        self.without_cache
            .retain(|annotated_item| annotated_item != bus);
        let was = self.mirror.remove_application(bus);
        let had_direct = self.close_direct(bus);
        self.labels.remove_from(bus);
        // The latency list only stores live applications.
        if let Some(item_position) = self.latencies.iter().position(|l| l.bus == bus) {
            self.latencies.swap_remove(item_position);
        }
        if was || had_direct {
            add_to(&mut self.summary_statistics.applications_removed, 1);
        }
    }

    /// Closes all direct connections and the bus session.
    ///
    /// # Errors
    /// The bus loop ended with an error. A failed deregistration goes in the summary.
    pub fn shut(mut self) -> Result<(), ErrorAtspi> {
        let open_items: Vec<String> = self
            .direct_routes
            .iter()
            .map(|d| d.bus_application.clone())
            .collect();
        for bus in open_items {
            self.close_direct(&bus);
        }
        self.bus.shut()?;
        Ok(())
    }

    /// Sends `DeregisterEvent` for the initial events and closes the service. Only for the normal
    /// shutdown by whoever registered the events; nothing depends on the deregistration arriving.
    ///
    /// # Errors
    /// The bus loop ended with an error. A deregistration that fails is not an error: it goes in
    /// the summary.
    pub fn close_unregistering(
        mut self,
        deadline: Duration,
    ) -> Result<SummaryDeregistration, ErrorAtspi> {
        let summary = unregister_events(&mut self.bus, deadline);
        self.shut()?;
        Ok(summary)
    }
}
