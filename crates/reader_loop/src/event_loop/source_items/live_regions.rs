//! Presents changes in the live regions of the active document.

use crate::LoopError;
use std::fmt::Write as _;
use std::time::Instant;

use crate::applications::AppQueries;
use accessible_mirror::{Mirror, navigation_target::web_document};
use domain::{LiveRegionNavigation, ObjectId, ReferenceObject, WebPlace};
use messages::clipboard::text_shortened;
use messages::command_notice::CommandNotice;
use messages::language::SessionLanguage;

use super::super::ReaderLoop;

mod changes;
mod collection;
mod page;
mod pending;
mod turns;
use application_layer::waiting_speech::NoticeText as Phrase;
use application_layer::{
    cut_text::write_or_notice,
    known_objects::ancestry::ancestor_check,
    live_regions::{
        Arrivals, CAPACITY, Notice, NoticeHistory, PageWatch, PhraseSources, ReadyRegion, Rewrites,
        Silences, new_changes,
        permissions::{is_known_public, is_still_public},
        sources::{is_code_status, is_marker_message},
    },
    waiting_speech::Scope,
};
use changes::{doubt_plain_objects, region_changes};
use pending::PendingRegion;
pub(super) use pending::restart_batch;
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
        let is_marker = is_marker_message(mirror, notice.object);
        let is_status = |object| is_code_status(mirror, object);
        self.history.repeats_status(notice, is_marker, is_status)
    }

    // Tell whether the words of a new object are those of its parent, of which the new ones were told.
    fn is_part_of_told(&self, mirror: &Mirror, ready: &ReadyRegion) -> bool {
        let parent = mirror.reference(ready.region);
        ready.part != ready.region
            && parent.is_some_and(|(sender, path)| {
                let words = (ready.text.as_str(), ready.arrival);
                let parent = ReferenceObject { sender, path };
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
            expansion: ready.expansion,
            when: Instant::now(),
            key,
        };
        let holds = |outer, inner| ancestor_check(mirror, outer, inner);

        [ready.region, ready.part].map(|id| is_still_public(mirror, document, id)) == [true; 2]
            && !ready.text.as_str().trim().is_empty()
            && !self.is_part_of_told(mirror, ready)
            && !self.redundant_diagnostic(mirror, &notice)
            && if is_code_status(mirror, notice.object) {
                self.history.remember_status(notice, holds)
            } else {
                self.history.remember(notice, holds)
            }
    }

    // Note that a phrase was taken. One that nobody took may come again.
    fn settle(&mut self, mirror: &Mirror, ready: &ReadyRegion, is_taken: bool) {
        if !is_taken {
            self.history.forget_last();
            return;
        }
        if ready.part == ready.region
            && let Some((sender, path)) = mirror.reference(ready.region)
        {
            self.rewrites
                .note_said(ReferenceObject { sender, path }, ready.text.as_str());
        }
    }

    // Keep the history and the requests of the active page. The changes that wait to know the page of the
    // focus belong to the new one, or to none.
    fn select(&mut self, service: &mut AppQueries, document: Option<ObjectId>) {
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
    fn clear(&mut self, service: &mut AppQueries) {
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
        if region_changes(&self.events).next().is_none() {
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
        let service = self.desk.live.service();
        if document.is_some() {
            regions.page.find();
            regions.select(service, document);
        }
        let changes: Vec<_> = region_changes(&self.events).collect();
        let parts = regions.rewrites.follow(&changes, Instant::now());
        let mirror = service.mirror();
        regions
            .rewrites
            .keep_words_of(|emitter| is_known_public(mirror, emitter));
        let changes = new_changes(&changes, &parts);
        doubt_plain_objects(&mut regions.silences, service, &changes);
        regions.collect(service, (self.desk.bus.as_str(), document), &changes);
    }

    /// Says the finished utterances with the region's politeness.
    pub(super) fn advance_live_regions(&mut self) -> Result<(), LoopError> {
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
            slot.prepare(self.desk.live.service(), now);
        }
        let Some(document) = regions.page.page().filter(|_| is_known) else {
            return Ok(());
        };
        let settled = regions.arrivals.are_over(now);
        while let Some(mut ready) = self.next_live_phrase(settled, now) {
            self.leave_private_words(document, &mut ready);
            let key = self.desk.causes.last_key().map(|key| key.cause);
            let mirror = self.desk.live.service_ref().mirror();
            let regions = &mut self.announcement.live_regions;
            if regions.admit(mirror, document, (&ready, key)) {
                let class = ready.politeness.announcement();
                let text = said_text(&ready.text, self.desk.language);
                let scope = Scope::Region {
                    page: document,
                    sources: PhraseSources::of(&ready),
                };
                let is_taken = self.speak_in(scope, text.as_str(), class)?;
                let mirror = self.desk.live.service_ref().mirror();
                let regions = &mut self.announcement.live_regions;
                regions.settle(mirror, &ready, is_taken);
            }
        }
        Ok(())
    }

    // Say only what a part has by itself if one of the objects inside it is not public any more.
    fn leave_private_words(&self, document: ObjectId, ready: &mut ReadyRegion) {
        let mirror = self.desk.live.service_ref().mirror();
        let Some(expansion) = ready.expansion else {
            return;
        };
        let mut objects = expansion.objects.iter().flatten();
        if !objects.all(|&object| is_still_public(mirror, document, object)) {
            ready.text = expansion.own;
            ready.expansion = None;
        }
    }

    // Take the phrase whose turn it is.
    fn next_live_phrase(&mut self, settled: bool, now: Instant) -> Option<ReadyRegion> {
        let mirror = self.desk.live.service_ref().mirror();
        let holds = |outer, inner| ancestor_check(mirror, outer, inner);
        let pending = &mut self.announcement.live_regions.pending;
        take_ready(pending, settled, now, holds)
    }

    /// Reads an earlier utterance of the active document.
    pub(in crate::event_loop) fn read_live_region(
        &mut self,
        movement: LiveRegionNavigation,
    ) -> Result<(), LoopError> {
        // The last page may not be the one where the user is now, however long nobody can tell it.
        if self.page_of_focus() == WebPlace::Unknown {
            return self.say_command_notice(CommandNotice::Unavailable);
        }
        self.follow_live_page(Instant::now());
        self.desk.phrase.clear();
        let language = self.desk.language;
        let boundary = messages::screen_reader::live_region_history_boundary(language);
        let regions = &mut self.announcement.live_regions;
        let (page, mirror) = (regions.page.page(), self.desk.live.service_ref().mirror());
        let is_public = |object| page.is_some_and(|page| is_still_public(mirror, page, object));
        let text = regions.history.read(movement).map(|notice| {
            let words = notice.public_words(is_public);
            words.map(|words| said_text(words, language))
        });
        let said = match &text {
            Some(Some(text)) => text.as_str(),
            Some(None) => CommandNotice::Unavailable.text(language),
            None => boundary,
        };
        self.desk.phrase.write_str(said)?;
        let cause = self.desk.causes.of_source(self.desk.marker.now_ns());
        self.say_response_command(cause)
    }

    /// Releases requests and messages from the previous document.
    pub(super) fn discard_live_regions(&mut self) {
        self.discard_unsaid_of_pages();
        self.announcement
            .live_regions
            .clear(self.desk.live.service());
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
