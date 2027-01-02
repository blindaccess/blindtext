//! Reads the changes of a batch that a live region may want to tell.

use std::time::Instant;

use crate::applications::AppQueries;
use crate::applications::Batch;
use application_layer::{
    live_regions::{Change, Silences, permissions::plain_object, sources::content_of},
    queries::{AttributeQueries, EventBatch},
};

// Select the events of the batch that can belong to a live region.
pub(super) fn region_changes(batch: &Batch) -> impl Iterator<Item = Change<'_>> {
    batch.told().filter_map(|(event, _)| {
        let (kind, content) = content_of(&event)?;
        Some((event.source, kind, content))
    })
}

// Forget the answers about the objects of these changes that may not be the last word.
pub(super) fn doubt_plain_objects(
    silences: &mut Silences,
    service: &mut AppQueries,
    changes: &[Change<'_>],
) {
    let now = Instant::now();
    for &(emitter, ..) in changes {
        let object = plain_object(service.mirror(), emitter);
        if let Some(object) = object.filter(|&object| silences.is_doubtful(object, now)) {
            service.doubt_attributes(object);
        }
    }
}
