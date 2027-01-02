//! Staggered incorporation of applications that appear after startup.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::thread;

use infrastructure_dbus::{EndRequest, ErrorLoop, MessageText};

use crate::batch::{ArgumentsBatch, read_whole_property};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_APPLICATION,
    METHOD_ORG_A11Y_ATSPI_APPLICATION_GET_APPLICATION_BUS_ADDRESS,
    PROPERTY_ORG_A11Y_ATSPI_APPLICATION_TOOLKIT_NAME,
};
use crate::generated::properties::read_property_org_a11y_atspi_application_toolkit_name;
use crate::generated::responses::read_response_org_a11y_atspi_application_get_application_bus_address;
use crate::session::{ErrorSession, RequestBatch, RequestLoose, SessionBus};
use crate::straight::decide_direct;

use super::ServiceMirror;
use accessible_mirror::PATH_ROOT;

pub(super) struct AdditionDeferred {
    pending_items: VecDeque<String>,
    course: Option<AdditionInProgress>,
    straight: Option<ConnectionPending>,
    arrivals: VecDeque<String>,
    /// Applications that did not say their own address in time, to ask them when they answer again.
    unfinished: Vec<String>,
    greatest: usize,
}

struct AdditionInProgress {
    bus: String,
    step: StepAddition,
    request: Option<RequestLoose>,
}

#[derive(Clone, Copy)]
pub(super) enum StepAddition {
    Toolkit,
    Direction,
}

struct ConnectionPending {
    bus: String,
    dropped_item: bool,
    outcome: Receiver<Result<SessionBus, ErrorSession>>,
}

impl AdditionDeferred {
    pub(super) fn new(greatest: usize) -> Self {
        Self {
            pending_items: VecDeque::with_capacity(greatest),
            course: None,
            straight: None,
            arrivals: VecDeque::with_capacity(greatest),
            unfinished: Vec::new(),
            greatest,
        }
    }

    // Remember an incorporated application until the reader checks its focus.
    fn note_arrival(&mut self, bus: &str) {
        if self.arrivals.len() < self.greatest {
            self.arrivals.push_back(bus.to_owned());
            thread::current().unpark();
        }
    }

    // Leave an application for when it answers again.
    fn leave_unfinished(&mut self, bus: &str) {
        if !self.unfinished.iter().any(|other| other == bus) {
            self.unfinished.push(bus.to_owned());
        }
    }

    /// Tells whether an application was left unfinished, and forgets it.
    pub(super) fn take_unfinished(&mut self, bus: &str) -> bool {
        let place = self.unfinished.iter().position(|other| other == bus);
        place.is_some_and(|place| {
            self.unfinished.swap_remove(place);
            true
        })
    }

    /// The queue holds at most one entry per application registered in the mirror.
    pub(super) fn schedule(&mut self, bus: &str) {
        self.pending_items.push_back(bus.to_owned());
        thread::current().unpark();
    }

    pub(super) fn incorporating(&self, bus: &str) -> bool {
        self.course.as_ref().is_some_and(|course| course.bus == bus)
            || self.pending_items.iter().any(|pending| pending == bus)
    }

    pub(super) fn withdraw(&mut self, session: &mut SessionBus, bus: &str) {
        self.pending_items.retain(|other_item| other_item != bus);
        self.arrivals.retain(|arrival| arrival != bus);
        self.unfinished.retain(|other| other != bus);
        if let Some(course) = self.course.take_if(|course| course.bus == bus)
            && let Some(request) = course.request
        {
            session.abandon_loose(&request);
        }
        if let Some(straight) = self.straight.as_mut() {
            straight.dropped_item |= straight.bus == bus;
        }
    }

    pub(super) fn replace_session(&mut self) {
        self.pending_items.clear();
        self.arrivals.clear();
        self.unfinished.clear();
        self.course = None;
        if let Some(straight) = self.straight.as_mut() {
            straight.dropped_item = true;
        }
    }

    fn record(&mut self) -> Option<AdditionInProgress> {
        self.course.take().or_else(|| {
            self.pending_items
                .pop_front()
                .map(|bus| AdditionInProgress {
                    bus,
                    step: StepAddition::Toolkit,
                    request: None,
                })
        })
    }
}

impl StepAddition {
    pub(super) fn request(self, bus: &str) -> RequestBatch<'_> {
        let (interface, member, call_arguments) = match self {
            Self::Toolkit => (
                "org.freedesktop.DBus.Properties",
                "Get",
                ArgumentsBatch::TwoTexts(
                    INTERFACE_ORG_A11Y_ATSPI_APPLICATION,
                    PROPERTY_ORG_A11Y_ATSPI_APPLICATION_TOOLKIT_NAME,
                ),
            ),
            Self::Direction => (
                INTERFACE_ORG_A11Y_ATSPI_APPLICATION,
                METHOD_ORG_A11Y_ATSPI_APPLICATION_GET_APPLICATION_BUS_ADDRESS,
                ArgumentsBatch::NothingSelected,
            ),
        };
        RequestBatch {
            destination: Some(bus),
            path: PATH_ROOT.as_bytes(),
            interface,
            member,
            call_arguments,
        }
    }

    fn read_from(self, correspondence: &MessageText<'_>) -> Result<Option<String>, ErrorSession> {
        match self {
            Self::Toolkit => Ok(read_whole_property(
                correspondence,
                read_property_org_a11y_atspi_application_toolkit_name,
            )?
            .map(str::to_owned)),
            Self::Direction => {
                let mut message_body = correspondence.message_body();
                let (direction_value,) =
                    read_response_org_a11y_atspi_application_get_application_bus_address(
                        &mut message_body,
                    )?;
                Ok(Some(direction_value.to_owned()))
            }
        }
    }
}

impl ServiceMirror {
    /// Whether an application is still being taken in, and will be told as an arrival.
    #[must_use]
    pub fn is_incorporating(&self, bus: &str) -> bool {
        self.deferred_registration.incorporating(bus)
    }

    /// Takes an application incorporated since the previous call.
    pub(crate) fn take_arrival(&mut self) -> Option<String> {
        self.deferred_registration.arrivals.pop_front()
    }

    pub(crate) fn advance_addition_deferred(&mut self) {
        if self.deferred_registration.course.is_some()
            || self.deferred_registration.straight.is_some()
            || !self.deferred_registration.pending_items.is_empty()
        {
            self.measure_maintenance(
                super::HandledSignal::Incorporation,
                Self::advance_incorporation,
            );
        }
    }

    fn advance_incorporation(&mut self) {
        if self.direct_pending() {
            return;
        }
        let Some(mut addition) = self.deferred_registration.record() else {
            return;
        };
        if let Some(request) = addition.request.as_ref() {
            if let Some(outcome) = self.bus.collect_loose(request, |correspondence| {
                addition.step.read_from(correspondence)
            }) {
                self.finish_step_addition(addition, outcome);
                return;
            }
        } else {
            let request = addition.step.request(&addition.bus);
            match self
                .bus
                .start_loose(&request, self.configuration.timeout_request)
            {
                Ok(request) => addition.request = Some(request),
                Err(ErrorSession::ReaderLoop(
                    ErrorLoop::RequestsInFlight | ErrorLoop::CommandsFull,
                )) => {}
                Err(error) => {
                    self.finish_step_addition(addition, Err(error));
                    return;
                }
            }
        }
        self.deferred_registration.course = Some(addition);
    }

    fn finish_step_addition(
        &mut self,
        mut addition: AdditionInProgress,
        outcome: Result<Option<String>, ErrorSession>,
    ) {
        let data_record = match outcome {
            Ok(data_record) => {
                self.restore_health(&addition.bus);
                data_record
            }
            Err(ErrorSession::WithoutResponse(EndRequest::Deadline)) => {
                self.mark_without_response(&addition.bus);
                if matches!(addition.step, StepAddition::Direction) {
                    // its own connection is optional, and it may have the focus already
                    self.deferred_registration.leave_unfinished(&addition.bus);
                    self.deferred_registration.note_arrival(&addition.bus);
                } else {
                    self.remember_without_cache(&addition.bus);
                }
                self.wake_if_there_is_additions();
                return;
            }
            Err(ErrorSession::ErrorRemote(_)) => {
                self.restore_health(&addition.bus);
                None
            }
            Err(_) => None,
        };
        match addition.step {
            StepAddition::Toolkit => {
                self.labels
                    .note(&addition.bus, data_record.as_deref(), None);
                if !self.configuration.direct_disabled {
                    addition.step = StepAddition::Direction;
                    addition.request = None;
                    self.deferred_registration.course = Some(addition);
                    thread::current().unpark();
                    return;
                }
            }
            StepAddition::Direction => {
                if let Some(direction_value) = data_record {
                    self.prepare_direct(&addition.bus, direction_value);
                }
            }
        }
        self.schedule_reload_cache(&addition.bus);
        self.deferred_registration.note_arrival(&addition.bus);
        self.wake_if_there_is_additions();
    }

    fn wake_if_there_is_additions(&self) {
        if !self.deferred_registration.pending_items.is_empty() {
            thread::current().unpark();
        }
    }

    fn prepare_direct(&mut self, bus: &str, direction_value: String) {
        // An application that answers late is registered again, and its connection may go on.
        if self.id_direct(bus).is_some()
            || decide_direct(false, &direction_value, &self.bus_address).is_err()
        {
            return;
        }
        let (transmit_message, outcome) = sync_channel(1);
        let consumer = thread::current();
        let deadline = self.configuration.timeout_request;
        let threadlet = thread::Builder::new()
            .name("atspi-directa".to_owned())
            .spawn(move || {
                let session =
                    SessionBus::open_direct_for(&direction_value, deadline, consumer.clone());
                let _ = transmit_message.send(session);
                consumer.unpark();
            });
        if threadlet.is_ok() {
            self.deferred_registration.straight = Some(ConnectionPending {
                bus: bus.to_owned(),
                dropped_item: false,
                outcome,
            });
        }
    }

    /// Only one opening remains in progress. Focus may keep querying via the common bus.
    fn direct_pending(&mut self) -> bool {
        let Some(straight) = self.deferred_registration.straight.take() else {
            return false;
        };
        match straight.outcome.try_recv() {
            Err(TryRecvError::Empty) => {
                self.deferred_registration.straight = Some(straight);
                true
            }
            Ok(Ok(session)) if !straight.dropped_item => {
                self.keep_direct(&straight.bus, session);
                false
            }
            _ => false,
        }
    }
}
