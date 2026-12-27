//! Gives a slot to each change that the user may want to hear.

use std::time::Instant;

use domain::{LiveChange, ObjectId};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::service::ServiceMirror;

use super::LiveRegions;
use super::changes::{Change, is_told_by_another};
use super::pending::PendingRegion;
use super::source::{
    ChangedContent, RegionChange, UnresolvedChange, has_old_name, is_settled, known, may_announce,
    surely_announces,
};
use super::turns::{follow_page, free_slot, idle_slot};

impl LiveRegions {
    // Give a slot to each change that the user may want to hear. The added objects go first, because
    // their text already has what their parts report, and the removals go last, because few pages
    // ask to hear them. What is surely live takes its place before what has to be asked.
    pub(super) fn collect(
        &mut self,
        service: &mut ServiceMirror,
        page: (&str, Option<ObjectId>),
        changes: &[Change<'_>],
    ) {
        for is_sure in [true, false] {
            for wanted in [LiveChange::Addition, LiveChange::Text, LiveChange::Removal] {
                if wanted != LiveChange::Removal || page.1.is_some() {
                    self.collect_kind(service, page, changes, (wanted, is_sure));
                }
            }
        }
        self.collect_covered(service, page, changes);
        if let Some(document) = page.1 {
            follow_page(
                &mut self.pending,
                self.arrived,
                (service.mirror(), document),
            );
        }
    }

    // Give a slot to each change of one kind, while there are any.
    fn collect_kind(
        &mut self,
        service: &mut ServiceMirror,
        page: (&str, Option<ObjectId>),
        changes: &[Change<'_>],
        wanted: (LiveChange, bool),
    ) {
        let now = Instant::now();
        for &change in changes {
            let mirror = service.mirror();
            let (emitter, kind, content) = change;
            if kind != wanted.0
                || !may_announce(mirror, emitter, (kind, content))
                || surely_announces(mirror, emitter, (kind, content)) != wanted.1
                || is_told_by_another(mirror, changes, change)
            {
                continue;
            }
            let place = nearest_known(mirror, emitter, content);
            let Some(slot) = free_slot(&mut self.pending, service, wanted) else {
                return;
            };
            self.arrived += 1;
            self.last_arrival = Some(now);
            (slot.order, slot.place) = (self.arrived, place);
            (slot.arrival, slot.is_sure) = (now, wanted.1);
            start_change(slot, service, page, change);
        }
    }

    // Keep the texts that came with a new object that has them inside, if there is room. The object may
    // not be able to say them, and they are left out when it does.
    fn collect_covered(
        &mut self,
        service: &mut ServiceMirror,
        page: (&str, Option<ObjectId>),
        changes: &[Change<'_>],
    ) {
        let now = Instant::now();
        for &change in changes {
            let mirror = service.mirror();
            let (emitter, kind, content) = change;
            if kind != LiveChange::Text
                || !may_announce(mirror, emitter, (kind, content))
                || !is_told_by_another(mirror, changes, change)
            {
                continue;
            }
            let place = nearest_known(mirror, emitter, content);
            let is_sure = surely_announces(mirror, emitter, (kind, content));
            let Some(slot) = idle_slot(&mut self.pending) else {
                return;
            };
            self.arrived += 1;
            (slot.order, slot.place) = (self.arrived, place);
            (slot.arrival, slot.is_sure) = (now, is_sure);
            start_change(slot, service, page, change);
        }
    }
}

// The object that tells where the change is in the page: the added one, or the one that reports it.
fn nearest_known(
    mirror: &Mirror,
    emitter: ReferenceObject<'_>,
    content: ChangedContent<'_>,
) -> Option<ObjectId> {
    let added = match content {
        ChangedContent::Child(child) => Some(child),
        ChangedContent::Text(..) | ChangedContent::Alert => None,
    };
    added
        .into_iter()
        .chain([emitter])
        .find(|&object| known(mirror, object))
        .and_then(|object| mirror.id_de(object.sender, object.file_path))
}

// Read a change of known objects at once, or load first the ones that the mirror lacks. Without
// its page it waits.
fn start_change(
    slot: &mut PendingRegion,
    service: &mut ServiceMirror,
    (bus, document): (&str, Option<ObjectId>),
    (emitter, kind, content): Change<'_>,
) {
    let mirror = service.mirror();
    let content_known = match content {
        ChangedContent::Child(child) => is_settled(mirror, child),
        ChangedContent::Text(..) => true,
        ChangedContent::Alert => !has_old_name(mirror, emitter),
    };
    if let Some(document) = document
        && is_settled(mirror, emitter)
        && content_known
    {
        if let Some(event) = RegionChange::new_item(mirror, document, emitter, kind, content) {
            slot.load(event);
        }
    } else if let Some(change) = UnresolvedChange::new_item((bus, document), emitter, kind, content)
    {
        // Firefox does not publish the page's text objects to the cache
        slot.resolve(service, change);
    }
}
