//! the mirror with its event channel and the reconnection to the accessibility bus (f04.024).
//!
//! when the accessibility bus dies or restarts, its loop ends and the channel's sender goes with
//! it. the consumer sees it because the receiver is disconnected once drained. so this owner, which
//! composes session, channel and service, does what startup did: asks for the address again (it may
//! have changed), connects, repeats the `AddMatch` rules and the `RegisterEvent`s, empties the
//! mirror and rediscovers the applications. direct connections are closed and reopened as each
//! application is rediscovered.
//!
//! the consumer keeps a single handle: this type. the session and the channel are replaced
//! internally.
//!
//! there is no own thread or sleeping wait: [`atender`](ServiceReconnectable::manage) is called in
//! the consumer's loop, makes at most one attempt per call and respects a growing wait between
//! attempts (from `espera_inicial` to `espera_maxima`, with no attempt cap: a reader who gives up
//! leaves the user without a computer). an attempt blocks the thread while it lasts: in the worst
//! case a few `plazo_conexion` deadlines (connect, request the address, `AddMatch`; the first
//! failure cuts the attempt) plus, once connected, the registry and rediscovery with the normal
//! deadline of the service's requests; a hung application costs one deadline and is skipped
//! (`salud`). meanwhile the events wait in the ring.
//!
//! announcing with voice is pending phase f11, which does not yet exist: `atender` returns the
//! typed fact ([`NoticeBus`]) so the application layer can announce it.

use std::time::{Duration, Instant};

use crate::access_path::{
    BusEnvironment, ResultActivation, SummaryDeregistration, connect_bus_accessibility,
    register_rules,
};
use crate::batch_events::BatchEvents;
use crate::event_channel::{ReceiverEvents, create_channel_events};
use crate::mirror::LimitsMirror;
use crate::registration_events::register_event;
use crate::service::{AtspiServiceConfig, ErrorService, ServiceMirror};
use crate::session::{ErrorSession, SessionBus};

/// what happened to the accessibility bus. it is what the application layer must announce with
/// voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeBus {
    /// the connection was lost: the mirror is out of date and no events arrive until reconnection.
    Lost,
    /// it reconnected: the mirror was emptied and the applications are rediscovered.
    Reconnected,
}

/// whether the connection to the accessibility bus is alive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusState {
    Connected,
    /// lost; retried when `proximo_intento` arrives.
    Lost,
}

/// wait and deadlines of the reconnection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PolicyReconnection {
    /// wait before the first attempt after losing the bus; doubles on each failure.
    pub wait_initial: Duration,
    /// cap on the wait between attempts.
    pub wait_maximum: Duration,
    /// deadline of each step of the connection (connect, address, greeting, rules).
    pub timeout_connection: Duration,
}

impl Default for PolicyReconnection {
    fn default() -> Self {
        Self {
            wait_initial: Duration::from_millis(100),
            wait_maximum: Duration::from_secs(5),
            timeout_connection: Duration::from_secs(1),
        }
    }
}

impl PolicyReconnection {
    /// wait after `fallos` consecutive failed attempts (the first waits `espera_inicial`).
    #[must_use]
    pub fn wait_after(&self, failures: u32) -> Duration {
        let factor = 1_u32.checked_shl(failures.min(16)).unwrap_or(u32::MAX);
        self.wait_initial
            .saturating_mul(factor)
            .min(self.wait_maximum)
    }
}

/// with what the service is assembled.
#[derive(Clone, Copy, Debug)]
pub struct OptionsReconnectable {
    /// slots of the event channel; reserved when each channel is created.
    pub slots_channel: usize,
    /// deadline of the steps of the first connection.
    pub timeout_connection: Duration,
    pub limits: LimitsMirror,
    pub configuration: AtspiServiceConfig,
    pub policy: PolicyReconnection,
    /// the first connection fails if the registry does not accept the `RegisterEvent`s. with
    /// `false` it continues without them and they are repeated when the registry notifies
    /// (`Socket.Available`), as in a reconnection.
    pub require_record: bool,
}

/// the mirror service, its event receiver and the reconnection.
///
/// it is created and used on a single thread: the receiver is bound to the thread that creates each
/// channel, which is the one the loop wakes.
pub struct ServiceReconnectable<P: FnMut() -> BusEnvironment> {
    service: ServiceMirror,
    receiver: ReceiverEvents,
    provider: P,
    options: OptionsReconnectable,
    current_status: BusState,
    failures: u32,
    next_attempt: Instant,
    /// Initial session activation report, absent without a session bus.
    pub initial_activation: Option<ResultActivation>,
    /// Why the session bus could not turn the accessibility on. The reader works without it.
    pub session_failure: Option<ErrorSession>,
}

impl<P: FnMut() -> BusEnvironment> ServiceReconnectable<P> {
    /// connects, registers the events and assembles the service. `proveedor` says where to look for
    /// the bus each time a connection is needed: in production it reads the process environment.
    ///
    /// # Errors
    /// could not connect, register the events or assemble the service. it is not retried here: a
    /// startup without a bus is an error for the caller.
    pub fn open_resource(
        mut provider: P,
        options: OptionsReconnectable,
    ) -> Result<Self, ErrorService> {
        let environment = provider();
        let Established {
            mut accessibility,
            direction_value,
            receiver,
            activation,
        } = establish_connection(
            &environment,
            options.timeout_connection,
            options.slots_channel,
        )?;
        let (initial_activation, session_failure) = match activation {
            Ok(activation) => (activation, None),
            Err(error) => (None, Some(error)),
        };
        register_rules(&mut accessibility)?;
        let (registry, unconfirmed) = subscribe(&mut accessibility, options.require_record)?;
        let mut service = ServiceMirror::new_item(
            accessibility,
            direction_value,
            options.limits,
            options.configuration,
        )?;
        service.know_registry(registry);
        if let Some(index) = unconfirmed {
            service.retry_registration_from(index);
        }
        Ok(Self {
            service,
            receiver,
            provider,
            options,
            current_status: BusState::Connected,
            failures: 0,
            next_attempt: Instant::now(),
            initial_activation,
            session_failure,
        })
    }

    /// the service, to query it and ask it things.
    pub const fn service(&mut self) -> &mut ServiceMirror {
        &mut self.service
    }

    /// the service for reading.
    #[must_use]
    pub const fn service_ref(&self) -> &ServiceMirror {
        &self.service
    }

    /// the state of the connection.
    #[must_use]
    pub const fn current_status(&self) -> BusState {
        self.current_status
    }

    /// empties the batch and fills it with the events of the current channel.
    pub fn populate(&mut self, verification_batch: &mut BatchEvents) -> usize {
        let rescued = self.service.take_focus_in_reconnection();
        verification_batch.fill_with_rescue(&mut self.receiver, rescued)
    }

    /// Sleeps until an event arrives or `limite` expires. It may return earlier, without events.
    pub fn wait_until_ready(&self, upper_bound: Instant) {
        let upper_bound = match self.current_status {
            // lost: wake in time for the next attempt
            BusState::Lost => upper_bound.min(self.next_attempt.max(Instant::now())),
            BusState::Connected => [
                self.service.registration_retry_at(),
                self.service.cache_retry_at(),
            ]
            .into_iter()
            .flatten()
            .fold(upper_bound, Instant::min),
        };
        self.receiver.wait_until_ready(upper_bound);
    }

    /// checks whether the bus was lost and, if it is time, tries to reconnect. returns the new
    /// fact, if there is one. call it on each turn of the consumer's loop, after draining the
    /// channel.
    pub fn manage(&mut self, currently: Instant) -> Option<NoticeBus> {
        match self.current_status {
            BusState::Connected => {
                if !self.receiver.disconnected() {
                    self.service.advance_record_deferred();
                    self.service.advance_addition_deferred();
                    self.service.advance_cache_deferred();
                    return None;
                }
                self.current_status = BusState::Lost;
                self.failures = 0;
                self.next_attempt = currently + self.options.policy.wait_after(0);
                self.service.note_bus_lost();
                Some(NoticeBus::Lost)
            }
            BusState::Lost => {
                if currently < self.next_attempt {
                    return None;
                }
                if self.reconnect().is_ok() {
                    self.current_status = BusState::Connected;
                    self.failures = 0;
                    return Some(NoticeBus::Reconnected);
                }
                self.service.note_reconnection_failed();
                self.failures = self.failures.saturating_add(1);
                self.next_attempt = Instant::now() + self.options.policy.wait_after(self.failures);
                None
            }
        }
    }

    /// one attempt: connects, repeats `AddMatch` and replaces session and channel. the service
    /// schedules the registry recovery for the following turns.
    fn reconnect(&mut self) -> Result<(), ErrorService> {
        let environment = (self.provider)();
        let Established {
            mut accessibility,
            direction_value,
            receiver,
            ..
        } = establish_connection(
            &environment,
            self.options.policy.timeout_connection,
            self.options.slots_channel,
        )?;
        register_rules(&mut accessibility)?;
        self.service.replace_bus(accessibility, direction_value)?;
        self.receiver = receiver;
        Ok(())
    }

    /// closes everything. if the bus is down it does not request deregistration: there is no one to
    /// ask.
    ///
    /// # Errors
    /// The bus loop ended with an error.
    pub fn close_unregistering(
        self,
        deadline: Duration,
    ) -> Result<SummaryDeregistration, ErrorService> {
        if self.current_status == BusState::Lost {
            self.service.shut()?;
            return Ok(SummaryDeregistration {
                unregistered: 0,
                skipped_items: crate::event_list::session_events().len(),
            });
        }
        self.service.close_unregistering(deadline)
    }
}

/// Subscribes to the events, and gives the name of the registry with the first event that it did not
/// confirm. A slow registry gets the missing ones on `Socket.Available` or on the retry.
fn subscribe(
    accessibility: &mut SessionBus,
    require_record: bool,
) -> Result<(String, Option<usize>), ErrorService> {
    let mut registry = String::new();
    for (index, &event) in crate::event_list::reader_events().iter().enumerate() {
        match register_event(accessibility, event) {
            Ok(name) => registry = name,
            Err(error) if require_record => return Err(error.into()),
            Err(_) => return Ok((registry, Some(index))),
        }
    }
    Ok((registry, None))
}

/// The accessibility bus with its channel, and what the session bus said about the accessibility.
struct Established {
    accessibility: SessionBus,
    direction_value: String,
    receiver: ReceiverEvents,
    activation: Result<Option<ResultActivation>, ErrorSession>,
}

/// opens the channel and the connection to the accessibility bus, and activates accessibility if
/// needed. Without the session bus accessibility cannot be activated, but an accessibility bus that
/// was already opened works anyway.
///
/// if `AT_SPI_BUS_ADDRESS` is set and fails, it tries again by asking the session bus for the
/// address: after a restart the process variable kept the old address.
fn establish_connection(
    environment: &BusEnvironment,
    deadline: Duration,
    slots: usize,
) -> Result<Established, ErrorService> {
    let mut candidates = vec![environment.clone()];
    if environment.accessibility.is_some() && environment.session.is_some() {
        candidates.push(BusEnvironment {
            accessibility: None,
            session: environment.session.clone(),
        });
    }
    let mut last_entry: Option<ErrorSession> = None;
    for candidate in candidates {
        let (mut emitter, receiver) = create_channel_events(slots)
            .map_err(|error| ErrorService::Channel(error.to_string()))?;
        match connect_bus_accessibility(&candidate, deadline, move |event_signal| {
            emitter.publish_value(event_signal);
        }) {
            Ok(mut connection) => {
                // Preserve the launch transition without an extra bus request.
                let activation = connection.activate();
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
    Err(last_entry.map_or(ErrorService::Channel(String::new()), ErrorService::from))
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn wait_interval_doubles_up_to_limit() {
        let policy = PolicyReconnection::default();
        assert_eq!(policy.wait_after(0), Duration::from_millis(100));
        assert_eq!(policy.wait_after(1), Duration::from_millis(200));
        assert_eq!(policy.wait_after(3), Duration::from_millis(800));
        assert_eq!(policy.wait_after(6), Duration::from_secs(5));
        assert_eq!(policy.wait_after(u32::MAX), Duration::from_secs(5));
    }
}
