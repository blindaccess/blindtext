//! Loads into the mirror the objects of a region that the provider did not publish in its cache.

use crate::applications::AppQueries;
use domain::{ObjectAddress, ObjectId};

use super::PendingRegion;
use crate::applications::BatchFocus;
use application_layer::{
    live_regions::{permissions::is_stale, sources::UnresolvedChange},
    queries::{AttributeQueries, CardQueries, StateBatchFocus},
};

impl PendingRegion {
    // Tell whether the change waits to know the page of the focus.
    pub(in super::super) fn waits_for_page(&self) -> bool {
        let is_unbound = |change: &UnresolvedChange| change.document.is_none();
        self.unresolved.as_ref().is_some_and(is_unbound)
    }

    // Give its page to a change that waited for it, and tell whether it did.
    pub(in super::super) fn enter_page(
        &mut self,
        service: &mut AppQueries,
        document: ObjectId,
    ) -> bool {
        let waits = |change: &mut UnresolvedChange| change.document.is_none();
        let Some(mut change) = self.unresolved.take_if(waits) else {
            return false;
        };
        change.document = Some(document);
        self.resolve(service, change);
        true
    }

    // Asks the provider for the object the mirror does not yet know.
    pub(in super::super) fn resolve(&mut self, service: &mut AppQueries, change: UnresolvedChange) {
        if change.document.is_none() {
            self.unresolved = Some(change);
            return;
        }
        let Some(address) = change.unknown(service.mirror()) else {
            if let Some(event) = change.validate(service.mirror()) {
                self.load(event);
            }
            return;
        };
        if restart_batch(&mut self.batch, service, &address) {
            self.unresolved = Some(change);
        }
    }

    // Advances the object load and validates the change when the mirror has it.
    pub(super) fn advance_resolution(&mut self, service: &mut AppQueries) {
        if self.waits_for_page() {
            return;
        }
        let (Some(change), Some(batch)) = (self.unresolved.as_mut(), self.batch.as_mut()) else {
            self.unresolved = None;
            return;
        };
        match service.advance_batch_focus(batch) {
            Ok(StateBatchFocus::InProgress) => return,
            Ok(StateBatchFocus::Completed(_)) => {}
            Err(_) => {
                self.unresolved = None;
                return;
            }
        }
        // two references and one retry in case the provider was slow; after that it is discarded
        change.attempts += 1;
        if change.attempts < 3
            && let Some(address) = change.unknown(service.mirror())
            && restart_batch(&mut self.batch, service, &address)
        {
            return;
        }
        if let Some(event) = self
            .unresolved
            .take()
            .and_then(|change| change.validate(service.mirror()))
        {
            self.load(event);
        }
    }
}

// Reuse the metadata request for subsequent objects. A page that has just changed answers late.
pub(in super::super::super) fn restart_batch(
    slot: &mut Option<BatchFocus>,
    service: &mut AppQueries,
    address: &ObjectAddress,
) -> bool {
    let reference = address.as_reference();
    let batch = slot.get_or_insert_with(BatchFocus::new);
    // No event may tell that an object is up to date again, so its states are asked too.
    let mirror = service.mirror();
    let object = mirror.id_of(reference.sender, reference.path);
    if let Some(object) = object.filter(|&object| is_stale(mirror, object)) {
        service.doubt_states(object);
    }
    service
        .send_patient_focus(batch, reference.sender, reference.path)
        .is_ok()
}
