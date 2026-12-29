//! Presents changes in the live regions of the active document.

use std::error::Error;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use domain::{LiveRegionNavigation, ObjectId};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::navigation_target::{WebPlace, web_document};
use infrastructure_atspi::service::ServiceMirror;
use messages::clipboard::text_shortened;
use messages::command_notice::CommandNotice;
use messages::language::SessionLanguage;

use super::super::ReaderLoop;
use super::super::cut_text::write_or_notice;
use super::super::descendant::ancestor_check;
use super::unsaid::Scope;

mod changes;
mod collection;
mod page;
mod pending;
mod rewriting;
mod silence;
mod source;
mod turns;
use changes::region_changes;
use page::is_still_public;
use pending::PendingRegion;
pub(super) use pending::restart_batch;
use rewriting::{Rewrites, new_changes};
use silence::Silences;
pub(super) use source::Address;
use source::{Phrase, is_known_public};
use turns::{ReadyRegion, burst_end, take_ready};

/// Changes that are resolved at once, such as the errors of a form.
const REQUESTS: usize = 16;
const HISTORY_LENGTH: usize = 9;
const DUPLICATE_INTERVAL: Duration = Duration::from_millis(500);

pub(in super::super) struct LiveRegions {
    document: Option<ObjectId>,
    /// Since when nobody can tell the page of the focus, so its changes wait.
    unknown_since: Option<Instant>,
    /// Each request takes 20 KB, too much for the stack of the reader.
    pending: Vec<PendingRegion>,
    /// Changes received so far, to say them in their order.
    arrived: u64,
    /// When the last one came.
    last_arrival: Option<Instant>,
    rewrites: Rewrites,
    silences: Silences,
    history: [Option<Notice>; HISTORY_LENGTH],
    cursor: usize,
    /// What the last notice took the place of: the oldest one, and the place of the user.
    replaced: (Option<Notice>, usize),
}

impl Default for LiveRegions {
    // Reserve every request once, before the first change.
    fn default() -> Self {
        Self {
            document: None,
            unknown_since: None,
            pending: (0..REQUESTS).map(|_| PendingRegion::default()).collect(),
            arrived: 0,
            last_arrival: None,
            rewrites: Rewrites::default(),
            silences: Silences::default(),
            history: Default::default(),
            cursor: 0,
            replaced: (None, 0),
        }
    }
}

struct Notice {
    /// The object that reported the change.
    object: ObjectId,
    /// The object that has these words.
    part: ObjectId,
    text: Phrase,
    when: Instant,
    key: Option<u32>,
}

// The words as they are said: a text that is not whole tells it at its end.
fn said_text(text: &Phrase, language: SessionLanguage) -> Phrase {
    let mut said = Phrase::new_item();
    let words = (text.as_str().trim(), text.trimmed());
    let notice = text_shortened(language).trim_start_matches(". ");
    // the fixed buffer never returns an error
    let _ = write_or_notice(&mut said, words, notice, Phrase::write_str);
    said
}

impl LiveRegions {
    // Omit repeated editor status and marker messages from the same key.
    fn redundant_diagnostic(&self, mirror: &Mirror, notice: &Notice) -> bool {
        let marker = source::is_marker_message(mirror, notice.object);
        (marker || source::is_code_status(mirror, notice.object))
            && self.history.iter().flatten().any(|previous| {
                notice.when.saturating_duration_since(previous.when) <= DUPLICATE_INTERVAL
                    && previous.key == notice.key
                    && source::is_code_status(mirror, previous.object)
                    && (previous.text == notice.text
                        || (marker && previous.text.as_str().contains(notice.text.as_str().trim())))
            })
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

    // Reject what the same source or an object around it has just said. `holds` tells if its first
    // object contains the second one.
    fn remember(&mut self, notice: Notice, holds: impl Fn(ObjectId, ObjectId) -> bool) -> bool {
        let text = notice.text.as_str().trim();
        let is_told = |previous: &Notice| {
            let said = previous.text.as_str().trim();
            let is_around =
                holds(previous.object, notice.object) || holds(previous.part, notice.part);
            let is_same = previous.object == notice.object || holds(notice.object, previous.object);
            is_around && said.contains(text) || is_same && said == text
        };
        if self.history.iter().flatten().any(|previous| {
            notice.when.saturating_duration_since(previous.when) <= DUPLICATE_INTERVAL
                && is_told(previous)
        }) {
            return false;
        }
        self.history.rotate_right(1);
        self.replaced = (self.history[0].replace(notice), self.cursor);
        self.cursor = 0;
        true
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
            && self.remember(notice, holds)
    }

    // Note that a phrase was taken. One that nobody took may come again.
    fn settle(&mut self, mirror: &Mirror, ready: &ReadyRegion, is_taken: bool) {
        if !is_taken {
            self.forget_last();
            return;
        }
        if ready.part == ready.region
            && let Some((sender, file_path)) = mirror.reference(ready.region)
        {
            self.rewrites
                .note_said(ReferenceObject { sender, file_path });
        }
    }

    // Leave the history as it was before the last notice.
    fn forget_last(&mut self) {
        self.history[0] = self.replaced.0.take();
        self.history.rotate_left(1);
        self.cursor = self.replaced.1;
    }

    // Mantiene el historial y los pedidos ligados al documento activo. The changes that wait to know
    // the page of the focus belong to the new one, or to none.
    fn select(&mut self, service: &mut ServiceMirror, document: Option<ObjectId>) {
        if self.document == document {
            return;
        }
        for pending in &mut self.pending {
            if !pending.waits_for_page() {
                pending.discard(service);
            }
        }
        self.forget_history();
        self.silences.clear();
        self.rewrites = Rewrites::default();
        self.document = document;
    }

    fn forget_history(&mut self) {
        self.history = std::array::from_fn(|_| None);
        self.cursor = 0;
        self.replaced = (None, 0);
    }

    // Discards the requests and erases the saved phrases.
    fn clear(&mut self, service: &mut ServiceMirror) {
        for pending in &mut self.pending {
            pending.discard(service);
        }
        self.document = None;
        self.unknown_since = None;
        self.rewrites = Rewrites::default();
        self.forget_history();
    }

    // When a phrase that is ready can be said at the latest.
    pub(in super::super) fn deadline(&self, now: Instant) -> Option<Instant> {
        if self.unknown_since.is_some() {
            return self.page_deadline(now);
        }
        let waits = |slot: &PendingRegion| [slot.last_wait(), slot.again];
        let first = self.pending.iter().flat_map(waits).flatten().min()?;
        let burst = burst_end(self.last_arrival).filter(|end| *end > now);
        Some(burst.map_or(first, |end| end.min(first)))
    }

    // Goes through the saved utterances from the most recent.
    fn read(&mut self, movement: LiveRegionNavigation) -> Option<&Phrase> {
        let index = match movement {
            LiveRegionNavigation::Previous => self.cursor.saturating_add(1),
            LiveRegionNavigation::Next => self.cursor.checked_sub(1)?,
            LiveRegionNavigation::Last => 0,
        };
        let notice = self.history.get(index)?.as_ref()?;
        self.cursor = index;
        Some(&notice.text)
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
            regions.unknown_since = None;
            regions.select(service, document);
        }
        let changes: Vec<_> = region_changes(&self.verification_batch).collect();
        let parts = regions.rewrites.follow(&changes, Instant::now());
        let mirror = service.mirror();
        regions
            .rewrites
            .keep_words_of(|emitter| is_known_public(mirror, emitter));
        let changes = new_changes(&changes, &parts);
        regions.silences.doubt(service, &changes);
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
        let Some(document) = regions.document.filter(|_| is_known) else {
            return Ok(());
        };
        let settled = burst_end(regions.last_arrival).is_none_or(|end| now >= end);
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
        let text = self.announcement.live_regions.read(movement);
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
        let mut phrase = Phrase::new_item();
        phrase.write_str(text).unwrap();
        phrase
    }

    // Build a notice without a keyboard cause for the history tests.
    fn notice(object: ObjectId, text: &str, when: Instant) -> Notice {
        Notice {
            object,
            part: object,
            text: phrase(text),
            when,
            key: None,
        }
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

    // No object of these tests contains another.
    fn apart(_outer: ObjectId, _inner: ObjectId) -> bool {
        false
    }

    // Chromium reports a new message of a chat from the log, the message and each of its parts.
    #[test]
    fn a_message_is_not_said_again_by_its_parts() {
        let object = |id| ObjectId::new_item(id).unwrap();
        let (log, message, author) = (object(1), object(2), object(3));
        // The smaller identifier contains the greater one.
        let holds = |outer: ObjectId, inner: ObjectId| outer < inner;
        let start = Instant::now();
        let mut regions = LiveRegions::default();
        assert!(regions.remember(notice(log, "Ana: hello.", start), holds));
        assert!(!regions.remember(notice(message, "Ana: hello.", start), holds));
        assert!(!regions.remember(notice(author, "Ana:", start), holds));
        assert!(regions.remember(notice(log, "Luis: hello.", start), holds));
        let mut regions = LiveRegions::default();
        assert!(regions.remember(notice(message, "Ana: hello.", start), holds));
        assert!(!regions.remember(notice(log, "Ana: hello.", start), holds));
    }

    // Chromium tells of each part of a paragraph after its whole text. Two lines of a chat are not
    // parts of each other.
    #[test]
    fn a_text_is_not_said_again_by_what_was_added_to_it() {
        let object = |id| ObjectId::new_item(id).unwrap();
        let start = Instant::now();
        let added = |region, part, text| Notice {
            part,
            ..notice(region, text, start)
        };
        let (paragraph, link) = (object(4), object(5));
        let holds = |outer: ObjectId, inner: ObjectId| outer == object(4) && inner == object(5);
        let mut regions = LiveRegions::default();
        assert!(regions.remember(notice(paragraph, "Quedan tres lugares.", start), holds));
        assert!(!regions.remember(added(paragraph, link, "tres"), holds));
        assert!(regions.remember(added(paragraph, link, "cuatro"), holds));
        let (log, first, second) = (object(1), object(2), object(3));
        let holds = |outer: ObjectId, inner: ObjectId| outer == object(1) && inner != object(1);
        let mut regions = LiveRegions::default();
        assert!(regions.remember(added(log, first, "Ana: hello."), holds));
        assert!(regions.remember(added(log, second, "hello."), holds));
    }

    // A notice that nobody took leaves the nine ones before, and the user where they were.
    #[test]
    fn a_refused_notice_changes_nothing() {
        let mut regions = LiveRegions::default();
        let source = ObjectId::new_item(3).unwrap();
        let start = Instant::now();
        for index in 0..u64::try_from(HISTORY_LENGTH).unwrap() {
            let when = start + Duration::from_secs(index);
            assert!(regions.remember(notice(source, &format!("{index}."), when), apart));
        }
        regions.cursor = 4;
        let later = start + Duration::from_secs(60);
        assert!(regions.remember(notice(source, "Other.", later), apart));
        assert_eq!(regions.cursor, 0);
        regions.forget_last();
        assert_eq!(regions.cursor, 4);
        let texts: Vec<_> = regions.history.iter().flatten().collect();
        let texts: Vec<_> = texts.iter().map(|notice| notice.text.as_str()).collect();
        assert_eq!(
            texts,
            ["8.", "7.", "6.", "5.", "4.", "3.", "2.", "1.", "0."]
        );
    }

    // The words of a phrase of the history.
    fn read(regions: &mut LiveRegions, movement: LiveRegionNavigation) -> Option<&str> {
        regions.read(movement).map(Phrase::as_str)
    }

    // Keep different sources and later repetitions audible.
    #[test]
    fn repeated_delivery_from_same_source_is_said_once() {
        let mut regions = LiveRegions::default();
        let (first, other) = (
            ObjectId::new_item(7).unwrap(),
            ObjectId::new_item(8).unwrap(),
        );
        let start = Instant::now();
        assert!(regions.remember(notice(first, "Payment received.", start), apart));
        let soon = start + Duration::from_millis(120);
        assert!(!regions.remember(notice(first, "Payment received.", soon), apart));
        assert!(!regions.remember(notice(first, " Payment received.\n", soon), apart));
        // A reused buffer can retain bytes beyond the spoken text.
        let mut item = notice(first, "Payment received. Extra", soon);
        item.text.clear();
        item.text.write_str("Payment received.").unwrap();
        assert!(!regions.remember(item, apart));
        assert!(regions.remember(notice(first, "Payment pending.", soon), apart));
        assert!(regions.remember(notice(other, "Payment received.", soon), apart));
        let later = start + Duration::from_millis(900);
        assert!(regions.remember(notice(first, "Payment received.", later), apart));
    }

    #[test]
    fn history_walks_from_newest_and_stops_at_edges() {
        let mut regions = LiveRegions::default();
        let source = ObjectId::new_item(3).unwrap();
        let start = Instant::now();
        for (index, text) in ["Uno.", "Dos.", "Tres."].into_iter().enumerate() {
            let when = start + Duration::from_secs(u64::try_from(index).unwrap());
            assert!(regions.remember(notice(source, text, when), apart));
        }
        assert_eq!(
            read(&mut regions, LiveRegionNavigation::Last),
            Some("Tres.")
        );
        assert_eq!(
            read(&mut regions, LiveRegionNavigation::Previous),
            Some("Dos.")
        );
        assert_eq!(
            read(&mut regions, LiveRegionNavigation::Previous),
            Some("Uno.")
        );
        assert_eq!(read(&mut regions, LiveRegionNavigation::Previous), None);
        assert_eq!(read(&mut regions, LiveRegionNavigation::Next), Some("Dos."));
        assert_eq!(
            read(&mut regions, LiveRegionNavigation::Next),
            Some("Tres.")
        );
        assert_eq!(read(&mut regions, LiveRegionNavigation::Next), None);
        assert_eq!(
            read(&mut regions, LiveRegionNavigation::Previous),
            Some("Dos.")
        );
    }
}
