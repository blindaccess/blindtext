//! Context relations reported when querying the current object.

use std::fmt::Write as _;

use accessible_mirror::{Mirror, ViewObject, attributes::Relation, option_flags};
use domain::{ObjectId, TextFixed};
use messages::speak_focus::{relations_of_context, write_relation_of_context};
use messages::{language::SessionLanguage, screen_reader::ReaderAnnouncement};

use super::web_metadata;
use crate::pending_phrase::CAPACITY_TEXT;

/// Adds the help, the action, the web data and the relations of an object.
pub fn add_context(
    phrase: &mut TextFixed<CAPACITY_TEXT>,
    mirror: &Mirror,
    origin_state: ObjectId,
    language: SessionLanguage,
) {
    let Some(view) = mirror.accessible_object(origin_state) else {
        return;
    };
    if view.defunct() {
        return;
    }
    add_notifications_of_state(phrase, &view, language);
    web_metadata::append(phrase, mirror, origin_state, language);
    if view.obsolete(option_flags::OBSOLETE_RELATIONS) {
        return;
    }
    let Some(relations) = mirror.relations(origin_state) else {
        return;
    };
    for value_type in relations_of_context() {
        let object_name = relations
            .clone()
            .filter(|relation| relation.type_known() == Some(value_type))
            .find_map(|relation| name_destination(mirror, origin_state, relation));
        if let Some(object_name) = object_name {
            let _ = write_relation_of_context(phrase, value_type, object_name, language);
        }
    }
}

// Add the help and the action that the states tell.
fn add_notifications_of_state(
    phrase: &mut TextFixed<CAPACITY_TEXT>,
    view: &ViewObject<'_>,
    language: SessionLanguage,
) {
    if view.obsolete(option_flags::OBSOLETE_STATES) {
        return;
    }
    let accessible_object = view.as_domain();
    let alerts = [
        accessible_object
            .has_help_without_description()
            .then_some(ReaderAnnouncement::HelpPopupAvailable),
        accessible_object
            .has_activation_prepared()
            .then_some(ReaderAnnouncement::ActionReady),
    ];
    for notice in alerts.into_iter().flatten() {
        if !phrase.is_empty() {
            let _ = phrase.write_str(", ");
        }
        let _ = phrase.write_str(notice.text(language));
    }
}

// The name of the object at the other end of a relation.
fn name_destination<'a>(
    mirror: &'a Mirror,
    origin_state: ObjectId,
    relation: Relation<'_>,
) -> Option<&'a str> {
    let destination = mirror.id_of(relation.bus, relation.path)?;
    let view = mirror.accessible_object(destination)?;
    if destination == origin_state {
        return None;
    }
    let object_name = view.lent_name()?.trim();
    (!object_name.is_empty()).then_some(object_name)
}
