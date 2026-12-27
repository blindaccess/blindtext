//! Mirror service: joins the mirror with the connection to the accessibility bus.
//!
//! - Calls `Cache.GetItems` on each application when it is detected or when `Cache.Ready` arrives.
//! - Applies each signal to the mirror, and notices which applications arrive and leave.
//! - Opens the direct connection of each application, and closes it when it leaves.
//! - Builds the focus batch: what is missing to present an object, in a single round of requests.
//!
//! Requests block the thread that makes them, with a deadline. Loading and the batch run on the
//! event consumer's thread; while they wait, events pile up in the channel ring.

use std::time::{Duration, Instant};

use infrastructure_dbus::{EndRequest, ErrorCable};
use thiserror::Error;

use crate::access_path::{
    AccessibleObject, DataApplication, SummaryDeregistration, list_applications,
    read_data_application, unregister_events,
};
use crate::application_latency::BatchMeasured;
pub use crate::application_latency::LatencyApplication;
use crate::batch::Query;
use crate::cache::{ErrorCache, FormatCache};
use crate::deadline_adaptive::LimitsTimeout;
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_APPLICATION,
    METHOD_ORG_A11Y_ATSPI_APPLICATION_GET_APPLICATION_BUS_ADDRESS,
};
use crate::generated::responses::read_response_org_a11y_atspi_application_get_application_bus_address;
use crate::health::StateHealth;
use crate::mirror::{ErrorMirror, LimitsMirror, Mirror, SummaryLoad};
use crate::session::{ErrorSession, OptionsSession, SessionBus};
use crate::straight::{ReasonWithoutDirect, decide_direct, direct_disabled};

mod application_health;
mod batch;
mod connections;
mod deferred_cache;
mod deferred_registration;
mod events;
mod focus_reconnection;
mod labels;
mod registration_deferred;
mod timing_values;
mod without_cache;
pub use batch::*;
use connections::DirectConnection;
pub use events::sort_batch;
pub use labels::{LabelApplication, SourceLabel};
pub use timing_values::{HandlerService, TimeHandler, TimesHandlers};
/// Path of the root of each application.
const PATH_ROOT: &[u8] = b"/org/a11y/atspi/accessible/root";
/// Maximum request rounds in one batch: one for each level that must be discovered.
const ROUNDS_MAXIMUM: usize = 12;
/// Maximum objects per round: what fits in flight at once.
const OBJECTS_PER_ROUND: usize = 8;
/// Maximum height of the walk up through parents.
const HEIGHT_MAXIMUM: usize = 48;
/// Most applications with a known latency. A healthy one makes room.
const LATENCIES_MAXIMUM: usize = 128;
/// Applications that are no longer asked for the cache after failing.
const WITHOUT_CACHE_MAXIMUM: usize = 128;

/// Why a service operation failed.
#[derive(Debug, Error)]
pub enum ErrorService {
    #[error(transparent)]
    Session(#[from] ErrorSession),
    #[error(transparent)]
    Mirror(#[from] ErrorMirror),
    #[error("la respuesta de GetItems no se pudo leer: {0}")]
    Cache(#[from] ErrorCache),
    #[error("la respuesta de GetItems no entra en el búfer de {0} bytes")]
    ItemsExceeded(usize),
    #[error("la aplicación no responde y se la saltea por ahora")]
    Omitted,
    #[error("no se pudo crear el canal de eventos: {0}")]
    Channel(String),
}

/// Service deadlines and options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtspiServiceConfig {
    /// Deadline for `GetItems` and for standalone requests.
    pub timeout_request: Duration,
    /// Longest deadline of a focus batch, and the one of an application without a history. The
    /// others have their own, down to the floor.
    pub timeout_batch: Duration,
    /// Floor of the adapted deadline of a focus batch.
    pub floor_timeout_batch: Duration,
    /// The deadline is the largest recent batch this many times.
    pub margin_timeout_batch: u32,
    /// A batch that takes longer than this marks the application as slow.
    pub threshold_slow: Duration,
    /// How long an application that timed out is left alone, so that it costs its deadline once.
    /// The pause doubles up to 16 times.
    pub pause_without_response: Duration,
    /// Value of `ATSPI_DISABLE_P2P`: turns off direct connections.
    pub direct_disabled: bool,
}

impl AtspiServiceConfig {
    /// Default deadlines and the `ATSPI_DISABLE_P2P` value it receives.
    #[must_use]
    pub fn with_environment(disable_p2p: Option<&str>) -> Self {
        Self {
            timeout_request: Duration::from_secs(5),
            timeout_batch: Duration::from_millis(250),
            floor_timeout_batch: Duration::from_millis(20),
            margin_timeout_batch: 2,
            threshold_slow: Duration::from_millis(100),
            pause_without_response: Duration::from_secs(2),
            direct_disabled: direct_disabled(disable_p2p),
        }
    }

    /// Floor, ceiling, and margin of the adapted deadline of a focus batch.
    #[must_use]
    pub const fn limits_timeout_batch(&self) -> LimitsTimeout {
        LimitsTimeout {
            floor: self.floor_timeout_batch,
            ceiling: self.timeout_batch,
            margin: self.margin_timeout_batch,
        }
    }
}

/// What happened with an application's direct connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StateDirect {
    /// Opened: requests to this application do not go through the bus.
    Open,
    /// Not opened, for this reason.
    Sin(ReasonWithoutDirect),
    /// The application reported an address but it could not be opened.
    Failure(String),
    /// The application did not respond at the address.
    WithoutResponse(String),
}

/// What was measured when an application's cache was loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReportLoad {
    pub summary: SummaryLoad,
    /// Bytes of the `GetItems` reply, header included.
    pub bytes: usize,
    pub value_format: FormatCache,
    pub duration: Duration,
}

/// An application added to the mirror.
#[derive(Debug)]
pub struct SummaryApplication {
    pub bus: String,
    pub project_data: DataApplication,
    pub loading: Result<ReportLoad, String>,
    /// `GetItems` did not fit in the session buffer.
    pub over_threshold: bool,
    pub straight: StateDirect,
}

/// What happened in a focus batch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResultBatch {
    /// Request rounds made, each one a round trip.
    pub round_trips: usize,
    pub requests: usize,
    pub replies_received: usize,
    pub expired_items: usize,
    pub faults: usize,
    /// Objects that were asked for something.
    pub objects: usize,
    /// The deadline expired: the mirror has what arrived and nothing more.
    pub deadline_elapsed: bool,
    /// The application answered, and the object has more ancestors than the rounds of one batch.
    pub too_deep: bool,
    /// The walk up reached a window or the root.
    pub complete_item: bool,
    pub duration: Duration,
}

/// Service counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AtspiServiceStats {
    /// Budget and overruns when applying signals to the mirror.
    pub timing_values: TimesHandlers,
    pub load_counts: u32,
    /// Loads whose reply did not fit in the buffer.
    pub exceeded_limits: u32,
    /// The largest `GetItems` reply that fit, in bytes.
    pub items_maximum: usize,
    pub lots: u32,
    pub round_trips: u32,
    pub direct_open: u32,
    pub direct_closed: u32,
    pub applications_removed: u32,
    /// Events discarded by the header filter, without decoding the body: they are from applications
    /// the mirror does not know.
    pub events_filtered: u32,
    /// Arrivals that `children-changed` told on the desktop.
    pub additions_desktop: u32,
    /// `Socket.Available` notices from the registry (it is available, perhaps again).
    pub record_available: u32,
    /// Times that, after that notice, events were registered again and applications rediscovered
    /// without error.
    pub repeated_registrations: u32,
    /// Times that one of those two steps failed.
    pub registrations_failed: u32,
    /// Departures that `children-changed` told on the desktop.
    pub removals_desktop: u32,
    /// Departures announced by `NameOwnerChanged`, even if the application had already left.
    pub removals_owner: u32,
    /// Times an application stopped responding.
    pub marked_without_response: u32,
    /// Times a marked application showed signs of life again.
    pub restored_items: u32,
    /// Times the connection to the accessibility bus was lost (the bus restarted or died).
    pub lost_buses: u32,
    /// Times the accessibility bus was reconnected and the session replaced.
    pub reconnected_buses: u32,
    /// Reconnection attempts that failed and are repeated with growing delay.
    pub reconnections_failed: u32,
}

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
    pub fn new_item(
        bus: SessionBus,
        bus_address: String,
        limits: LimitsMirror,
        configuration: AtspiServiceConfig,
    ) -> Result<Self, ErrorService> {
        let mut service = Self {
            mirror: Mirror::new_item(limits)?,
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
            registration_deferred: registration_deferred::RecordDeferred::new_item(),
            focus_reconnection: focus_reconnection::FocusInReconnection::default(),
            deferred_cache: deferred_cache::CacheDeferred::new_item(limits.applications),
            deferred_registration: deferred_registration::AdditionDeferred::new_item(
                limits.applications,
            ),
        };
        service.bus.set_timeout(configuration.timeout_request);
        Ok(service)
    }

    /// Notes that the connection to the accessibility bus was lost.
    pub const fn note_bus_lost(&mut self) {
        self.summary_statistics.lost_buses += 1;
    }

    /// Notes a reconnection attempt that failed.
    pub const fn note_reconnection_failed(&mut self) {
        self.summary_statistics.reconnections_failed += 1;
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
    ) -> Result<(), ErrorService> {
        let mirror = Mirror::new_item(self.limits)?;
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
        self.summary_statistics.reconnected_buses += 1;
        Ok(())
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

    /// contadores.
    #[must_use]
    pub const fn summary_statistics(&self) -> AtspiServiceStats {
        self.summary_statistics
    }

    /// How each application responded to a batch it was sent.
    #[must_use]
    pub fn latencies(&self) -> &[LatencyApplication] {
        &self.latencies
    }

    /// `true` if the application has an open direct connection.
    #[must_use]
    pub fn has_direct(&self, bus: &str) -> bool {
        self.direct_routes.iter().any(|d| d.bus_application == bus)
    }

    /// Lists the desktop applications and adds them to the mirror one by one. One that fails is
    /// listed in the summary with its error and does not stop the others.
    ///
    /// # Errors
    /// The applications could not be listed.
    pub fn discover(&mut self) -> Result<Vec<SummaryApplication>, ErrorService> {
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
            straight: StateDirect::Sin(ReasonWithoutDirect::WithoutDirection),
        }
    }

    fn load_cache_report(&mut self, bus: &str) -> (Result<ReportLoad, String>, bool) {
        match self.load_cache(bus) {
            Ok(report) => (Ok(report), false),
            Err(ErrorService::ItemsExceeded(bytes)) => {
                (Err(ErrorService::ItemsExceeded(bytes).to_string()), true)
            }
            Err(error) => (Err(error.to_string()), false),
        }
    }

    /// Asks the application for its own address and opens the direct connection if it differs from
    /// the bus. Respects `ATSPI_DISABLE_P2P`.
    pub(crate) fn detect_direct(&mut self, bus: &str) -> StateDirect {
        if self.configuration.direct_disabled {
            return StateDirect::Sin(ReasonWithoutDirect::Disabled);
        }
        if self.has_direct(bus) {
            return StateDirect::Open;
        }
        if self.omitted_item(bus) {
            return StateDirect::WithoutResponse(ErrorService::Omitted.to_string());
        }
        let direction_value = self.bus.invoke(
            bus,
            PATH_ROOT,
            INTERFACE_ORG_A11Y_ATSPI_APPLICATION,
            METHOD_ORG_A11Y_ATSPI_APPLICATION_GET_APPLICATION_BUS_ADDRESS,
            b"",
            |_| Ok(()),
            |correspondence| {
                let (direction_value,) =
                    read_response_org_a11y_atspi_application_get_application_bus_address(
                        &mut correspondence.message_body(),
                    )?;
                Ok(direction_value.to_owned())
            },
        );
        let direction_value = match direction_value {
            Ok(direction_value) => {
                self.give_life(bus);
                direction_value
            }
            Err(error) => {
                if matches!(error, ErrorSession::WithoutResponse(EndRequest::Deadline)) {
                    self.mark_without_response(bus);
                } else if matches!(error, ErrorSession::ErrorRemote(_)) {
                    self.give_life(bus);
                }
                return StateDirect::WithoutResponse(error.to_string());
            }
        };
        if let Err(reason_code) = decide_direct(false, &direction_value, &self.bus_address) {
            return StateDirect::Sin(reason_code);
        }
        match SessionBus::open_with(
            &direction_value,
            self.configuration.timeout_request,
            OptionsSession::straight(),
            |_| {},
        ) {
            Ok(session) => {
                self.keep_direct(bus, session);
                StateDirect::Open
            }
            Err(error) => StateDirect::Failure(error.to_string()),
        }
    }

    /// Closes an application's direct connection. Returns `true` if there was one.
    pub(crate) fn close_direct(&mut self, bus: &str) -> bool {
        let is_its_own = |route: &mut DirectConnection| route.bus_application == bus;
        let mut closed = false;
        for connection in self.direct_routes.extract_if(.., is_its_own) {
            // Closing returns the loop's error, which at this point changes nothing.
            let _ = connection.session.shut();
            self.summary_statistics.direct_closed += 1;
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
            self.summary_statistics.applications_removed += 1;
        }
    }

    /// A signal from an application the mirror does not know, or its `Ready`: it is added, unless
    /// it has already failed before.
    fn detect_application(&mut self, bus: &str, cache_list: bool) {
        if cache_list {
            // With the cache ready, it is tried again even if it failed before.
            self.without_cache.retain(|b| b != bus);
        }
        if self.without_cache.iter().any(|b| b == bus) {
            return;
        }
        if self.mirror.application_layer(bus).is_some() {
            if cache_list && !self.deferred_registration.incorporating(bus) {
                self.schedule_reload_cache(bus);
            }
        } else if self.mirror.register_application(bus).is_ok() {
            self.deferred_registration.schedule(bus);
        }
    }

    /// The application's latency entry, creating it if needed. With the list full, it releases the
    /// first healthy application; if all are marked, it notes nothing and returns `None`.
    fn latency_of(&mut self, bus: &str) -> Option<&mut LatencyApplication> {
        let item_position =
            if let Some(item_position) = self.latencies.iter().position(|l| l.bus == bus) {
                item_position
            } else {
                if self.latencies.len() >= LATENCIES_MAXIMUM {
                    let healthy = self.latencies.iter().position(|l| !l.without_response())?;
                    self.latencies.swap_remove(healthy);
                }
                let ceiling = self.configuration.timeout_batch;
                self.latencies
                    .push(LatencyApplication::new_instance(bus, ceiling));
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

    fn note_latency(&mut self, bus: &str, batch: BatchMeasured, outcome: &ResultBatch) {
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
    fn timeout_of_next_batch(&self, bus: &str) -> Duration {
        self.latencies
            .iter()
            .find(|l| l.bus == bus)
            .map_or(self.configuration.timeout_batch, |l| l.timeout_next)
    }

    /// Measures a finished batch, for the statistics and for its application.
    fn close_batch(
        &mut self,
        bus: &str,
        startup_state: Instant,
        deadline: Duration,
        outcome: &mut ResultBatch,
    ) {
        outcome.duration = startup_state.elapsed();
        self.summary_statistics.lots += 1;
        self.summary_statistics.round_trips +=
            u32::try_from(outcome.round_trips).unwrap_or(u32::MAX);
        let measured = BatchMeasured {
            duration: outcome.duration,
            timeout_used: deadline,
            deadline_elapsed: outcome.deadline_elapsed,
            with_round_trips: outcome.round_trips > 0,
        };
        self.note_latency(bus, measured, outcome);
    }

    /// Measures `cantidad` round trips of `GetRole` to an object, over the direct connection or
    /// over the bus. Returns the duration of each.
    ///
    /// # Errors
    /// The application has no direct connection, or some request failed.
    pub fn measure_round_trips(
        &mut self,
        bus: &str,
        file_path: &str,
        quantity: usize,
        per_direct: bool,
    ) -> Result<Vec<Duration>, ErrorService> {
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
            .map_err(|_| crate::mirror::ErrorMirror::WithoutMemory)?;
        for _ in 0..quantity {
            let startup_state = Instant::now();
            session.call_to(
                destination,
                file_path.as_bytes(),
                Query::Role.interface(),
                Query::Role.member(),
                b"",
                |_| Ok::<(), ErrorCable>(()),
                |_| Ok(()),
            )?;
            durations.push(startup_state.elapsed());
        }
        Ok(durations)
    }

    /// Closes all direct connections and the bus session.
    ///
    /// # Errors
    /// The bus loop ended with an error. A failed deregistration goes in the summary.
    pub fn shut(mut self) -> Result<(), ErrorService> {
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
    ) -> Result<SummaryDeregistration, ErrorService> {
        let summary = unregister_events(&mut self.bus, deadline);
        self.shut()?;
        Ok(summary)
    }
}
