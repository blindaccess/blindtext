//! Reads the changes of a batch that a live region may want to tell.

use std::time::Instant;

pub(super) use application_layer::live_regions::Change;
use application_layer::live_regions::{ChangedContent, Silences};
use domain::{LiveChange, ObjectId, ReferenceObject};
use infrastructure_atspi::batch_events::BatchEvents;
use infrastructure_atspi::live_region::is_plain;
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::service::ServiceMirror;

use super::super::super::descendant::ancestor_check;
use super::source::{EMBEDDED, content_of, known, surely_announces};

// Select the events of the batch that can belong to a live region.
pub(super) fn region_changes(batch: &BatchEvents) -> impl Iterator<Item = Change<'_>> {
    batch.displayable().filter_map(|(event, _)| {
        let (kind, content) = content_of(&event)?;
        Some((event.accessible_object, kind, content))
    })
}

// Tell if another change surely has what this one says, or will be read whole with it. One whose policy
// is still to be asked may say nothing, so both go on, and what is repeated is left out when it is said.
pub(super) fn is_told_by_another(
    mirror: &Mirror,
    changes: &[Change<'_>],
    (emitter, kind, content): Change<'_>,
) -> bool {
    match content {
        ChangedContent::Text(..) => within_addition(mirror, changes, emitter),
        ChangedContent::Child(_) => {
            kind == LiveChange::Addition && within_rewrite(mirror, changes, emitter)
        }
        ChangedContent::Alert => false,
    }
}

// Tell if the batch also has the whole text of the object, with a mark for each one inside it.
fn within_rewrite(mirror: &Mirror, changes: &[Change<'_>], parent: ReferenceObject<'_>) -> bool {
    changes.iter().any(|&(emitter, kind, content)| {
        emitter == parent
            && kind == LiveChange::Text
            && matches!(content, ChangedContent::Text(words, 0) if words.contains(EMBEDDED))
            && surely_announces(mirror, emitter, (kind, content))
    })
}

// Tell if the batch also adds, as a whole, the object that holds this text.
fn within_addition(mirror: &Mirror, changes: &[Change<'_>], emitter: ReferenceObject<'_>) -> bool {
    let Some(source) = mirror.id_of(emitter.sender, emitter.file_path) else {
        return false;
    };
    changes.iter().any(|&(parent, kind, content)| {
        let ChangedContent::Child(child) = content else {
            return false;
        };
        kind == LiveChange::Addition
            && known(mirror, parent)
            && surely_announces(mirror, parent, (kind, content))
            && mirror
                .id_of(child.sender, child.file_path)
                .is_some_and(|child| child == source || ancestor_check(mirror, child, source))
    })
}

// Forget the answers about the objects of these changes that may not be the last word.
pub(super) fn doubt_plain_objects(
    silences: &mut Silences,
    service: &mut ServiceMirror,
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

// The object of a reference, if what is known of it does not name any live region.
fn plain_object(mirror: &Mirror, object: ReferenceObject<'_>) -> Option<ObjectId> {
    let view = mirror.accessible_object(mirror.id_of(object.sender, object.file_path)?)?;
    is_plain(mirror, &view).then_some(view.id)
}
