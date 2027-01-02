//! Load notice for the document that contains the user's focus.

use crate::LoopError;
use std::fmt::Write as _;
use std::task::Poll;
use std::time::Instant;

use crate::applications::Batch;
use crate::applications::RequestPageSummary;
use accessible_mirror::{
    Mirror,
    navigation_target::{LoadPlace, find_document, load_place, web_document},
};
use domain::{
    ClassAnnouncement, DocumentChange, Happening, ObjectId, PageSummary, ReferenceObject, Role,
    State, TextFixed,
};
use messages::screen_reader::write_summary_load;
use messages::speak_focus::CAPACITY_PHRASE_FOCUS;
use messages::web::write_page_summary;

use super::ReaderLoop;
use application_layer::{
    page_load::{LoadChange, PageLoad},
    queries::{EventBatch, PageSummaryQueries},
    waiting_speech::{Occupancy, Scope},
};

/// The load of the page of the user, and the question for its structure.
#[derive(Default)]
pub(super) struct DocumentLoad {
    page: PageLoad,
    summary: Option<Box<PendingPageSummary>>,
}

// Tie a summary request to the load that started it.
struct PendingPageSummary {
    document: ObjectId,
    request: RequestPageSummary,
    say_all: bool,
    /// The summary once it came, while the voice has no room for it.
    summary: Option<PageSummary>,
}

impl DocumentLoad {
    // Keep the load notice while canceling the impending automatic reading.
    pub(super) fn cancel_load_reading(&mut self) {
        if let Some(summary) = self.summary.as_mut() {
            summary.say_all = false;
        }
    }
}

impl ReaderLoop {
    pub(super) fn handle_loads_of_document(&mut self) -> Result<(), LoopError> {
        let mut changes = changes_of_document(&self.events).peekable();
        if changes.peek().is_none() {
            return Ok(());
        }
        self.announcement.confirmed_attributes.forget();
        let mirror = self.desk.live.service_ref().mirror();
        let focused_document = self
            .focus_current()
            .and_then(|navigation_target| document_in_focus(mirror, navigation_target));
        let page = &mut self.commands.loading.page;
        page.defer_others(
            changes_of_document(&self.events),
            focused_document.and_then(|document| mirror.reference(document)),
            |origin| {
                let document = mirror.id_of(origin.sender, origin.path);
                document.map_or(LoadPlace::Unknown, |document| load_place(mirror, document))
            },
            Instant::now(),
        );
        let changes = changes.filter_map(|(origin_state, change_event)| {
            mirror
                .id_of(origin_state.sender, origin_state.path)
                .map(|id| (id, change_event))
        });
        let was_announced = page.is_announced();
        let has_ended = page.follow(changes, focused_document);
        if was_announced && !page.is_announced() {
            // what waits for the voice tells a load that is over
            let page = &self.commands.loading.page;
            self.announcement.unsaid.leave_if(|scope| {
                matches!(scope, Scope::Page(document) | Scope::Document(document) if page.is_of(document))
            });
            self.cancel_web_say_all();
            self.forget_held_page();
        }
        match focused_document.filter(|_| has_ended) {
            Some(document) if self.commands.say_all.is_none() => {
                self.start_load_announcement(document)
            }
            _ => Ok(()),
        }
    }

    // Request web structure while keeping the basic notice for other documents.
    fn start_load_announcement(&mut self, document: ObjectId) -> Result<(), LoopError> {
        self.discard_page_summary();
        self.cancel_web_say_all();
        self.forget_held_page();
        if let Some(request) = self.desk.live.service().request_page_summary(document) {
            self.commands.loading.summary = Some(Box::new(PendingPageSummary {
                document,
                request,
                say_all: self.commands.say_all_on_page_load,
                summary: None,
            }));
            self.commands.loading.page.await_summary(true);
            return Ok(());
        }
        self.announce_load(document, None)
    }

    // Present the result only while its original load and focus remain current.
    pub(super) fn advance_load_announcement(&mut self) -> Result<(), LoopError> {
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
                .desk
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
        self.commands.loading.page.await_summary(false);
        self.announce_load(document, Some(&summary))?;
        if say_all && self.commands.loading.page.is_announced() {
            self.start_web_say_all(document);
        }
        Ok(())
    }

    // Tell whether the page still has the focus and nothing else is being read.
    fn summary_is_current(&self, document: ObjectId) -> bool {
        let focus_document = self
            .focus_current()
            .and_then(|object| document_in_focus(self.desk.live.service_ref().mirror(), object));
        self.commands.loading.page.is_summarizing(document)
            && focus_document == Some(document)
            && self.commands.say_all.is_none()
    }

    // Count the page again: the loss of events also took the roles of its objects.
    fn renew_page_summary(&mut self, document: ObjectId) {
        let service = self.desk.live.service();
        if let Some(pending) = self.commands.loading.summary.as_mut()
            && let Some(request) = service.request_page_summary(document)
        {
            let mut previous = std::mem::replace(&mut pending.request, request);
            service.cancel_page_summary(&mut previous);
            pending.summary = None;
        }
    }

    // Handle a completion that arrived before the focused document was known.
    fn advance_deferred_load(&mut self) -> Result<(), LoopError> {
        let now = Instant::now();
        if !self.commands.loading.page.has_deferred(now) {
            return Ok(());
        }
        let mirror = self.desk.live.service_ref().mirror();
        let Some(document) = self
            .focus_current()
            .and_then(|object| document_in_focus(mirror, object))
        else {
            return Ok(());
        };
        let Some(place) = mirror.reference(document) else {
            return Ok(());
        };
        if self.commands.loading.page.meet_page(document, place, now)
            && self.commands.say_all.is_none()
        {
            self.start_load_announcement(document)?;
        }
        Ok(())
    }

    // Cancel outstanding discovery without changing the load's terminal state.
    pub(super) fn discard_page_summary(&mut self) {
        if let Some(mut pending) = self.commands.loading.summary.take() {
            self.desk
                .live
                .service()
                .cancel_page_summary(&mut pending.request);
        }
        self.commands.loading.page.leave_summary();
    }

    // Announce the title and any structural summary as one utterance.
    fn announce_load(
        &mut self,
        document_value: ObjectId,
        summary: Option<&PageSummary>,
    ) -> Result<(), LoopError> {
        let mirror = self.desk.live.service_ref().mirror();
        let window_title = mirror
            .accessible_object(document_value)
            .and_then(|view| view.as_domain().object_name);
        let mut title = TextFixed::<CAPACITY_PHRASE_FOCUS>::new();
        write_summary_load(&mut title, window_title, self.desk.language)?;
        let mut phrase = TextFixed::<{ CAPACITY_PHRASE_FOCUS * 2 }>::new();
        phrase.write_str(title.as_str())?;
        if let Some(summary) = summary {
            write_page_summary(&mut phrase, self.desk.language, summary)?;
        }
        // With a full queue it waits for its turn, as any other notice, and the reading goes on. It is
        // only said in its own page.
        let is_page = web_document(mirror, document_value) == Some(document_value);
        let scope = if is_page {
            Scope::Page(document_value)
        } else {
            Scope::Document(document_value)
        };
        if self.speak_in(scope, phrase.as_str(), ClassAnnouncement::ContinuationFocus)? {
            self.commands.loading.page.note_announced();
        }
        Ok(())
    }
}

// Read what the pages of a batch tell of their loads.
fn changes_of_document(
    verification_batch: &Batch,
) -> impl Iterator<Item = (ReferenceObject<'_>, LoadChange)> {
    verification_batch.told().filter_map(|(event, _)| {
        let change = match event.what {
            Happening::Document(DocumentChange::Loaded) => LoadChange::Ended,
            Happening::Document(DocumentChange::Reloaded) => LoadChange::Restarted,
            Happening::Document(DocumentChange::Stopped) => LoadChange::Stopped,
            _ if event.turns(State::Busy, true) => LoadChange::Restarted,
            _ => return None,
        };
        Some((event.source, change))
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
