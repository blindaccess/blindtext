//! The applications of the accessibility bus, as the reader asks for them.

use std::time::Instant;

use accessible_mirror::Mirror;
use application_layer::queries::{
    ApplicationLink, Applications, EventBatch, LabelApplication, NoticeBus, QueryRefusal,
};
use domain::{AccessibleEvent, ReferenceObject};
use infrastructure_dbus::EndRequest;

use crate::access_path::BusEnvironment;
use crate::batch_events::BatchEvents;
use crate::service::{ServiceMirror, sort_batch};
use crate::service_reconnectable::ServiceReconnectable;
use crate::session::ErrorSession;

impl From<ErrorSession> for QueryRefusal {
    // The connection denies what does not fit in it, and that is the only thing worth trying again.
    fn from(error: ErrorSession) -> Self {
        match error {
            ErrorSession::WithoutResponse(EndRequest::Denied) => Self::NoRoom,
            other => Self::Failed(Box::new(other)),
        }
    }
}

impl Applications for ServiceMirror {
    fn mirror(&self) -> &Mirror {
        self.mirror()
    }

    fn label_of(&self, bus: &str) -> Option<LabelApplication<'_>> {
        self.label_of(bus)
    }

    fn omitted_item(&self, bus: &str) -> bool {
        self.omitted_item(bus)
    }

    fn is_incorporating(&self, bus: &str) -> bool {
        self.is_incorporating(bus)
    }

    fn has_room_for_notices(&mut self, bus: &str) -> bool {
        self.has_room_for_notices(bus)
    }

    fn take_arrival(&mut self) -> Option<String> {
        self.take_arrival()
    }

    fn sync_review_subscription(&mut self, active: bool) {
        self.sync_review_subscription(active);
    }
}

impl<P: FnMut() -> BusEnvironment> ApplicationLink for ServiceReconnectable<P> {
    type Applications = ServiceMirror;
    type Batch = BatchEvents;

    fn service(&mut self) -> &mut ServiceMirror {
        self.service()
    }

    fn service_ref(&self) -> &ServiceMirror {
        self.service_ref()
    }

    fn populate(&mut self, batch: &mut BatchEvents) -> usize {
        self.populate(batch)
    }

    fn apply(&mut self, batch: &mut BatchEvents) {
        sort_batch(self.service(), batch, |_| {});
    }

    fn wait_until_ready(&self, limit: Instant) {
        self.wait_until_ready(limit);
    }

    fn manage(&mut self, now: Instant) -> Option<NoticeBus> {
        self.manage(now)
    }
}

impl EventBatch for BatchEvents {
    fn told(&self) -> impl Iterator<Item = (AccessibleEvent<'_>, Instant)> {
        self.told()
    }

    fn rescued_focus(&self) -> Option<(ReferenceObject<'_>, Instant)> {
        self.rescued_focus()
    }

    fn handoff_focus_after(&self, object: ReferenceObject<'_>, moment: Instant) -> bool {
        self.handoff_focus_after(object, moment)
    }

    fn backlog_clock(&self) -> Option<Instant> {
        self.backlog_clock()
    }

    fn lost_events_of(&self, bus: &str) -> bool {
        self.lost_events_of(bus)
    }
}
