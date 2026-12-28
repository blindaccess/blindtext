//! Says simultaneous changes in the order of the page.
//!
//! A browser reports them in an order of its own. Each change also asks its own questions, and the
//! answers of the last one may come first.

use std::time::{Duration, Instant};

use domain::{LiveChange, LivePoliteness, ObjectId};
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::service::{ServiceMirror, compare_places};

use super::REQUESTS;
use super::pending::{MAXIMUM_EMBEDDED, PendingRegion};
use super::source::Phrase;

/// What a change says.
#[derive(Clone, Copy)]
pub(super) struct ReadyRegion {
    /// The object that reports the change.
    pub region: ObjectId,
    /// The object that has these words: the one before, or one that was added to it.
    pub part: ObjectId,
    pub politeness: LivePoliteness,
    pub text: Phrase,
    /// When the change came.
    pub arrival: Instant,
    /// The objects inside the part whose words are among these.
    pub expansion: Option<Expansion>,
}

/// The words of a part that came from the objects inside it.
#[derive(Clone, Copy)]
pub(super) struct Expansion {
    pub objects: [Option<ObjectId>; MAXIMUM_EMBEDDED],
    /// What the part says by itself.
    pub own: Phrase,
}

/// How long a phrase waits for an earlier change that takes longer to resolve.
const LONGEST_HOLD: Duration = Duration::from_millis(250);

/// How long to wait for the rest of the changes that a page made at once. A browser reports them
/// in two or three milliseconds, and the reader may wake up after the first ones.
const BURST_PAUSE: Duration = Duration::from_millis(10);

// Tell when no more changes are expected with the last one.
pub(super) fn burst_end(last_arrival: Option<Instant>) -> Option<Instant> {
    last_arrival.map(|arrival| arrival + BURST_PAUSE)
}

impl PendingRegion {
    // Tell whether the phrase of the change is still unknown.
    fn resolving(&self) -> bool {
        self.busy() && (self.ready.is_none() || self.is_held())
    }

    // The object whose words are ready to be said.
    fn said_part(&self) -> Option<ObjectId> {
        let ready = self.ready.as_ref().filter(|_| !self.is_held());
        ready.map(|(region, _)| region.part)
    }

    // The object whose words are being asked, or cannot be said yet.
    fn asked_part(&self) -> Option<ObjectId> {
        if let Some((region, _)) = self.ready.as_ref().filter(|_| self.is_held()) {
            return Some(region.part);
        }
        let event = self.event.as_ref().filter(|_| self.ready.is_none())?;
        Some(event.child.unwrap_or(event.source))
    }

    // Tell whether the slot only waits to know if its page wants to hear a removal.
    fn holds_removal(&self) -> bool {
        let event = self.event.as_ref().map(|event| event.kind);
        let kind = event.or_else(|| self.unresolved.as_ref().map(|change| change.kind));
        self.ready.is_none() && kind == Some(LiveChange::Removal)
    }

    // Resolve the change and keep its phrase for its turn.
    pub(super) fn prepare(&mut self, service: &mut ServiceMirror, now: Instant) {
        if self.ready.is_none() {
            self.ready = self.advance(service, now).map(|region| (region, now));
        }
        self.confirm_public(service, now);
    }

    // Tell until when the phrase may wait for its turn.
    pub(super) fn last_wait(&self) -> Option<Instant> {
        let ready = self.ready.as_ref().filter(|_| !self.is_held());
        ready.map(|(_, since)| *since + LONGEST_HOLD)
    }
}

// Find a free slot, or else the one of a removal that can leave it to a change with content: first one
// that nobody knows yet if the page wants to tell, and for what is surely live, any of them.
fn slot_for(pending: &[PendingRegion], kind: LiveChange, is_sure: bool) -> Option<usize> {
    let has_content = kind != LiveChange::Removal;
    let find = |gives_way: fn(&PendingRegion) -> bool| pending.iter().position(gives_way);
    let mut found = find(|slot| !slot.busy());
    if has_content {
        found = found.or_else(|| find(|slot| slot.holds_removal() && !slot.is_sure));
    }
    if has_content && is_sure {
        found = found
            .or_else(|| find(PendingRegion::holds_removal))
            .or_else(|| find(PendingRegion::is_in_doubt));
    }
    found
}

// Give the slot for a change, without what it had.
pub(super) fn free_slot<'a>(
    pending: &'a mut [PendingRegion],
    service: &mut ServiceMirror,
    (kind, is_sure): (LiveChange, bool),
) -> Option<&'a mut PendingRegion> {
    let slot = pending.get_mut(slot_for(pending, kind, is_sure)?)?;
    if slot.busy() {
        slot.discard(service);
    }
    Some(slot)
}

// Give a slot that nobody uses.
pub(super) fn idle_slot(pending: &mut [PendingRegion]) -> Option<&mut PendingRegion> {
    pending.iter_mut().find(|slot| !slot.busy())
}

// Give the changes that wait the turns up to the last one, in the order of the page.
pub(super) fn follow_page(
    pending: &mut [PendingRegion],
    last: u64,
    (mirror, document): (&Mirror, ObjectId),
) {
    let turns: [u64; REQUESTS] = std::array::from_fn(|index| {
        let Some(slot) = pending.get(index).filter(|slot| slot.busy()) else {
            return 0;
        };
        let later = pending.iter().filter(|other| {
            other.busy()
                && compare_places(mirror, document, (slot.place, other.place))
                    .then(slot.order.cmp(&other.order))
                    .is_lt()
        });
        last.saturating_sub(later.count() as u64)
    });
    for (slot, turn) in pending.iter_mut().zip(turns) {
        slot.order = turn;
    }
}

// Take the next phrase in the order of the changes, whose questions may end in another one. An
// object goes before what it has inside, which its own words may already have. `holds` tells if its
// first object contains the second one.
pub(super) fn take_ready(
    pending: &mut [PendingRegion],
    settled: bool,
    now: Instant,
    holds: impl Fn(ObjectId, ObjectId) -> bool,
) -> Option<ReadyRegion> {
    let unresolved = pending.iter().filter(|slot| slot.resolving());
    let earliest = unresolved.map(|slot| slot.order).min();
    // A phrase that has waited long enough brings with it the ones that go before.
    let overdue = pending
        .iter()
        .filter_map(PendingRegion::last_wait)
        .any(|limit| limit <= now);
    let (order, part) = pending
        .iter()
        .filter_map(|slot| Some((slot.order, slot.said_part()?)))
        .min_by_key(|(order, _)| *order)?;
    let around = |object: Option<ObjectId>| object.is_some_and(|object| holds(object, part));
    let waits_for_outer = pending.iter().any(|slot| around(slot.asked_part()));
    let in_turn = settled && !waits_for_outer && earliest.is_none_or(|earliest| order < earliest);
    if !in_turn && !overdue {
        return None;
    }
    let outer = pending.iter().position(|slot| around(slot.said_part()));
    let first = pending
        .iter()
        .position(|slot| slot.order == order && slot.said_part().is_some());
    let slot = pending.get_mut(outer.or(first)?)?;
    slot.ready.take().map(|(region, _)| region)
}

#[cfg(test)]
mod tests {
    use domain::{Role, StateSet};
    use infrastructure_atspi::input_event::ReferenceObject;
    use infrastructure_atspi::mirror::interfaces::Interfaces;
    use infrastructure_atspi::mirror::{LimitsMirror, Mirror};

    use super::super::source::{ChangedContent, RegionChange, UnresolvedChange};
    use super::*;

    const SENDER: &str = ":1.7";

    // A change with this place whose phrase is known since a moment.
    fn ready(order: u64, since: Instant) -> PendingRegion {
        let object = ObjectId::new_item(u32::try_from(order).unwrap()).unwrap();
        let region = ReadyRegion {
            region: object,
            part: object,
            politeness: LivePoliteness::Polite,
            text: Phrase::new_item(),
            arrival: since,
            expansion: None,
        };
        let mut slot = PendingRegion::default();
        slot.order = order;
        slot.ready = Some((region, since));
        slot
    }

    // A page with some paragraphs.
    fn page(paragraphs: &[&str]) -> (Mirror, ObjectId) {
        let mut mirror = Mirror::new_item(LimitsMirror::default()).unwrap();
        mirror.register_application(SENDER).unwrap();
        let states = StateSet::default();
        {
            let mut document = mirror.edit(SENDER, "/page").unwrap();
            document.index_card("", "", 0, None);
            document.role(Role::DocumentWeb.input_value());
            document.states(states);
            document.interfaces(Interfaces::default());
        }
        for path in paragraphs {
            let mut paragraph = mirror.edit(SENDER, path).unwrap();
            paragraph.index_card("", "", 0, Some((SENDER, "/page")));
            paragraph.role(Role::Paragraph.input_value());
            paragraph.states(states);
            paragraph.interfaces(Interfaces::default());
        }
        let document = mirror.id_de(SENDER, "/page").unwrap();
        (mirror, document)
    }

    // Say everything that is ready and give the objects.
    fn say_all(pending: &mut [PendingRegion], now: Instant) -> Vec<u32> {
        std::iter::from_fn(|| take_ready(pending, true, now, apart))
            .map(|region| region.part.input_value())
            .collect()
    }

    // No object of most of these tests contains another.
    fn apart(_outer: ObjectId, _inner: ObjectId) -> bool {
        false
    }

    // Firefox tells of a link before the text that has it, and both are known at the same moment, or
    // the text a bit later. The text goes first, and does not make the link wait for ever.
    #[test]
    fn an_object_goes_before_what_it_has_inside() {
        let now = Instant::now();
        let holds =
            |outer: ObjectId, inner: ObjectId| (outer.input_value(), inner.input_value()) == (9, 5);
        let next = |pending: &mut [PendingRegion], now| {
            take_ready(pending, true, now, holds).map(|region| region.part.input_value())
        };
        let mut pending = vec![ready(5, now), ready(9, now), ready(7, now)];
        let said: Vec<_> = std::iter::from_fn(|| next(&mut pending, now)).collect();
        assert_eq!(said, [9, 5, 7]);
        let mut asked = PendingRegion::default();
        asked.order = 9;
        asked.event = Some(RegionChange {
            source: ObjectId::new_item(9).unwrap(),
            kind: LiveChange::Text,
            text: Phrase::new_item(),
            child: None,
            alert: false,
            from_start: true,
        });
        let mut pending = vec![ready(5, now), asked];
        assert_eq!(next(&mut pending, now), None);
        assert_eq!(next(&mut pending, now + LONGEST_HOLD), Some(5));
    }

    // The slots are used again in any order, and the phrases still follow the changes.
    #[test]
    fn phrases_follow_the_order_of_the_changes() {
        let now = Instant::now();
        let mut pending = vec![
            ready(3, now),
            PendingRegion::default(),
            ready(1, now),
            ready(2, now),
        ];
        // While more changes may come nothing is said, but not for ever.
        assert!(take_ready(&mut pending, false, now, apart).is_none());
        let late = now + LONGEST_HOLD;
        let mut waited = vec![ready(4, now)];
        assert!(take_ready(&mut waited, false, late, apart).is_some());
        assert_eq!(say_all(&mut pending, now), [1, 2, 3]);
    }

    // The last change waited longer than the one before it: both are said, and nothing is late.
    #[test]
    fn a_late_phrase_brings_the_ones_before_it() {
        let start = Instant::now();
        let after = |milliseconds| start + Duration::from_millis(milliseconds);
        let mut pending = vec![ready(3, start), ready(2, after(200)), ready(4, after(240))];
        let mut said = Vec::new();
        while let Some(region) = take_ready(&mut pending, false, after(250), apart) {
            said.push(region.part.input_value());
        }
        assert_eq!(said, [2, 3]);
        let mut limits = pending.iter().filter_map(PendingRegion::last_wait);
        assert!(limits.all(|limit| limit > after(250)));
    }

    // The third paragraph was reported first, and a change without a place goes last.
    #[test]
    fn simultaneous_changes_follow_the_page() {
        let (mirror, document) = page(&["/one", "/two", "/three"]);
        let now = Instant::now();
        let mut pending: Vec<_> = (0..REQUESTS).map(|_| PendingRegion::default()).collect();
        for (slot, order, path) in [
            (4, 11, "/three"),
            (0, 12, "/new"),
            (7, 13, "/one"),
            (2, 14, "/two"),
        ] {
            pending[slot] = ready(order, now);
            pending[slot].place = mirror.id_de(SENDER, path);
        }
        follow_page(&mut pending, 14, (&mirror, document));
        assert_eq!(say_all(&mut pending, now), [13, 14, 11, 12]);
    }

    // With every slot taken, a new text goes in the place of a removal.
    #[test]
    fn a_new_text_takes_the_place_of_a_removal() {
        let (_, document) = page(&["/one"]);
        let waiting = |kind| {
            let child = ReferenceObject {
                sender: SENDER,
                file_path: "/gone",
            };
            let emitter = ReferenceObject {
                sender: SENDER,
                file_path: "/one",
            };
            let content = ChangedContent::Child(child);
            let mut slot = PendingRegion::default();
            slot.unresolved =
                UnresolvedChange::new_item((SENDER, Some(document)), emitter, kind, content);
            slot
        };
        let mut pending = vec![waiting(LiveChange::Addition), waiting(LiveChange::Removal)];
        assert_eq!(slot_for(&pending, LiveChange::Text, false), Some(1));
        // a removal that the page surely wants to tell only leaves its place to something as sure
        pending[1].is_sure = true;
        assert_eq!(slot_for(&pending, LiveChange::Text, false), None);
        assert_eq!(slot_for(&pending, LiveChange::Text, true), Some(1));
        assert_eq!(slot_for(&pending, LiveChange::Removal, true), None);
        pending.push(PendingRegion::default());
        assert_eq!(slot_for(&pending, LiveChange::Text, false), Some(2));
        pending.remove(1);
        pending.pop();
        assert_eq!(slot_for(&pending, LiveChange::Text, false), None);
        // what is surely live does not wait for what nobody knows yet
        assert_eq!(slot_for(&pending, LiveChange::Text, true), Some(0));
        pending[0].is_sure = true;
        assert_eq!(slot_for(&pending, LiveChange::Text, true), None);
    }
}
