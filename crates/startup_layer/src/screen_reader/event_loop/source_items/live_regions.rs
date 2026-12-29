//! Presents changes in the live regions of the active document.

use std::error::Error;
use std::fmt::Write as _;
use std::time::Instant;

use domain::{LiveRegionNavigation, ObjectId, ReferenceObject, WebPlace};
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::navigation_target::web_document;
use infrastructure_atspi::service::ServiceMirror;
use messages::clipboard::text_shortened;
use messages::command_notice::CommandNotice;
use messages::language::SessionLanguage;

use super::super::ReaderLoop;
use super::super::cut_text::write_or_notice;
use super::super::descendant::ancestor_check;
use application_layer::live_regions::{
    Arrivals, CAPACITY, Notice, NoticeHistory, PageWatch, ReadyRegion, Rewrites, Silences,
    new_changes,
};
use application_layer::waiting_speech::Scope;

mod changes;
mod collection;
mod page;
mod pending;
mod source;
mod turns;
use changes::{doubt_plain_objects, region_changes};
use page::is_still_public;
use pending::PendingRegion;
pub(super) use pending::restart_batch;
use source::{Phrase, is_known_public};
use turns::take_ready;

pub(in super::super) struct LiveRegions {
    page: PageWatch,
    /// Each request takes 20 KB, too much for the stack of the reader.
    pending: Vec<PendingRegion>,
    arrivals: Arrivals,
    rewrites: Rewrites,
    silences: Silences,
    history: NoticeHistory,
}

impl Default for LiveRegions {
    // Reserve every request once, before the first change.
    fn default() -> Self {
        Self {
            page: PageWatch::default(),
            pending: (0..CAPACITY).map(|_| PendingRegion::default()).collect(),
            arrivals: Arrivals::default(),
            rewrites: Rewrites::default(),
            silences: Silences::default(),
            history: NoticeHistory::default(),
        }
    }
}

// The words as they are said: a text that is not whole tells it at its end.
fn said_text(text: &Phrase, language: SessionLanguage) -> Phrase {
    let mut said = Phrase::new();
    let words = (text.as_str().trim(), text.trimmed());
    let notice = text_shortened(language).trim_start_matches(". ");
    // the fixed buffer never returns an error
    let _ = write_or_notice(&mut said, words, notice, Phrase::write_str);
    said
}

impl LiveRegions {
    // Omit repeated editor status and marker messages from the same key.
    fn redundant_diagnostic(&self, mirror: &Mirror, notice: &Notice) -> bool {
        let is_marker = source::is_marker_message(mirror, notice.object);
        let is_status = |object| source::is_code_status(mirror, object);
        self.history.repeats_status(notice, is_marker, is_status)
    }

    // Tell whether the words of a new object are those of its parent, of which the new ones were told.
    fn is_part_of_told(&self, mirror: &Mirror, ready: &ReadyRegion) -> bool {
        let parent = mirror.reference(ready.region);
        ready.part != ready.region
            && parent.is_some_and(|(sender, file_path)| {
                let words = (ready.text.as_str(), ready.arrival);
                let parent = ReferenceObject { sender, file_path };
                self.rewrites.has_told(parent, words)
            })
    }

    // Tell whether a phrase can still be said and is new, and note that it is.
    fn admit(
        &mut self,
        mirror: &Mirror,
        document: ObjectId,
        (ready, key): (&ReadyRegion, Option<u32>),
    ) -> bool {
        let notice = Notice {
            object: ready.region,
            part: ready.part,
            text: ready.text,
            when: Instant::now(),
            key,
        };
        let holds = |outer, inner| ancestor_check(mirror, outer, inner);

        [ready.region, ready.part].map(|id| is_still_public(mirror, document, id)) == [true; 2]
            && !ready.text.as_str().trim().is_empty()
            && !self.is_part_of_told(mirror, ready)
            && !self.redundant_diagnostic(mirror, &notice)
            && self.history.remember(notice, holds)
    }

    // Note that a phrase was taken. One that nobody took may come again.
    fn settle(&mut self, mirror: &Mirror, ready: &ReadyRegion, is_taken: bool) {
        if !is_taken {
            self.history.forget_last();
            return;
        }
        if ready.part == ready.region
            && let Some((sender, file_path)) = mirror.reference(ready.region)
        {
            self.rewrites
                .note_said(ReferenceObject { sender, file_path });
        }
    }

    // Keep the history and the requests of the active page. The changes that wait to know the page of the
    // focus belong to the new one, or to none.
    fn select(&mut self, service: &mut ServiceMirror, document: Option<ObjectId>) {
        if !self.page.enter(document) {
            return;
        }
        for pending in &mut self.pending {
            if !pending.waits_for_page() {
                pending.discard(service);
            }
        }
        self.history.clear();
        self.silences.clear();
        self.rewrites = Rewrites::default();
    }

    // Discards the requests and erases the saved phrases.
    fn clear(&mut self, service: &mut ServiceMirror) {
        for pending in &mut self.pending {
            pending.discard(service);
        }
        self.page.clear();
        self.rewrites = Rewrites::default();
        self.history.clear();
    }

    // When a phrase that is ready can be said at the latest.
    pub(in super::super) fn deadline(&self, now: Instant) -> Option<Instant> {
        if self.page.is_unknown() {
            let busy = self.pending.iter().filter(|slot| slot.busy());
            return self.page.next_look(busy.map(|slot| slot.arrival), now);
        }
        let waits = |slot: &PendingRegion| [slot.turn().last_wait(), slot.again];
        let first = self.pending.iter().flat_map(waits).flatten().min()?;
        Some(self.arrivals.look_before(first, now))
    }
}

impl ReaderLoop {
    /// Collects changes from the batch without waiting for provider queries.
    pub(super) fn collect_live_regions(&mut self) {
        if region_changes(&self.verification_batch).next().is_none() {
            return;
        }
        let document = match self.page_of_focus() {
            WebPlace::Inside(document) => Some(document),
            WebPlace::Unknown => None,
            WebPlace::Outside => return,
        };
        if document.is_none() {
            self.look_for_the_page();
        }
        let regions = &mut self.announcement.live_regions;
        let service = self.live.service();
        if document.is_some() {
            regions.page.find();
            regions.select(service, document);
        }
        let changes: Vec<_> = region_changes(&self.verification_batch).collect();
        let parts = regions.rewrites.follow(&changes, Instant::now());
        let mirror = service.mirror();
        regions
            .rewrites
            .keep_words_of(|emitter| is_known_public(mirror, emitter));
        let changes = new_changes(&changes, &parts);
        doubt_plain_objects(&mut regions.silences, service, &changes);
        regions.collect(service, (self.bus.as_str(), document), &changes);
    }

    /// Says the finished utterances with the region's politeness.
    pub(super) fn advance_live_regions(&mut self) -> Result<(), Box<dyn Error>> {
        if !self
            .announcement
            .live_regions
            .pending
            .iter()
            .any(PendingRegion::busy)
        {
            return Ok(());
        }
        let now = Instant::now();
        let is_known = self.follow_live_page(now);
        let regions = &mut self.announcement.live_regions;
        for slot in &mut regions.pending {
            slot.prepare(self.live.service(), now);
        }
        let Some(document) = regions.page.page().filter(|_| is_known) else {
            return Ok(());
        };
        let settled = regions.arrivals.are_over(now);
        while let Some(mut ready) = self.next_live_phrase(settled, now) {
            self.leave_private_words(document, &mut ready);
            let key = self.origin_state.last_key().map(|key| key.cause);
            let mirror = self.live.service_ref().mirror();
            let regions = &mut self.announcement.live_regions;
            if regions.admit(mirror, document, (&ready, key)) {
                let class = ready.politeness.announcement();
                let text = said_text(&ready.text, self.voice.language());
                let is_taken = self.speak_in(Scope::Page(document), text.as_str(), class)?;
                let mirror = self.live.service_ref().mirror();
                let regions = &mut self.announcement.live_regions;
                regions.settle(mirror, &ready, is_taken);
            }
        }
        Ok(())
    }

    // Say only what a part has by itself if one of the objects inside it is not public any more.
    fn leave_private_words(&self, document: ObjectId, ready: &mut ReadyRegion) {
        let mirror = self.live.service_ref().mirror();
        let Some(expansion) = ready.expansion else {
            return;
        };
        let mut objects = expansion.objects.iter().flatten();
        if !objects.all(|&object| is_still_public(mirror, document, object)) {
            ready.text = expansion.own;
        }
    }

    // Take the phrase whose turn it is.
    fn next_live_phrase(&mut self, settled: bool, now: Instant) -> Option<ReadyRegion> {
        let mirror = self.live.service_ref().mirror();
        let holds = |outer, inner| ancestor_check(mirror, outer, inner);
        let pending = &mut self.announcement.live_regions.pending;
        take_ready(pending, settled, now, holds)
    }

    /// Reads an earlier utterance of the active document.
    pub(in crate::screen_reader::event_loop) fn read_live_region(
        &mut self,
        movement: LiveRegionNavigation,
    ) -> Result<(), Box<dyn Error>> {
        // The last page may not be the one where the user is now, however long nobody can tell it.
        if self.page_of_focus() == WebPlace::Unknown {
            return self.say_command_notice(CommandNotice::Unavailable);
        }
        self.follow_live_page(Instant::now());
        self.phrase.clear();
        let language = self.voice.language();
        let boundary = messages::screen_reader::live_region_history_boundary(language);
        let text = self.announcement.live_regions.history.read(movement);
        let text = text.map(|text| said_text(text, language));
        self.phrase
            .write_str(text.as_ref().map_or(boundary, Phrase::as_str))?;
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        self.say_response_command(cause)
    }

    /// Releases requests and messages from the previous document.
    pub(super) fn discard_live_regions(&mut self) {
        self.discard_unsaid_of_pages();
        self.announcement.live_regions.clear(self.live.service());
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Arms a test phrase.
    fn phrase(text: &str) -> Phrase {
        let mut phrase = Phrase::new();
        phrase.write_str(text).unwrap();
        phrase
    }

    // A long change says that it is cut, now and when it is asked again.
    #[test]
    fn a_long_change_tells_that_it_is_cut() {
        let long = "palabra ".repeat(130) + "no";
        let mut text = phrase(&long);
        text.drop_cut_word();
        let said = said_text(&text, SessionLanguage::Spanish);
        assert!(!said.trimmed());
        assert!(said.as_str().ends_with("palabra. Texto recortado."));
        let whole = said_text(&phrase(" Listo.\n"), SessionLanguage::Spanish);
        assert_eq!(whole.as_str(), "Listo.");
    }
}
