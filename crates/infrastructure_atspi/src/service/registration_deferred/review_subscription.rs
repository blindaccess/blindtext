//! Keep the visible data subscription in sync with the active review.

use std::time::{Duration, Instant};

use infrastructure_dbus::{EndRequest, decode_response_empties};

use super::ServiceMirror;
use crate::batch::ArgumentsBatch;
use crate::event_list::REVIEW_EVENT;
use crate::generated::constants::METHOD_ORG_A11Y_ATSPI_REGISTRY_DEREGISTER_EVENT;
use crate::registration_events::request_register_event;
use crate::session::{BatchInFlight, SessionBus};

// Serialize changes and coalesce toggles while a reply is pending.
pub(super) struct ReviewSubscription {
    confirmed: Option<bool>,
    pending: Option<(bool, Instant)>,
    retry: Option<Instant>,
    batch: BatchInFlight,
}

impl ReviewSubscription {
    // Reserve one request before the reader loop starts.
    pub(super) fn new() -> Self {
        Self {
            confirmed: Some(false),
            pending: None,
            retry: None,
            batch: BatchInFlight::for_a_request(),
        }
    }

    // A replacement registry has no listeners from the previous instance.
    pub(super) fn reset(&mut self, bus: &mut SessionBus) {
        if self.pending.take().is_some() {
            bus.cancel_batch(&mut self.batch);
        }
        self.confirmed = Some(false);
        self.retry = None;
    }

    // Never wait for the registry on a focus or key event.
    fn update(&mut self, bus: &mut SessionBus, active: bool, timeout: Duration) {
        if let Some((target, expires)) = self.pending
            && !self.collect(bus, target, expires)
        {
            return;
        }
        self.pending = None;
        if self.confirmed == Some(active) || self.retry.is_some_and(|time| Instant::now() < time) {
            return;
        }
        let mut request = request_register_event(REVIEW_EVENT);
        if !active {
            request.member = METHOD_ORG_A11Y_ATSPI_REGISTRY_DEREGISTER_EVENT;
            request.call_arguments = ArgumentsBatch::TwoTexts(REVIEW_EVENT, "");
        }
        if bus.open_batch(&mut self.batch, &[request], timeout).is_ok()
            && self.batch.delivered_items() == 1
        {
            self.pending = Some((
                active,
                Instant::now()
                    .checked_add(timeout)
                    .unwrap_or_else(Instant::now),
            ));
            self.retry = None;
        } else {
            self.defer(bus);
        }
    }

    // An error or timeout leaves the remote state unknown.
    fn collect(&mut self, bus: &mut SessionBus, target: bool, expires: Instant) -> bool {
        let mut accepted = false;
        let result = bus.collect_batch(&mut self.batch, |_, end, message| {
            if let (EndRequest::Response, Ok(reply)) = (end, message) {
                accepted = decode_response_empties(reply).is_ok();
            }
        });
        if result.is_ok() && self.batch.completed_record(1) && accepted {
            self.confirmed = Some(target);
        } else if result.is_err() || self.batch.completed_record(1) || Instant::now() >= expires {
            self.defer(bus);
        } else {
            return false;
        }
        true
    }

    // Bound retries even if the registry rejects the request immediately.
    fn defer(&mut self, bus: &mut SessionBus) {
        bus.cancel_batch(&mut self.batch);
        self.confirmed = None;
        self.retry = Instant::now().checked_add(Duration::from_secs(1));
    }
}

impl ServiceMirror {
    /// Request visible changes only while a review consumes them.
    pub(crate) fn sync_review_subscription(&mut self, active: bool) {
        self.registration_deferred.review.update(
            &mut self.bus,
            active,
            self.configuration.timeout_request,
        );
    }
}
