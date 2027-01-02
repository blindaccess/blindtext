//! The events that are asked of the registry, and how they are given up.

use std::time::Duration;

use infrastructure_dbus::{RequestBus, decode_response_empties};

use crate::event_list::{RECORD_DESTINATION, RECORD_PATH, RULES_ADD_MATCH, session_events};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_REGISTRY, METHOD_ORG_A11Y_ATSPI_REGISTRY_DEREGISTER_EVENT,
};
use crate::registration_events::{
    SIGNATURE_UNREGISTER_EVENT, register_event, write_unregister_event,
};
use crate::session::{Call, ErrorSession, SessionBus};

/// One request of the diagnostic listener. Whoever makes them can stop between two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegistrationStep {
    /// The signals of an interface are sent to this connection.
    Rule(&'static str),
    /// The registry asks the applications for an event.
    Event(&'static str),
    /// The same for one that was already asked, so that the applications of now hear it again.
    EventAgain(&'static str),
}

impl RegistrationStep {
    /// What subscribes the diagnostic listener to every supported session event.
    pub fn all() -> impl Iterator<Item = Self> {
        let events = session_events().iter().copied().map(Self::Event);
        RULES_ADD_MATCH.into_iter().map(Self::Rule).chain(events)
    }

    /// What asks again for every event: `DeregisterEvent` and then `RegisterEvent` with the properties.
    /// at-spi sends the requested properties only through the `EventListenerRegistered` signal;
    /// repeating the registration emits it again, now also for applications already open.
    pub fn again() -> impl Iterator<Item = Self> {
        session_events().iter().copied().map(Self::EventAgain)
    }

    /// Makes the request.
    ///
    /// # Errors
    /// It failed.
    pub fn take(self, accessibility: &mut SessionBus) -> Result<(), ErrorSession> {
        match self {
            Self::Rule(rule) => register_rule(accessibility, rule),
            Self::Event(name) => register_event(accessibility, name).map(drop),
            Self::EventAgain(name) => {
                unregister_event(accessibility, name)?;
                register_event(accessibility, name).map(drop)
            }
        }
    }
}

// Ask the bus for the signals of one interface.
fn register_rule(accessibility: &mut SessionBus, rule: &'static str) -> Result<(), ErrorSession> {
    accessibility.call_bus(RequestBus::AddMatch(rule), |correspondence| {
        Ok(decode_response_empties(correspondence)?)
    })
}

/// One `AddMatch` per event interface. The rules live on the connection; a new connection (for
/// example, after the bus restarts) needs them again.
///
/// # Errors
/// One of the requests failed.
pub fn register_rules(accessibility: &mut SessionBus) -> Result<(), ErrorSession> {
    RULES_ADD_MATCH
        .into_iter()
        .try_for_each(|rule| register_rule(accessibility, rule))
}

/// One `RegisterEvent` per initial event, without touching the `AddMatch` rules: this is what must
/// be repeated when registration is available again, because the rules live on the bus.
///
/// # Errors
/// One of the requests failed.
pub fn register_events_in_record(accessibility: &mut SessionBus) -> Result<(), ErrorSession> {
    for &event_name in session_events() {
        register_event(accessibility, event_name)?;
    }
    Ok(())
}

/// One `DeregisterEvent` for one event, for all applications.
fn unregister_event(accessibility: &mut SessionBus, event_name: &str) -> Result<(), ErrorSession> {
    accessibility.invoke(
        Call {
            destination: Some(RECORD_DESTINATION),
            path: RECORD_PATH,
            interface: INTERFACE_ORG_A11Y_ATSPI_REGISTRY,
            member: METHOD_ORG_A11Y_ATSPI_REGISTRY_DEREGISTER_EVENT,
            signature: SIGNATURE_UNREGISTER_EVENT.as_bytes(),
        },
        |output_writer| write_unregister_event(output_writer, event_name),
        |correspondence| Ok(decode_response_empties(correspondence)?),
    )
}

/// Deadline for each `DeregisterEvent` on exit: short, because exiting cannot wait for a
/// registration that does not answer.
pub const TIMEOUT_DEREGISTRATION: Duration = Duration::from_millis(500);

/// How many `DeregisterEvent` were made on exit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SummaryDeregistration {
    /// Events that the registration confirmed.
    pub unregistered: usize,
    /// Events that were not requested or not confirmed.
    pub skipped_items: usize,
}

/// One `DeregisterEvent` per initial event, with `deadline` for each request. It is a courtesy on a
/// normal exit, never something one depends on to be clean: if the process dies, at-spi removes the
/// listener when its name leaves the bus. The first failure cuts the batch, because a registration
/// that does not answer would not answer the rest, and exiting cannot cost one deadline per event.
/// It never returns an error: what could not be done is counted as skipped.
pub fn unregister_events(
    accessibility: &mut SessionBus,
    deadline: Duration,
) -> SummaryDeregistration {
    accessibility.set_timeout(deadline);
    let mut unregistered = 0;
    for &event_name in session_events() {
        if unregister_event(accessibility, event_name).is_err() {
            break;
        }
        unregistered += 1;
    }
    SummaryDeregistration {
        unregistered,
        skipped_items: session_events().len() - unregistered,
    }
}
