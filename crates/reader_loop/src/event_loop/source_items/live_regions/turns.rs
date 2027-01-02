//! Tells how far each change is, and gives the phrases and the slots in the order that they take.

use std::time::Instant;

use crate::applications::AppQueries;
use accessible_mirror::{Mirror, page_order::compare_places};
use application_layer::live_regions::{
    CAPACITY, ReadyRegion, Stage, Turn, free_turn, next_turn, page_orders,
};
use domain::{LiveChange, ObjectId};

use super::pending::PendingRegion;

impl PendingRegion {
    // The turn of this change among the others.
    pub(super) fn turn(&self) -> Turn {
        Turn {
            order: self.order,
            place: self.place,
            is_sure: self.is_sure,
            stage: self.stage(),
        }
    }

    // Tell how far the change is from being said.
    fn stage(&self) -> Stage {
        if let Some((region, since)) = &self.ready {
            let (part, since) = (region.part, *since);
            return if self.is_held() {
                Stage::Held { part }
            } else {
                Stage::Ready { part, since }
            };
        }
        let event = self.event.as_ref();
        let unresolved = self.unresolved.as_ref();
        if event.is_none() && unresolved.is_none() {
            return Stage::Free;
        }
        Stage::Asking {
            part: event.map(|event| event.child.unwrap_or(event.source)),
            kind: event
                .map(|event| event.kind)
                .or_else(|| unresolved.map(|change| change.kind)),
            in_doubt: self.is_in_doubt(),
        }
    }

    // Resolve the change and keep its phrase for its turn.
    pub(super) fn prepare(&mut self, service: &mut AppQueries, now: Instant) {
        if self.ready.is_none() {
            self.ready = self.advance(service, now).map(|region| (region, now));
        }
        self.confirm_public(service, now);
    }
}

// The turns of all the slots.
pub(super) fn turns_of(pending: &[PendingRegion]) -> [Turn; CAPACITY] {
    std::array::from_fn(|index| {
        let slot = pending.get(index);
        slot.map_or(Turn::FREE, PendingRegion::turn)
    })
}

// Give the slot for a change, without what it had.
pub(super) fn free_slot<'a>(
    pending: &'a mut [PendingRegion],
    service: &mut AppQueries,
    (kind, is_sure): (LiveChange, bool),
) -> Option<&'a mut PendingRegion> {
    let index = free_turn(&turns_of(pending), kind, is_sure)?;
    let slot = pending.get_mut(index)?;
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
    let compare = |one, other| compare_places(mirror, document, (one, other));
    let orders = page_orders(&turns_of(pending), last, compare);
    for (slot, order) in pending.iter_mut().zip(orders) {
        slot.order = order;
    }
}

// Take the phrase whose turn it is. `holds` tells if its first object contains the second one.
pub(super) fn take_ready(
    pending: &mut [PendingRegion],
    settled: bool,
    now: Instant,
    holds: impl Fn(ObjectId, ObjectId) -> bool,
) -> Option<ReadyRegion> {
    let index = next_turn(&turns_of(pending), settled, now, holds)?;
    let slot = pending.get_mut(index)?;
    slot.ready.take().map(|(region, _)| region)
}

#[cfg(test)]
mod tests {
    use application_layer::live_regions::ChangedContent;
    use domain::{LivePoliteness, ReferenceObject};

    use super::*;
    use accessible_mirror::test_objects::web_page;
    use application_layer::live_regions::sources::UnresolvedChange;
    use application_layer::waiting_speech::NoticeText as Phrase;

    const SENDER: &str = ":1.7";

    // A change with this place whose phrase is known since a moment.
    fn ready(order: u64, part: ObjectId, since: Instant) -> PendingRegion {
        let region = ReadyRegion {
            region: part,
            part,
            politeness: LivePoliteness::Polite,
            text: Phrase::new(),
            arrival: since,
            expansion: None,
        };
        let mut slot = PendingRegion::default();
        (slot.order, slot.place) = (order, Some(part));
        slot.ready = Some((region, since));
        slot
    }

    // The third paragraph was reported first.
    #[test]
    fn simultaneous_changes_follow_the_page() {
        let mirror = web_page(SENDER, "/page", &["/one", "/two", "/three"]);
        let id = |path| mirror.id_of(SENDER, path).unwrap();
        let now = Instant::now();
        let mut pending: Vec<_> = (0..CAPACITY).map(|_| PendingRegion::default()).collect();
        for (slot, order, path) in [(4, 11, "/three"), (7, 12, "/one"), (2, 13, "/two")] {
            pending[slot] = ready(order, id(path), now);
        }
        follow_page(&mut pending, 13, (&mirror, id("/page")));
        let take = || take_ready(&mut pending, true, now, |_, _| false);
        let said: Vec<_> = std::iter::from_fn(take).map(|one| one.part).collect();
        assert_eq!(said, ["/one", "/two", "/three"].map(id));
        assert!(pending.iter().all(|slot| slot.stage() == Stage::Free));
    }

    // A change whose object has to be asked keeps its slot, and tells what it is about.
    #[test]
    fn a_change_that_is_not_resolved_takes_a_slot() {
        let object = |path| ReferenceObject {
            sender: SENDER,
            path,
        };
        let content = ChangedContent::Child(object("/gone"));
        let mut slot = PendingRegion::default();
        slot.unresolved =
            UnresolvedChange::new((SENDER, None), object("/one"), LiveChange::Removal, content);
        let asking = |in_doubt| Stage::Asking {
            part: None,
            kind: Some(LiveChange::Removal),
            in_doubt,
        };
        assert_eq!(slot.stage(), asking(true));
        slot.is_sure = true;
        assert_eq!(slot.stage(), asking(false));
    }
}
