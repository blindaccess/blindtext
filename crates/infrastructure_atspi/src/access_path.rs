//! Steps of the connection to at-spi over a [`SessionBus`]: address, state, desktop, applications
//! and event registration.
//!
//! All of this runs once at startup, with allocations allowed. Events do not go through here.

use std::time::Duration;

use infrastructure_dbus::{EndRequest, ErrorCable, MessageText, Reader, Writer};

use crate::batch::read_whole_property;
use crate::bus_address::{
    DESTINATION_BUS_ACCESSIBILITY, INTERFACE_BUS_ACCESSIBILITY, MEMBER_GET_DIRECTION,
    PATH_BUS_ACCESSIBILITY, SIGNATURE_RESPONSE_DIRECTION, SourceDirection,
    VARIABLE_DIRECTION_ACCESSIBILITY, VARIABLE_DIRECTION_SESSION, decode_response_direction,
    direction_from_environment,
};
use crate::generated::properties::{
    read_property_org_a11y_atspi_application_atspi_version,
    read_property_org_a11y_atspi_application_toolkit_name,
    read_property_org_a11y_atspi_application_toolkit_version,
    read_property_org_a11y_atspi_application_version,
    write_request_get_org_a11y_atspi_application_atspi_version,
    write_request_get_org_a11y_atspi_application_toolkit_name,
    write_request_get_org_a11y_atspi_application_toolkit_version,
    write_request_get_org_a11y_atspi_application_version,
};
use crate::session::{Call, ErrorSession, SessionBus};

mod activation;
mod applications;
mod registration;
pub use activation::{ResultActivation, activate_if_does_missing, read_enabled, write_enabled};
pub use applications::list_applications;
pub(crate) use applications::{read_children, request_applications};
pub use registration::{
    RegistrationStep, SummaryDeregistration, TIMEOUT_DEREGISTRATION, register_events_in_record,
    register_rules, unregister_events,
};

const INTERFACE_PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const INTERFACE_APPLICATION: &str = "org.a11y.atspi.Application";

/// The two environment variables that decide where the bus is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BusEnvironment {
    /// Value of `AT_SPI_BUS_ADDRESS`.
    pub accessibility: Option<String>,
    /// Value of `DBUS_SESSION_BUS_ADDRESS`.
    pub session: Option<String>,
}

impl BusEnvironment {
    /// Reads the process variables. A value that is not valid text counts as absent.
    #[must_use]
    pub fn of_process() -> Self {
        Self {
            accessibility: std::env::var(VARIABLE_DIRECTION_ACCESSIBILITY).ok(),
            session: std::env::var(VARIABLE_DIRECTION_SESSION).ok(),
        }
    }
}

/// The open connections: the accessibility bus and, if any, the session bus.
pub struct AccessibilityConnection {
    /// Bus where events travel and the registry is queried.
    pub accessibility: SessionBus,
    /// Session bus, for `IsEnabled`. Missing if the address came from the environment and there is
    /// no session.
    pub session: Option<SessionBus>,
    /// Why the session bus did not open, when the accessibility bus could do without it.
    pub session_failure: Option<ErrorSession>,
    /// Where the address came from.
    pub origin_state: SourceDirection,
    /// The address of the accessibility bus.
    pub direction_value: String,
}

impl AccessibilityConnection {
    /// Turns the accessibility on through the session bus, if there is one and it was off.
    ///
    /// # Errors
    /// The session bus did not open or did not answer. The accessibility bus works without it.
    pub fn activate(&mut self) -> Result<Option<ResultActivation>, ErrorSession> {
        if let Some(error) = self.session_failure.take() {
            return Err(error);
        }
        self.session
            .as_mut()
            .map(activate_if_does_missing)
            .transpose()
    }
}

/// Opens the accessibility bus: `AT_SPI_BUS_ADDRESS` if it exists; otherwise, `GetAddress` on the
/// session bus.
///
/// `signals` receives the signals from the accessibility bus on its loop thread.
///
/// # Errors
/// There is no address, or some connection fails or the `GetAddress` call fails.
pub fn connect_bus_accessibility<F>(
    environment: &BusEnvironment,
    deadline: Duration,
    signals: F,
) -> Result<AccessibilityConnection, ErrorSession>
where
    F: FnMut(&MessageText<'_>) + Send + 'static,
{
    connect_for_consumer(environment, deadline, signals, std::thread::current())
}

/// Opens the accessibility bus for another thread, the one that its results and signals wake.
pub(crate) fn connect_for_consumer<F>(
    environment: &BusEnvironment,
    deadline: Duration,
    signals: F,
    consumer: std::thread::Thread,
) -> Result<AccessibilityConnection, ErrorSession>
where
    F: FnMut(&MessageText<'_>) + Send + 'static,
{
    let opened = environment
        .session
        .as_deref()
        .map(|direction_value| SessionBus::open_resource(direction_value, deadline, |_| {}))
        .transpose();
    // The session bus is only needed when nobody says where the accessibility bus is.
    let explicit = direction_from_environment(environment.accessibility.as_deref());
    let (direction_value, origin_state, session, session_failure) =
        if let Some(direction_value) = explicit {
            let (session, failure) = match opened {
                Ok(session) => (session, None),
                Err(error) => (None, Some(error)),
            };
            let origin_state = SourceDirection::Environment;
            (direction_value.to_owned(), origin_state, session, failure)
        } else {
            let mut session =
                opened?.ok_or(ErrorSession::WithoutDirection(VARIABLE_DIRECTION_SESSION))?;
            let direction_value = get_direction(&mut session)?;
            let origin_state = SourceDirection::BusSession;
            (direction_value, origin_state, Some(session), None)
        };
    let accessibility = SessionBus::open_bus_for(&direction_value, deadline, signals, consumer)?;
    Ok(AccessibilityConnection {
        accessibility,
        session,
        session_failure,
        origin_state,
        direction_value,
    })
}

/// Asks for the address with `org.a11y.Bus.GetAddress`; the service starts the bus if needed.
///
/// # Errors
/// The call fails or the reply brings an empty address.
pub fn get_direction(session: &mut SessionBus) -> Result<String, ErrorSession> {
    let direction_value = session.invoke(
        Call {
            destination: Some(DESTINATION_BUS_ACCESSIBILITY),
            path: PATH_BUS_ACCESSIBILITY,
            interface: INTERFACE_BUS_ACCESSIBILITY,
            member: MEMBER_GET_DIRECTION,
            signature: b"",
        },
        |_| Ok(()),
        |correspondence| Ok(decode_response_direction(correspondence)?.to_owned()),
    )?;
    debug_assert_eq!(SIGNATURE_RESPONSE_DIRECTION, "s");
    if direction_value.is_empty() {
        return Err(ErrorSession::DirectionEmpties);
    }
    Ok(direction_value)
}

/// reference to an accessible object: bus name and path, both owned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessibleObject {
    pub sender: String,
    pub path: String,
}

/// What each application says about itself. A datum the application does not answer stays `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataApplication {
    pub name_toolkit: Option<String>,
    pub version_toolkit: Option<String>,
    pub version: Option<String>,
    pub version_atspi: Option<String>,
    /// Some request expired: the application does not answer and the rest were not requested.
    pub without_response: bool,
}

type WriteProperty = fn(&mut Writer<'_>) -> Result<(), ErrorCable>;
type ReadProperty = for<'a> fn(&mut Reader<'a>) -> Result<Option<&'a str>, ErrorCable>;

/// Requests a text property of the `Application` interface. A failure counts as a missing datum; an
/// expired deadline is noted in `deadline_elapsed` and cuts the requests that follow, so that a hung
/// application costs one deadline and not one per property.
fn property_application(
    accessibility: &mut SessionBus,
    application_layer: &AccessibleObject,
    deadline_elapsed: &mut bool,
    author: WriteProperty,
    read_from: ReadProperty,
) -> Option<String> {
    if *deadline_elapsed {
        return None;
    }
    let response = accessibility.invoke(
        Call {
            destination: Some(&application_layer.sender),
            path: application_layer.path.as_bytes(),
            interface: INTERFACE_PROPERTIES,
            member: "Get",
            signature: b"ss",
        },
        author,
        |correspondence| Ok(read_whole_property(correspondence, read_from)?.map(str::to_owned)),
    );
    match response {
        Ok(data_record) => data_record,
        Err(ErrorSession::WithoutResponse(EndRequest::Deadline)) => {
            *deadline_elapsed = true;
            None
        }
        Err(_) => None,
    }
}

/// Reads `ToolkitName`, `ToolkitVersion`, `Version` and `AtspiVersion` from an application. If one
/// request expires, the missing ones are not made and `without_response` is set to `true`.
pub fn read_data_application(
    accessibility: &mut SessionBus,
    application_layer: &AccessibleObject,
) -> DataApplication {
    debug_assert_eq!(INTERFACE_APPLICATION, "org.a11y.atspi.Application");
    let mut deadline_elapsed = false;
    let name_toolkit = property_application(
        accessibility,
        application_layer,
        &mut deadline_elapsed,
        write_request_get_org_a11y_atspi_application_toolkit_name,
        read_property_org_a11y_atspi_application_toolkit_name,
    );
    let version_toolkit = property_application(
        accessibility,
        application_layer,
        &mut deadline_elapsed,
        write_request_get_org_a11y_atspi_application_toolkit_version,
        read_property_org_a11y_atspi_application_toolkit_version,
    );
    let version = property_application(
        accessibility,
        application_layer,
        &mut deadline_elapsed,
        write_request_get_org_a11y_atspi_application_version,
        read_property_org_a11y_atspi_application_version,
    );
    let version_atspi = property_application(
        accessibility,
        application_layer,
        &mut deadline_elapsed,
        write_request_get_org_a11y_atspi_application_atspi_version,
        read_property_org_a11y_atspi_application_atspi_version,
    );
    DataApplication {
        name_toolkit,
        version_toolkit,
        version,
        version_atspi,
        without_response: deadline_elapsed,
    }
}
