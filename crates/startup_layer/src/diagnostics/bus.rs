//! common opening of the mirror service for the commands that read the accessibility bus.

use std::time::Duration;

use infrastructure_atspi::access_path::BusEnvironment;
use infrastructure_atspi::mirror::LimitsMirror;
use infrastructure_atspi::service::{AtspiServiceConfig, ErrorService};
use infrastructure_atspi::service_reconnectable::{
    OptionsReconnectable, PolicyReconnection, ServiceReconnectable,
};
use infrastructure_atspi::straight::VARIABLE_DISABLE_DIRECT;

/// the service with its channel and its reconnection, with the process environment as the source of
/// the bus.
pub type Live = ServiceReconnectable<fn() -> BusEnvironment>;

/// deadline of each preparation request.
const TIMEOUT_REQUEST: Duration = Duration::from_secs(5);
/// events waiting in the ring while the main thread works.
const SLOTS_EVENTS: usize = 4096;
/// applications that fit in the mirror.
const APPLICATIONS: usize = 64;
/// objects per application that the mirror keeps.
const OBJECTS_PER_APPLICATION: usize = 16_384;
/// bytes of texts per application that the mirror keeps.
const BYTES_ARENA: usize = 8_388_608;

/// connects to the environment's accessibility bus and sets up the mirror with its production
/// limits.
///
/// # Errors
/// could not connect, register the events or set up the service.
pub fn open_live() -> Result<Live, ErrorService> {
    let disable = std::env::var(VARIABLE_DISABLE_DIRECT).ok();
    ServiceReconnectable::open_resource(
        BusEnvironment::of_process as fn() -> BusEnvironment,
        OptionsReconnectable {
            slots_channel: SLOTS_EVENTS,
            timeout_connection: TIMEOUT_REQUEST,
            limits: LimitsMirror {
                applications: APPLICATIONS,
                objects_per_application: OBJECTS_PER_APPLICATION,
                bytes_arena: BYTES_ARENA,
            },
            configuration: AtspiServiceConfig::with_environment(disable.as_deref()),
            policy: PolicyReconnection::default(),
            require_record: true,
        },
    )
}
