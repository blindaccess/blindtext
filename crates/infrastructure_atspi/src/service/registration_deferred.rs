//! Registry recovery after Socket.Available, with a single request in flight.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use infrastructure_dbus::{EndRequest, MessageText, decode_response_empties};

use crate::access_path::{AccessibleObject, read_children, request_applications};
use crate::event_list::reader_events;
use crate::registration_events::request_register_event;
use crate::session::{BatchInFlight, RequestBatch, SessionBus};

use super::ServiceMirror;

mod registry_name;
mod retry;
mod review_subscription;
use registry_name::RegistryName;
use retry::RegistrationRetry;
use review_subscription::ReviewSubscription;

pub(super) struct RecordDeferred {
    review: ReviewSubscription,
    retry: RegistrationRetry,
    pending: bool,
    course: Option<RecordInProgress>,
    batch: BatchInFlight,
    subscribed: bool,
    pub(super) registry: RegistryName,
    for_incorporate: VecDeque<AccessibleObject>,
}

#[derive(Clone, Copy)]
struct RecordInProgress {
    task: TaskRecord,
    expires: Instant,
    delivered_message: bool,
}

#[derive(Clone, Copy)]
enum TaskRecord {
    Subscribe(usize),
    Applications {
        retry: bool,
        there_was_removal: bool,
    },
}

enum ResponseRecord {
    Subscribed,
    Applications(Vec<AccessibleObject>),
    FailedAttempt,
}

struct ResultRecord {
    subscribed: bool,
    applications: Option<Vec<AccessibleObject>>,
}

impl RecordDeferred {
    pub(super) fn new_item() -> Self {
        Self {
            review: ReviewSubscription::new_item(),
            retry: RegistrationRetry::default(),
            pending: false,
            course: None,
            batch: BatchInFlight::for_a_request(),
            subscribed: false,
            registry: RegistryName::default(),
            for_incorporate: VecDeque::new(),
        }
    }

    // Drop the name and the last reply of the previous registry before renewing a live review.
    pub(super) fn record_available(&mut self, bus: &mut SessionBus) {
        self.registry = RegistryName::default();
        self.review.reset(bus);
        self.submit_request();
    }

    pub(super) fn submit_request(&mut self) {
        self.pending = true;
        std::thread::current().unpark();
    }

    /// The new session needs its own registry and has a different context table.
    pub(super) fn replace_session(&mut self) {
        self.review = ReviewSubscription::new_item();
        self.course = None;
        self.registry = RegistryName::default();
        self.for_incorporate.clear();
        self.submit_request();
    }

    pub(super) fn note_removal(&mut self, bus: &str) -> bool {
        let incorporating = !self.for_incorporate.is_empty();
        self.for_incorporate
            .retain(|application_layer| application_layer.sender != bus);
        if let Some(RecordInProgress {
            task: TaskRecord::Applications {
                there_was_removal, ..
            },
            delivered_message: true,
            ..
        }) = self.course.as_mut()
        {
            *there_was_removal = true;
        }
        incorporating && self.for_incorporate.is_empty()
    }

    fn move_ahead(&mut self, bus: &mut SessionBus, deadline: Duration) -> Option<ResultRecord> {
        if self.course.is_none() {
            self.start_course(deadline);
        }
        let course = self.course?;
        if course.delivered_message {
            let response = self.gather(bus, course)?;
            if let Some(outcome) = self.finish_step(course.task, response, deadline) {
                return Some(outcome);
            }
        }
        let mut course = self.course?;
        if self.transmit_message(bus, &mut course) {
            self.course = Some(course);
            return None;
        }
        self.finish_step(course.task, ResponseRecord::FailedAttempt, deadline)
    }

    // A new registry starts the list again; a retry continues it.
    fn start_course(&mut self, deadline: Duration) {
        let first = if std::mem::take(&mut self.pending) {
            self.retry = RegistrationRetry::default();
            0
        } else if let Some(next_event) = self.retry.take_due(Instant::now()) {
            next_event
        } else {
            return;
        };
        self.subscribed = first == reader_events().len();
        let task = if self.subscribed {
            TaskRecord::applications(false)
        } else {
            TaskRecord::Subscribe(first)
        };
        self.course = Some(RecordInProgress::new_item(task, deadline));
    }

    /// Continue later from the event that the registry did not confirm.
    pub(super) fn retry_from(&mut self, next_event: usize) {
        self.retry.note_progress(next_event);
        self.retry.defer(Instant::now());
    }

    // Keep the retry only while something is missing.
    fn settle_retry(&mut self, complete: bool) {
        if complete {
            self.retry = RegistrationRetry::default();
        } else {
            self.retry.defer(Instant::now());
        }
    }

    fn transmit_message(&mut self, bus: &mut SessionBus, course: &mut RecordInProgress) -> bool {
        let remaining = course.expires.saturating_duration_since(Instant::now());
        let Some(request) = course.task.request() else {
            return false;
        };
        if remaining.is_zero()
            || bus
                .open_batch(&mut self.batch, &[request], remaining)
                .is_err()
        {
            return false;
        }
        course.delivered_message = self.batch.delivered_items() == 1;
        true
    }

    fn gather(&mut self, bus: &mut SessionBus, course: RecordInProgress) -> Option<ResponseRecord> {
        let mut response = ResponseRecord::FailedAttempt;
        let registry = &mut self.registry;
        let incoming = bus.collect_batch(&mut self.batch, |_, end_point, correspondence| {
            if let (EndRequest::Response, Ok(correspondence)) = (end_point, correspondence) {
                response = course.task.read_from(correspondence);
                registry.learn(correspondence);
            }
        });
        if incoming.is_err()
            || (Instant::now() >= course.expires && !self.batch.completed_record(1))
        {
            bus.cancel_batch(&mut self.batch);
            return Some(ResponseRecord::FailedAttempt);
        }
        self.batch.completed_record(1).then_some(response)
    }

    fn finish_step(
        &mut self,
        task: TaskRecord,
        response: ResponseRecord,
        deadline: Duration,
    ) -> Option<ResultRecord> {
        match task {
            TaskRecord::Subscribe(item_index) => {
                let delivered_value = matches!(response, ResponseRecord::Subscribed);
                let following = item_index + 1;
                self.retry
                    .note_progress(item_index + usize::from(delivered_value));
                let task = if delivered_value && following < reader_events().len() {
                    TaskRecord::Subscribe(following)
                } else {
                    self.subscribed = delivered_value;
                    TaskRecord::applications(false)
                };
                self.course = Some(RecordInProgress::new_item(task, deadline));
                None
            }
            TaskRecord::Applications {
                retry,
                there_was_removal,
            } => {
                let applications = match response {
                    ResponseRecord::Applications(_) if there_was_removal && !retry => {
                        let task = TaskRecord::applications(true);
                        self.course = Some(RecordInProgress::new_item(task, deadline));
                        return None;
                    }
                    ResponseRecord::Applications(applications) if !there_was_removal => {
                        Some(applications)
                    }
                    _ => None,
                };
                self.course = None;
                self.settle_retry(self.subscribed && applications.is_some());
                Some(ResultRecord {
                    subscribed: self.subscribed,
                    applications,
                })
            }
        }
    }
}

impl TaskRecord {
    const fn applications(retry: bool) -> Self {
        Self::Applications {
            retry,
            there_was_removal: false,
        }
    }

    fn request(self) -> Option<RequestBatch<'static>> {
        match self {
            Self::Subscribe(item_index) => reader_events()
                .get(item_index)
                .copied()
                .map(request_register_event),
            Self::Applications { .. } => Some(request_applications()),
        }
    }

    fn read_from(self, correspondence: &MessageText<'_>) -> ResponseRecord {
        match self {
            Self::Subscribe(_) if decode_response_empties(correspondence).is_ok() => {
                ResponseRecord::Subscribed
            }
            Self::Subscribe(_) => ResponseRecord::FailedAttempt,
            Self::Applications { .. } => read_children(correspondence)
                .map_or(ResponseRecord::FailedAttempt, ResponseRecord::Applications),
        }
    }
}

impl RecordInProgress {
    fn new_item(task: TaskRecord, deadline: Duration) -> Self {
        Self {
            task,
            expires: Instant::now()
                .checked_add(deadline)
                .unwrap_or_else(Instant::now),
            delivered_message: false,
        }
    }
}

impl ServiceMirror {
    pub(crate) fn advance_record_deferred(&mut self) {
        if self.registration_deferred.pending
            || self.registration_deferred.course.is_some()
            || self.registration_deferred.retry.is_due(Instant::now())
            || !self.registration_deferred.for_incorporate.is_empty()
        {
            self.measure_maintenance(super::HandlerService::Recovery, Self::advance_recovery);
        }
    }

    /// When the reader must wake to ask the registry again.
    pub(crate) const fn registration_retry_at(&self) -> Option<Instant> {
        self.registration_deferred.retry.due()
    }

    /// Continue the startup subscriptions from the event that failed.
    pub(crate) fn retry_registration_from(&mut self, next_event: usize) {
        self.registration_deferred.retry_from(next_event);
    }

    fn advance_recovery(&mut self) {
        if let Some(application_layer) = self.registration_deferred.for_incorporate.pop_front() {
            self.detect_application(&application_layer.sender, false);
            self.continue_incorporation_of_record();
            return;
        }
        let Some(outcome) = self
            .registration_deferred
            .move_ahead(&mut self.bus, self.configuration.timeout_request)
        else {
            return;
        };
        if outcome.subscribed && outcome.applications.is_some() {
            self.summary_statistics.repeated_registrations += 1;
        } else {
            self.summary_statistics.registrations_failed += 1;
        }
        self.registration_deferred.for_incorporate = outcome
            .applications
            .map_or_else(VecDeque::new, VecDeque::from);
        self.continue_incorporation_of_record();
    }

    fn continue_incorporation_of_record(&mut self) {
        if self.registration_deferred.for_incorporate.is_empty() {
            self.focus_reconnection.complete();
        }
        if self.registration_deferred.pending
            || !self.registration_deferred.for_incorporate.is_empty()
        {
            std::thread::current().unpark();
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::{RecordDeferred, RecordInProgress, ResponseRecord, SessionBus, TaskRecord};
    use crate::tests_common::private_bus::BusPrivate;
    use std::time::{Duration, Instant};

    #[test]
    fn lists_applications_after_subscription_error() {
        let private = BusPrivate::new_item();
        let deadline = Duration::from_secs(2);
        let mut session =
            SessionBus::open_resource(&private.direction_value, deadline, |_| {}).unwrap();
        let mut registration = RecordDeferred::new_item();
        registration.submit_request();
        registration.submit_request();

        // There is no owner of the registry name. The failure of the first request does not prevent
        // completing the second.
        assert!(registration.move_ahead(&mut session, deadline).is_none());
        let upper_bound = Instant::now() + deadline;
        let summary = loop {
            // A notice may correspond to the session's opening request.
            assert!(session.wait_results(upper_bound).unwrap());
            if let Some(summary) = registration.move_ahead(&mut session, deadline) {
                break summary;
            }
        };
        assert!(!summary.subscribed);
        assert!(summary.applications.is_none());
        assert!(registration.move_ahead(&mut session, deadline).is_none());
        assert!(registration.course.is_none());
        assert!(registration.retry.due().is_some());
    }

    #[test]
    fn removal_invalidates_pending_list_and_retries_once() {
        let deadline = Duration::from_secs(2);
        let mut registration = RecordDeferred::new_item();
        let mut course = RecordInProgress::new_item(TaskRecord::applications(false), deadline);
        course.delivered_message = true;
        registration.course = Some(course);
        for retry in [false, true] {
            registration.note_removal(":1.5");
            let task = registration.course.unwrap().task;
            let outcome =
                registration.finish_step(task, ResponseRecord::Applications(vec![]), deadline);
            if retry {
                assert!(outcome.unwrap().applications.is_none());
            } else {
                assert!(outcome.is_none());
                registration.course.as_mut().unwrap().delivered_message = true;
            }
        }
        assert!(registration.course.is_none());
    }
}
