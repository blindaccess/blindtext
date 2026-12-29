//! What the relations of a focus add to the second part of its announcement.

use std::fmt::Write as _;

use domain::{AccessibleObject, CAPACITY_SEGMENTS, SegmentsPresentation, TextFixed};
use messages::language::SessionLanguage;
use messages::speak_focus::{write_focus_continuation, write_level_tree};

use super::super::CAPACITY_TEXT;
use super::super::relations::RelationsSpoken;
use super::PendingBatch;

// Write the states, the position and what the relations say. Tells whether a relation added something.
pub(super) fn write_continuation_related<'a>(
    relations: &'a RelationsSpoken,
    phrase: &mut TextFixed<CAPACITY_TEXT>,
    pending: &PendingBatch,
    mut accessible_object: AccessibleObject<'a>,
    language: SessionLanguage,
) -> Option<bool> {
    let name_own = accessible_object.object_name;
    let description_own = accessible_object.details;
    let position_own = (
        accessible_object.index_in_parent,
        accessible_object.size_of_group,
    );
    let error = relations.finish_work(&mut accessible_object);
    let segment_collection =
        SegmentsPresentation::<CAPACITY_SEGMENTS>::populate(&[], accessible_object);
    let written = write_focus_continuation(
        phrase,
        &segment_collection,
        accessible_object,
        pending.declared_value.parts,
        language,
    );
    if let Some(error) = error {
        if !phrase.is_empty() {
            let _ = phrase.write_str(", ");
        }
        let _ = phrase.write_str(error);
    }
    let tier = relations.tier(accessible_object.id);
    if let Some(tier) = tier {
        let _ = write_level_tree(phrase, tier, language);
    }
    // The fixed buffer never returns an error.
    let there_is_relation = (accessible_object.object_name != name_own
        && !pending.declared_value.parts.name)
        || accessible_object.details != description_own
        || (
            accessible_object.index_in_parent,
            accessible_object.size_of_group,
        ) != position_own
        || error.is_some()
        || tier.is_some();
    (written.is_ok() && !phrase.is_empty()).then_some(there_is_relation)
}
