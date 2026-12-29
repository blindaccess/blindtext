//! One attempt to connect with the accessibility bus. After a loss it runs in its own thread, because a
//! bus that answers late would hold the keys of the user.

use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::thread::{self, Thread};
use std::time::Duration;

use crate::access_path::{BusEnvironment, ResultActivation, connect_for_consumer, register_rules};
use crate::event_channel::{ReceiverEvents, create_channel_for};
use crate::service::ErrorAtspi;
use crate::session::{ErrorSession, SessionBus};
use infrastructure_dbus::MessageText;

/// The accessibility bus with its channel, and what the session bus said about the accessibility.
pub(super) struct Established {
    pub(super) accessibility: SessionBus,
    pub(super) direction_value: String,
    pub(super) receiver: ReceiverEvents,
    pub(super) activation: Result<Option<ResultActivation>, ErrorSession>,
}

/// An attempt that goes on in its thread.
pub(super) struct Attempt(Receiver<Result<Established, ErrorAtspi>>);

impl Attempt {
    /// Starts it, and wakes this thread at its end.
    pub(super) fn start(environment: BusEnvironment, deadline: Duration, slots: usize) -> Self {
        let (ended, outcome) = sync_channel(1);
        let consumer = thread::current();
        // without a thread the attempt has failed, and the next one comes in its time
        let _ = thread::Builder::new()
            .name("atspi-reconnect".to_owned())
            .spawn(move || {
                let _ = ended.send(establish(&environment, deadline, slots, &consumer));
                consumer.unpark();
            });
        Self(outcome)
    }

    /// How it ended, or nothing while it goes on.
    pub(super) fn outcome(&self) -> Option<Result<Established, ErrorAtspi>> {
        match self.0.try_recv() {
            Ok(outcome) => Some(outcome),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(ErrorAtspi::Channel(String::new()))),
        }
    }
}

/// Connects with the bus, turns the accessibility on if needed and asks for the signals, which wake
/// `consumer`. Without the session bus accessibility cannot be turned on, but an accessibility bus that
/// was already opened works anyway.
///
/// If `AT_SPI_BUS_ADDRESS` is set and fails, it tries again by asking the session bus for the address:
/// after a restart the process variable kept the old address.
pub(super) fn establish(
    environment: &BusEnvironment,
    deadline: Duration,
    slots: usize,
    consumer: &Thread,
) -> Result<Established, ErrorAtspi> {
    let mut candidates = vec![environment.clone()];
    if environment.accessibility.is_some() && environment.session.is_some() {
        candidates.push(BusEnvironment {
            accessibility: None,
            session: environment.session.clone(),
        });
    }
    let mut last_entry: Option<ErrorSession> = None;
    for candidate in candidates {
        let (mut emitter, receiver) = create_channel_for(slots, consumer.clone())
            .map_err(|error| ErrorAtspi::Channel(error.to_string()))?;
        let signals = move |signal: &MessageText<'_>| emitter.publish_value(signal);
        match connect_for_consumer(&candidate, deadline, signals, consumer.clone()) {
            Ok(mut connection) => {
                // Preserve the launch transition without an extra bus request.
                let activation = connection.activate();
                register_rules(&mut connection.accessibility)?;
                return Ok(Established {
                    accessibility: connection.accessibility,
                    direction_value: connection.direction_value,
                    receiver,
                    activation,
                });
            }
            Err(error) => last_entry = Some(error),
        }
    }
    Err(last_entry.map_or(ErrorAtspi::Channel(String::new()), ErrorAtspi::from))
}
