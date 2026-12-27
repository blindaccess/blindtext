//! Reloads Cache.GetItems without waiting for the application in signal dispatch.

use std::collections::VecDeque;
use std::time::Instant;

use infrastructure_dbus::{EndRequest, ErrorLoop, MessageText};

use crate::batch::ArgumentsBatch;
use crate::cache::ItemsCache;
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_CACHE, METHOD_ORG_A11Y_ATSPI_CACHE_GET_ITEMS,
};
use crate::mirror::{Effect, ErrorMirror, Mirror};
use crate::session::{BYTES_MESSAGE_SESSION, ErrorSession, RequestBatch, RequestLoose, SessionBus};

use super::{ErrorService, ReportLoad, ServiceMirror};

const PATH_CACHE: &[u8] = b"/org/a11y/atspi/cache";

struct Reload {
    bus: String,
    retry: bool,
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
    pub(super) fn new_item(greatest: usize) -> Self {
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
        if self.pending_items.len() < self.greatest
            && !self
                .pending_items
                .iter()
                .any(|another_item| another_item.bus == reload.bus)
        {
            self.pending_items.push_back(reload);
            std::thread::current().unpark();
        }
    }
}

impl ServiceMirror {
    /// Requests a load at startup or during an explicit discovery.
    pub(crate) fn load_cache(&mut self, bus: &str) -> Result<ReportLoad, ErrorService> {
        if self.mirror.application_layer(bus).is_none() {
            return Err(ErrorMirror::ApplicationUnknown.into());
        }
        if self.omitted_item(bus) {
            return Err(ErrorService::Omitted);
        }
        let startup_state = Instant::now();
        let request = request_cache(bus);
        self.summary_statistics.load_counts += 1;
        let response = self.bus.invoke(
            bus,
            request.file_path,
            request.interface,
            request.member,
            request.call_arguments.signature(),
            |output_writer| request.call_arguments.author(output_writer),
            |correspondence| read_cache(&mut self.mirror, bus, startup_state, correspondence),
        );
        self.finish_load_cache(bus, response)
    }

    pub(super) fn schedule_reload_cache(&mut self, bus: &str) {
        if !self.omitted_item(bus) {
            self.deferred_cache.schedule(Reload {
                bus: bus.to_owned(),
                retry: false,
            });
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
            .and_then(|sender| sender.spoken_text().ok());
        course.stale_item |= sender == Some(course.reload.bus.as_str());
    }

    // A lost event may be the one that would have made the pending answer old.
    pub(super) fn note_loss_during_cache(&mut self, emitter: Option<&str>) {
        if let Some(course) = self.deferred_cache.course.as_mut() {
            course.stale_item |= emitter.is_none_or(|bus| bus == course.reload.bus);
        }
    }

    pub(crate) fn advance_cache_deferred(&mut self) {
        if self.deferred_cache.course.is_some() || !self.deferred_cache.pending_items.is_empty() {
            self.measure_maintenance(super::HandlerService::Reload, Self::advance_reload);
        }
    }

    fn advance_reload(&mut self) {
        if self.deferred_cache.course.is_some() {
            self.collect_reload_cache();
            return;
        }
        let Some(reload) = self.deferred_cache.pending_items.pop_front() else {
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
                self.summary_statistics.load_counts += 1;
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
                self.deferred_cache.pending_items.push_front(reload);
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
            Err(error) => self.register_reload_cache(&reload.bus, Err(error)),
            Ok(None) if !reload.retry => self.deferred_cache.schedule(Reload {
                retry: true,
                ..reload
            }),
            Ok(None) => {}
        }
        self.wake_if_there_is_reloads();
    }

    fn wake_if_there_is_reloads(&self) {
        if !self.deferred_cache.pending_items.is_empty() {
            std::thread::current().unpark();
        }
    }

    fn register_reload_cache(&mut self, bus: &str, response: Result<ReportLoad, ErrorSession>) {
        if self.finish_load_cache(bus, response).is_ok() {
            self.note_name_if_missing(bus);
        } else {
            self.remember_without_cache(bus);
        }
    }

    fn finish_load_cache(
        &mut self,
        bus: &str,
        response: Result<ReportLoad, ErrorSession>,
    ) -> Result<ReportLoad, ErrorService> {
        match response {
            Ok(report) => {
                self.summary_statistics.items_maximum =
                    self.summary_statistics.items_maximum.max(report.bytes);
                self.give_life(bus);
                Ok(report)
            }
            Err(ErrorSession::WithoutResponse(EndRequest::OverLimit)) => {
                self.summary_statistics.exceeded_limits += 1;
                self.give_life(bus);
                Err(ErrorService::ItemsExceeded(BYTES_MESSAGE_SESSION))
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
        file_path: PATH_CACHE,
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
