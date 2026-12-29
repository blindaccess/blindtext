//! Load notice for the document that contains the user's focus.

mod deferred;

use std::error::Error;
use std::fmt::Write as _;
use std::task::Poll;
use std::time::Instant;

use domain::{ClassAnnouncement, ObjectId, PageSummary, Role, TextFixed};
use infrastructure_atspi::batch_events::BatchEvents;
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::navigation_target::{find_document, web_document};
use infrastructure_atspi::service::RequestPageSummary;
use messages::screen_reader::write_summary_load;
use messages::speak_focus::CAPACITY_PHRASE_FOCUS;
use messages::web::write_page_summary;

use super::ReaderLoop;
use application_layer::waiting_speech::{Occupancy, Scope};
use deferred::DeferredLoads;

#[derive(Clone, Copy)]
enum ChangeLoad {
    CompleteState,
    Restart,
    CancelledItem,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum StateLoad {
    #[default]
    Pending,
    Summarizing,
    Announced,
    CancelledItem,
}

#[derive(Default)]
pub(super) struct MemoryLoad {
    document_value: Option<ObjectId>,
    current_status: StateLoad,
    summary: Option<Box<PendingPageSummary>>,
    /// The recent ends of loads, until the focus is in one of their pages.
    deferred: DeferredLoads,
}

// Tie a summary request to the load that started it.
struct PendingPageSummary {
    document: ObjectId,
    request: RequestPageSummary,
    say_all: bool,
    /// The summary once it came, while the voice has no room for it.
    summary: Option<PageSummary>,
}

impl MemoryLoad {
    // Keep the ends of the pages that do not have the focus.
    fn defer_other_loads<'a>(
        &mut self,
        changes: impl Iterator<Item = (ReferenceObject<'a>, ChangeLoad)>,
        focused: Option<(&str, &str)>,
    ) {
        let now = Instant::now();
        self.deferred.expire(now);
        for (origin, change) in changes {
            let has_ended = matches!(change, ChangeLoad::CompleteState)
                && focused != Some((origin.sender, origin.file_path));
            self.deferred.note(origin, has_ended, now);
        }
    }

    // Keep the load notice while canceling the impending automatic reading.
    pub(super) fn cancel_load_reading(&mut self) {
        if let Some(summary) = self.summary.as_mut() {
            summary.say_all = false;
        }
    }

    // Follow the page that was said while nobody knows where the focus is. Its end is deferred.
    fn follow_without_focus(&mut self, changes: impl Iterator<Item = (ObjectId, ChangeLoad)>) {
        for (id, change) in changes {
            if self.document_value != Some(id) {
                continue;
            }
            match change {
                ChangeLoad::Restart => self.current_status = StateLoad::Pending,
                ChangeLoad::CancelledItem => self.current_status = StateLoad::CancelledItem,
                ChangeLoad::CompleteState => {}
            }
        }
    }

    fn decide(
        &mut self,
        changes: impl Iterator<Item = (ObjectId, ChangeLoad)>,
        current_item: ObjectId,
    ) -> bool {
        if self.document_value != Some(current_item) {
            self.document_value = Some(current_item);
            self.current_status = StateLoad::Pending;
        }
        let mut pending = false;
        for (_, change_event) in changes.filter(|(id, _)| *id == current_item) {
            match change_event {
                ChangeLoad::CompleteState => pending = self.current_status == StateLoad::Pending,
                ChangeLoad::Restart => {
                    self.current_status = StateLoad::Pending;
                    pending = false;
                }
                ChangeLoad::CancelledItem => {
                    self.current_status = StateLoad::CancelledItem;
                    pending = false;
                }
            }
        }
        pending
    }
}

impl ReaderLoop {
    pub(super) fn handle_loads_of_document(&mut self) -> Result<(), Box<dyn Error>> {
        let mut changes = changes_of_document(&self.verification_batch).peekable();
        if changes.peek().is_none() {
            return Ok(());
        }
        self.announcement.confirmed_attributes.forget();
        let mirror = self.live.service_ref().mirror();
        let current_item = self
            .focus_current()
            .and_then(|navigation_target| document_in_focus(mirror, navigation_target));
        self.commands.loading.defer_other_loads(
            changes_of_document(&self.verification_batch),
            current_item.and_then(|document| mirror.reference(document)),
        );
        let changes = changes.filter_map(|(origin_state, change_event)| {
            mirror
                .id_of(origin_state.sender, origin_state.file_path)
                .map(|id| (id, change_event))
        });
        let loading = &mut self.commands.loading;
        let was_announced = loading.current_status == StateLoad::Announced;
        let finished = if let Some(document) = current_item {
            loading.decide(changes, document).then_some(document)
        } else {
            loading.follow_without_focus(changes);
            None
        };
        if was_announced && self.commands.loading.current_status != StateLoad::Announced {
            self.cancel_web_say_all();
            self.forget_held_page();
        }
        match finished {
            Some(document) if self.commands.say_all.is_none() => {
                self.start_load_announcement(document)
            }
            _ => Ok(()),
        }
    }

    // Request web structure while keeping the basic notice for other documents.
    fn start_load_announcement(&mut self, document: ObjectId) -> Result<(), Box<dyn Error>> {
        self.discard_page_summary();
        self.cancel_web_say_all();
        self.forget_held_page();
        if let Some(request) = self.live.service().request_page_summary(document) {
            self.commands.loading.summary = Some(Box::new(PendingPageSummary {
                document,
                request,
                say_all: self.commands.say_all_on_page_load,
                summary: None,
            }));
            self.commands.loading.current_status = StateLoad::Summarizing;
            return Ok(());
        }
        self.announce_load(document, None)
    }

    // Present the result only while its original load and focus remain current.
    pub(super) fn advance_load_announcement(&mut self) -> Result<(), Box<dyn Error>> {
        self.advance_deferred_load()?;
        let Some(pending) = self.commands.loading.summary.as_ref() else {
            return Ok(());
        };
        let document = pending.document;
        if self.focus_is_being_confirmed() {
            self.renew_page_summary(document);
            return Ok(());
        }
        if !self.summary_is_current(document) {
            self.discard_page_summary();
            return Ok(());
        }
        let Some(pending) = self.commands.loading.summary.as_mut() else {
            return Ok(());
        };
        if pending.summary.is_none()
            && let Poll::Ready(summary) = self
                .live
                .service()
                .advance_page_summary(&mut pending.request)
        {
            pending.summary = Some(summary);
        }
        // Without room it would be lost, and the reading of the page with it.
        if self.announcement.unsaid.occupancy() == Occupancy::Full {
            return Ok(());
        }
        let Some(summary) = pending.summary.take() else {
            return Ok(());
        };
        let say_all = pending.say_all;
        self.commands.loading.summary = None;
        self.commands.loading.current_status = StateLoad::Pending;
        self.announce_load(document, Some(&summary))?;
        if say_all && self.commands.loading.current_status == StateLoad::Announced {
            self.start_web_say_all(document);
        }
        Ok(())
    }

    // Tell whether the page still has the focus and nothing else is being read.
    fn summary_is_current(&self, document: ObjectId) -> bool {
        let focus_document = self
            .focus_current()
            .and_then(|object| document_in_focus(self.live.service_ref().mirror(), object));
        self.commands.loading.current_status == StateLoad::Summarizing
            && self.commands.loading.document_value == Some(document)
            && focus_document == Some(document)
            && self.commands.say_all.is_none()
    }

    // Count the page again: the loss of events also took the roles of its objects.
    fn renew_page_summary(&mut self, document: ObjectId) {
        let service = self.live.service();
        if let Some(pending) = self.commands.loading.summary.as_mut()
            && let Some(request) = service.request_page_summary(document)
        {
            let mut previous = std::mem::replace(&mut pending.request, request);
            service.cancel_page_summary(&mut previous);
            pending.summary = None;
        }
    }

    // Handle a completion that arrived before the focused document was known.
    fn advance_deferred_load(&mut self) -> Result<(), Box<dyn Error>> {
        if self.commands.loading.deferred.is_empty() {
            return Ok(());
        }
        let now = Instant::now();
        self.commands.loading.deferred.expire(now);
        let mirror = self.live.service_ref().mirror();
        let Some(document) = self
            .focus_current()
            .and_then(|object| document_in_focus(mirror, object))
        else {
            return Ok(());
        };
        let Some((sender, file_path)) = mirror.reference(document) else {
            return Ok(());
        };
        if self.commands.loading.deferred.take(sender, file_path, now)
            && self.commands.loading.decide(
                [(document, ChangeLoad::CompleteState)].into_iter(),
                document,
            )
            && self.commands.say_all.is_none()
        {
            self.start_load_announcement(document)?;
        }
        Ok(())
    }

    // Cancel outstanding discovery without changing the load's terminal state.
    pub(super) fn discard_page_summary(&mut self) {
        if let Some(mut pending) = self.commands.loading.summary.take() {
            self.live
                .service()
                .cancel_page_summary(&mut pending.request);
        }
        if self.commands.loading.current_status == StateLoad::Summarizing {
            self.commands.loading.current_status = StateLoad::CancelledItem;
        }
    }

    // Announce the title and any structural summary as one utterance.
    fn announce_load(
        &mut self,
        document_value: ObjectId,
        summary: Option<&PageSummary>,
    ) -> Result<(), Box<dyn Error>> {
        let mirror = self.live.service_ref().mirror();
        let window_title = mirror
            .accessible_object(document_value)
            .and_then(|view| view.as_domain().object_name);
        let mut title = TextFixed::<CAPACITY_PHRASE_FOCUS>::new();
        write_summary_load(&mut title, window_title, self.voice.language())?;
        let mut phrase = TextFixed::<{ CAPACITY_PHRASE_FOCUS * 2 }>::new();
        phrase.write_str(title.as_str())?;
        if let Some(summary) = summary {
            write_page_summary(&mut phrase, self.voice.language(), summary)?;
        }
        // With a full queue it waits for its turn, as any other notice, and the reading goes on. It is
        // only said in its own page.
        let is_page = web_document(mirror, document_value) == Some(document_value);
        let scope = if is_page {
            Scope::Page(document_value)
        } else {
            Scope::of_application(self.bus.as_str())
        };
        if self.speak_in(scope, phrase.as_str(), ClassAnnouncement::ContinuationFocus)? {
            self.commands.loading.current_status = StateLoad::Announced;
        }
        Ok(())
    }
}

fn changes_of_document(
    verification_batch: &BatchEvents,
) -> impl Iterator<Item = (ReferenceObject<'_>, ChangeLoad)> {
    verification_batch
        .displayable()
        .filter_map(|(input_event, _)| {
            let change_event = match (input_event.class_kind, input_event.value_type) {
                ("Document", "LoadComplete") => ChangeLoad::CompleteState,
                ("Document", "Reload") => ChangeLoad::Restart,
                ("Document", "LoadStopped") => ChangeLoad::CancelledItem,
                ("Object", "StateChanged")
                    if input_event.detail == "busy" && input_event.data1 != 0 =>
                {
                    ChangeLoad::Restart
                }
                _ => return None,
            };
            Some((input_event.accessible_object, change_event))
        })
}

// Finds the document that contains the focus for the load notice.
fn document_in_focus(mirror: &Mirror, navigation_target: ObjectId) -> Option<ObjectId> {
    find_document(mirror, navigation_target, |view| is_document(view.role))
}

fn is_document(role: Role) -> bool {
    matches!(
        role,
        Role::DocumentWeb
            | Role::DocumentOfText
            | Role::Spreadsheet
            | Role::Presentation
            | Role::Mail
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    #[test]
    fn restart_enables_notice_and_cancel_discards_late_completion() {
        let active_state = ObjectId::new(1).unwrap();
        let unrelated = ObjectId::new(2).unwrap();
        let mut memory = MemoryLoad::default();
        assert!(!memory.decide(
            [(unrelated, ChangeLoad::CompleteState)].into_iter(),
            active_state
        ));
        assert!(memory.decide(
            [(active_state, ChangeLoad::CompleteState)].into_iter(),
            active_state
        ));
        memory.current_status = StateLoad::Announced;
        assert!(!memory.decide(
            [(active_state, ChangeLoad::CompleteState)].into_iter(),
            active_state
        ));
        let batch = [
            (active_state, ChangeLoad::Restart),
            (active_state, ChangeLoad::CompleteState),
            (active_state, ChangeLoad::CancelledItem),
            (active_state, ChangeLoad::CompleteState),
        ];
        assert!(!memory.decide(batch.into_iter(), active_state));
        assert!(!memory.decide(
            [(active_state, ChangeLoad::CompleteState)].into_iter(),
            active_state
        ));
        let batch = [
            (active_state, ChangeLoad::Restart),
            (active_state, ChangeLoad::CompleteState),
        ];
        assert!(memory.decide(batch.into_iter(), active_state));
    }

    // The page that was said loads again while the focus is nowhere, and ends before or after it
    // comes back.
    #[test]
    fn a_page_that_loads_again_without_focus_is_said_again() {
        let page = ObjectId::new(1).unwrap();
        let other = ObjectId::new(2).unwrap();
        let ends = || [(page, ChangeLoad::CompleteState)].into_iter();
        let mut memory = MemoryLoad::default();
        assert!(memory.decide(ends(), page));
        memory.current_status = StateLoad::Announced;
        memory.follow_without_focus([(other, ChangeLoad::Restart)].into_iter());
        memory.follow_without_focus(ends());
        assert!(!memory.decide(ends(), page));
        memory.follow_without_focus([(page, ChangeLoad::Restart)].into_iter());
        assert!(memory.decide(ends(), page));
        memory.follow_without_focus([(page, ChangeLoad::CancelledItem)].into_iter());
        assert!(!memory.decide(ends(), page));
    }
}
