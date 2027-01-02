//! Reloads Cache.GetItems without waiting for the application in signal dispatch.
//!
//! An application may enter the desktop some milliseconds before it serves its cache: Firefox does
//! it in some of its starts. Its refusal is not final, so it is asked some more times. Without its
//! cache the reader would not even know the name of the application.

use crate::application_latency::add_to;
use crate::mirror_feed::MirrorFeed;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use accessible_mirror::{Effect, ErrorMirror, Mirror};
use infrastructure_dbus::{EndRequest, ErrorLoop, MessageText};

use crate::batch::ArgumentsBatch;
use crate::cache::ItemsCache;
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_CACHE, METHOD_ORG_A11Y_ATSPI_CACHE_GET_ITEMS,
};
use crate::session::{
    BYTES_MESSAGE_SESSION, Call, ErrorSession, RequestBatch, RequestLoose, SessionBus,
};

use super::{ErrorAtspi, ReportLoad, ServiceMirror};

const PATH_CACHE: &[u8] = b"/org/a11y/atspi/cache";
/// The wait before asking again an application that did not serve its cache, four times longer each
/// time.
const FIRST_RETRY: Duration = Duration::from_millis(50);
const MAXIMUM_REFUSALS: u8 = 4;

struct Reload {
    bus: String,
    retry: bool,
    /// Times that the application did not know the question, or changed while it answered.
    refusals: u8,
    due: Instant,
}

impl Reload {
    fn at(bus: &str, now: Instant) -> Self {
        Self {
            bus: bus.to_owned(),
            retry: false,
            refusals: 0,
            due: now,
        }
    }

    // The same question for later, unless it has been refused too many times.
    fn after_refusal(self, now: Instant) -> Option<Self> {
        (self.refusals < MAXIMUM_REFUSALS).then(|| Self {
            due: now + FIRST_RETRY * 4_u32.pow(u32::from(self.refusals)),
            refusals: self.refusals + 1,
            ..self
        })
    }
}

// Tell whether the application answered that it does not serve its cache, at least for now.
fn is_refusal(error: &ErrorSession) -> bool {
    let ErrorSession::ErrorRemote(name) = error else {
        return false;
    };
    ["UnknownMethod", "UnknownObject", "UnknownInterface"]
        .iter()
        .any(|refusal| name.ends_with(refusal))
}

struct ReloadInProgress {
    reload: Reload,
    request: RequestLoose,
    startup_state: Instant,
    stale_item: bool,
}

pub(super) struct CacheDeferred {
    pending_items: VecDeque<Reload>,
    greatest: usize,
    course: Option<ReloadInProgress>,
}

impl CacheDeferred {
    pub(super) fn new(greatest: usize) -> Self {
        Self {
            pending_items: VecDeque::with_capacity(greatest),
            greatest,
            course: None,
        }
    }

    pub(super) fn replace_session(&mut self) {
        self.pending_items.clear();
        self.course = None;
    }

    pub(super) fn withdraw(&mut self, session: &mut SessionBus, bus: &str) {
        self.pending_items.retain(|reload| reload.bus != bus);
        if let Some(course) = self.course.take_if(|course| course.reload.bus == bus) {
            session.abandon_loose(&course.request);
        }
    }

    fn schedule(&mut self, reload: Reload) {
        let mut waiting = self.pending_items.iter_mut();
        if let Some(same) = waiting.find(|other| other.bus == reload.bus) {
            same.due = same.due.min(reload.due);
        } else if self.pending_items.len() < self.greatest {
            self.pending_items.push_back(reload);
        } else {
            return;
        }
        std::thread::current().unpark();
    }

    // Leave for a bit later a question that had no room. The application has not refused it.
    fn postpone(&mut self, reload: Reload, now: Instant) {
        self.pending_items.push_front(Reload {
            due: now + FIRST_RETRY,
            ..reload
        });
    }

    // When to ask again, while no answer is on its way.
    fn retry_at(&self) -> Option<Instant> {
        let waiting = self.pending_items.iter().map(|reload| reload.due);
        waiting.min().filter(|_| self.course.is_none())
    }

    // The place of the first reload whose time has come.
    fn next_due(&self, now: Instant) -> Option<usize> {
        self.pending_items
            .iter()
            .position(|reload| reload.due <= now)
    }
}

impl ServiceMirror {
    /// Requests a load at startup or during an explicit discovery.
    pub(crate) fn load_cache(&mut self, bus: &str) -> Result<ReportLoad, ErrorAtspi> {
        if self.mirror.application_layer(bus).is_none() {
            return Err(ErrorMirror::ApplicationUnknown.into());
        }
        if self.omitted_item(bus) {
            return Err(ErrorAtspi::Omitted);
        }
        let startup_state = Instant::now();
        let request = request_cache(bus);
        add_to(&mut self.summary_statistics.load_counts, 1);
        let response = self.bus.invoke(
            Call {
                destination: Some(bus),
                path: request.path,
                interface: request.interface,
                member: request.member,
                signature: request.call_arguments.signature(),
            },
            |output_writer| request.call_arguments.author(output_writer),
            |correspondence| read_cache(&mut self.mirror, bus, startup_state, correspondence),
        );
        if response.as_ref().is_err_and(is_refusal)
            && let Some(reload) = Reload::at(bus, Instant::now()).after_refusal(Instant::now())
        {
            self.deferred_cache.schedule(reload);
        }
        self.finish_load_cache(bus, response)
    }

    pub(super) fn schedule_reload_cache(&mut self, bus: &str) {
        if !self.omitted_item(bus) {
            self.deferred_cache
                .schedule(Reload::at(bus, Instant::now()));
        }
    }

    /// A change applied while waiting for `GetItems` may be later than the cache snapshot.
    pub(super) fn note_change_during_cache(
        &mut self,
        correspondence: &MessageText<'_>,
        effect: Effect,
    ) {
        let Some(course) = self.deferred_cache.course.as_mut() else {
            return;
        };
        if matches!(effect, Effect::Ignored | Effect::CacheList) {
            return;
        }
        let sender = correspondence
            .masthead()
            .data_fields
            .sender
            .and_then(|sender| sender.text().ok());
        course.stale_item |= sender == Some(course.reload.bus.as_str());
    }

    // A lost event may be the one that would have made the pending answer old.
    pub(super) fn note_loss_during_cache(&mut self, emitter: Option<&str>) {
        if let Some(course) = self.deferred_cache.course.as_mut() {
            course.stale_item |= emitter.is_none_or(|bus| bus == course.reload.bus);
        }
    }

    /// When the reader must wake to ask for a cache that was refused.
    pub(crate) fn cache_retry_at(&self) -> Option<Instant> {
        self.deferred_cache.retry_at()
    }

    pub(crate) fn advance_cache_deferred(&mut self) {
        if self.deferred_cache.course.is_some()
            || self.deferred_cache.next_due(Instant::now()).is_some()
        {
            self.measure_maintenance(super::HandledSignal::Reload, Self::advance_reload);
        }
    }

    fn advance_reload(&mut self) {
        if self.deferred_cache.course.is_some() {
            self.collect_reload_cache();
            return;
        }
        let next = self.deferred_cache.next_due(Instant::now());
        let Some(reload) = next.and_then(|place| self.deferred_cache.pending_items.remove(place))
        else {
            return;
        };
        if self.omitted_item(&reload.bus) {
            self.remember_without_cache(&reload.bus);
            self.wake_if_there_is_reloads();
            return;
        }
        self.start_reload_cache(reload);
    }

    fn start_reload_cache(&mut self, reload: Reload) {
        let startup_state = Instant::now();
        let request = request_cache(&reload.bus);
        match self
            .bus
            .start_loose(&request, self.configuration.timeout_request)
        {
            Ok(request) => {
                add_to(&mut self.summary_statistics.load_counts, 1);
                self.deferred_cache.course = Some(ReloadInProgress {
                    reload,
                    request,
                    startup_state,
                    stale_item: false,
                });
            }
            Err(ErrorSession::ReaderLoop(
                ErrorLoop::RequestsInFlight | ErrorLoop::CommandsFull,
            )) => {
                self.deferred_cache.postpone(reload, Instant::now());
            }
            Err(error) => {
                self.register_reload_cache(&reload.bus, Err(error));
                self.wake_if_there_is_reloads();
            }
        }
    }

    fn collect_reload_cache(&mut self) {
        let Some(course) = self.deferred_cache.course.take() else {
            return;
        };
        let response = self.bus.collect_loose(&course.request, |correspondence| {
            if course.stale_item {
                return Ok(None);
            }
            read_cache(
                &mut self.mirror,
                &course.reload.bus,
                course.startup_state,
                correspondence,
            )
            .map(Some)
        });
        let Some(response) = response else {
            self.deferred_cache.course = Some(course);
            return;
        };
        let reload = course.reload;
        match response {
            Ok(Some(report)) => self.register_reload_cache(&reload.bus, Ok(report)),
            Err(error) if is_refusal(&error) && reload.refusals < MAXIMUM_REFUSALS => {
                if let Some(reload) = reload.after_refusal(Instant::now()) {
                    self.deferred_cache.schedule(reload);
                }
            }
            Err(error) => self.register_reload_cache(&reload.bus, Err(error)),
            Ok(None) if !reload.retry => self.deferred_cache.schedule(Reload {
                retry: true,
                ..reload
            }),
            // it changes too fast, so the next ones leave it more time
            Ok(None) => self.reload_after_changes(reload),
        }
        self.wake_if_there_is_reloads();
    }

    // Ask again an application whose answers come old, or go on without its cache in the end.
    fn reload_after_changes(&mut self, reload: Reload) {
        let bus = reload.bus.clone();
        if let Some(reload) = reload.after_refusal(Instant::now()) {
            self.deferred_cache.schedule(reload);
        } else {
            self.remember_without_cache(&bus);
            self.note_name_if_missing(&bus);
        }
    }

    fn wake_if_there_is_reloads(&self) {
        if !self.deferred_cache.pending_items.is_empty() {
            std::thread::current().unpark();
        }
    }

    fn register_reload_cache(&mut self, bus: &str, response: Result<ReportLoad, ErrorSession>) {
        if self.finish_load_cache(bus, response).is_ok() {
            self.without_cache.retain(|other| other != bus);
            self.note_name_if_missing(bus);
        } else {
            self.remember_without_cache(bus);
        }
    }

    fn finish_load_cache(
        &mut self,
        bus: &str,
        response: Result<ReportLoad, ErrorSession>,
    ) -> Result<ReportLoad, ErrorAtspi> {
        match response {
            Ok(report) => {
                self.summary_statistics.items_maximum =
                    self.summary_statistics.items_maximum.max(report.bytes);
                self.give_life(bus);
                Ok(report)
            }
            Err(ErrorSession::WithoutResponse(EndRequest::OverLimit)) => {
                add_to(&mut self.summary_statistics.exceeded_limits, 1);
                self.give_life(bus);
                Err(ErrorAtspi::ItemsExceeded(BYTES_MESSAGE_SESSION))
            }
            Err(error) => {
                match error {
                    ErrorSession::WithoutResponse(EndRequest::Deadline) => {
                        self.mark_without_response(bus);
                    }
                    ErrorSession::WithoutResponse(
                        EndRequest::ClosedState | EndRequest::CancelledRequest | EndRequest::Denied,
                    ) => {}
                    _ => self.give_life(bus),
                }
                Err(error.into())
            }
        }
    }
}

fn request_cache(bus: &str) -> RequestBatch<'_> {
    RequestBatch {
        destination: Some(bus),
        path: PATH_CACHE,
        interface: INTERFACE_ORG_A11Y_ATSPI_CACHE,
        member: METHOD_ORG_A11Y_ATSPI_CACHE_GET_ITEMS,
        call_arguments: ArgumentsBatch::NothingSelected,
    }
}

fn read_cache(
    mirror: &mut Mirror,
    bus: &str,
    startup_state: Instant,
    correspondence: &MessageText<'_>,
) -> Result<ReportLoad, ErrorSession> {
    let items = ItemsCache::from_message(correspondence)
        .map_err(|_| ErrorSession::TypeUnexpected("GetItems"))?;
    let value_format = items.value_format();
    let summary = mirror
        .load_items(bus, items)
        .map_err(|_| ErrorSession::TypeUnexpected("GetItems"))?;
    Ok(ReportLoad {
        summary,
        bytes: correspondence.bytes().len(),
        value_format,
        duration: startup_state.elapsed(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // The first refusal is asked again after its own wait, and not when something else happens.
    #[test]
    fn a_refused_cache_has_its_own_time() {
        let mut deferred = CacheDeferred::new(4);
        assert_eq!(deferred.retry_at(), None);
        let start = Instant::now();
        let mut reload = Reload::at(":1.7", start);
        for wait in [50, 200, 800, 3_200] {
            reload = reload.after_refusal(start).unwrap();
            assert_eq!(reload.due, start + Duration::from_millis(wait));
        }
        assert!(reload.after_refusal(start).is_none());
        deferred.schedule(Reload::at(":1.8", start).after_refusal(start).unwrap());
        let due = start + FIRST_RETRY;
        assert_eq!(deferred.retry_at(), Some(due));
        let just_before = due.checked_sub(Duration::from_nanos(1)).unwrap();
        assert_eq!(deferred.next_due(just_before), None);
        assert_eq!(deferred.next_due(due), Some(0));
        // the application tells that it is ready before that
        deferred.schedule(Reload::at(":1.8", start));
        assert_eq!(deferred.retry_at(), Some(start));
        assert_eq!(deferred.next_due(start), Some(0));
    }

    // Without room the reader sleeps until its next try, which does not count as a refusal.
    #[test]
    fn a_cache_without_room_lets_the_reader_sleep() {
        let mut deferred = CacheDeferred::new(4);
        let start = Instant::now();
        deferred.schedule(Reload::at(":1.8", start));
        for turn in 0..10 {
            let now = start + Duration::from_secs(turn);
            let reload = deferred.pending_items.pop_front().unwrap();
            deferred.postpone(reload, now);
            assert_eq!(deferred.next_due(now), None);
            assert_eq!(deferred.retry_at(), Some(now + FIRST_RETRY));
        }
        assert_eq!(deferred.pending_items.len(), 1);
        assert_eq!(deferred.pending_items[0].refusals, 0);
    }
}
