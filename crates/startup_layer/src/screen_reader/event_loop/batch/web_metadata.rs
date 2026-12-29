//! Adds the current attributes of the focus that belongs to a web document.

use domain::{AriaInvalid, ObjectAddress, ObjectId, Role, State, TextFixed, WebMetadata};
use infrastructure_atspi::{
    input_event::ReferenceObject,
    mirror::{Mirror, table::option_flags},
    navigation_target::web_document,
};
use messages::{language::SessionLanguage, web::append_web_metadata};

use super::super::relations::PLACE_OF_WORD;

// Interprets the attributes already read by the batch, without another round trip.
pub(in super::super) fn append<const N: usize>(
    out: &mut TextFixed<N>,
    mirror: &Mirror,
    object: ObjectId,
    language: SessionLanguage,
) -> bool {
    let Some(view) = mirror.accessible_object(object) else {
        return false;
    };
    if view.role == Role::FieldOfPassword || view.obsolete(option_flags::OBSOLETE_ATTRIBUTES) {
        return false;
    }
    let Some(attributes) = mirror.attributes(object) else {
        return false;
    };
    if is_replacement(mirror, &view)
        && let Some(word) = spelling_word(mirror, object)
    {
        return messages::web::append_spelling_word(out, language, word);
    }
    let editor = code_editor(mirror, &view, attributes.retrieve_value("class"));
    if !editor && web_document(mirror, object).is_none() {
        return false;
    }
    let metadata = WebMetadata::read(|key| attributes.retrieve_value(key));
    present_metadata(out, language, metadata, view.states, editor)
}

// Keep other ARIA information alongside the application-specific role.
fn present_metadata<const N: usize>(
    out: &mut TextFixed<N>,
    language: SessionLanguage,
    mut metadata: WebMetadata<'_>,
    states: domain::StateSet,
    editor: bool,
) -> bool {
    if states.includes(State::InputInvalidates)
        && matches!(metadata.invalid, Some(AriaInvalid::Value))
    {
        metadata.invalid = None;
    }
    if editor {
        metadata.role_description = None;
        messages::web::append_code_editor(out, language);
    }
    append_web_metadata(out, language, &metadata) || editor
}

// The field of Thunderbird where the replacement of a misspelled word is written.
fn is_replacement(mirror: &Mirror, view: &infrastructure_atspi::mirror::ViewObject<'_>) -> bool {
    view.role == Role::FieldOfText
        && !view.obsolete(option_flags::OBSOLETE_ATTRIBUTES)
        && mirror
            .attributes(view.id)
            .is_some_and(|list| list.retrieve_value("id") == Some("ReplaceWordInput"))
        && mirror
            .reference(view.id)
            .and_then(|(bus, _)| super::super::overview::name_application(mirror, bus))
            .is_some_and(|name| name.eq_ignore_ascii_case("thunderbird"))
}

// The spelling window of the focus, if the label of its word has not reached the mirror.
pub(in super::super) fn window_without_word(
    mirror: &Mirror,
    entry: ObjectId,
) -> Option<ObjectAddress> {
    let view = mirror.accessible_object(entry)?;
    if !is_replacement(mirror, &view) || spelling_word(mirror, entry).is_some() {
        return None;
    }
    let (sender, file_path) = mirror.reference(view.parent_node?)?;
    ObjectAddress::from_reference(ReferenceObject { sender, file_path })
}

// Only the focused replacement field can request the typo.
fn replacement_field(
    mirror: &Mirror,
    entry: ObjectId,
) -> Option<infrastructure_atspi::mirror::ViewObject<'_>> {
    let input = mirror.accessible_object(entry)?;
    (input.as_domain().index_in_parent == Some(4)
        && !input.obsolete(option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_STATES)
        && domain::object_current(input.states)
        && input.states.includes(State::Focused))
    .then_some(input)
}

// Thunderbird keeps the typo at index one even when adjacent labels are uncached.
fn spelling_word(mirror: &Mirror, entry: ObjectId) -> Option<&str> {
    let input = replacement_field(mirror, entry)?;
    let parent = input.as_domain().parent_node?;
    let mut labels = mirror
        .objects_of(input.application_layer)
        .filter_map(|item| {
            let view = item.as_domain();
            (view.parent_node == Some(parent)
                && view.index_in_parent == Some(PLACE_OF_WORD)
                && view.role == Role::Caption
                && !item.obsolete(option_flags::OBSOLETE_STATES)
                && domain::object_current(view.states)
                && view.states.includes(State::VisibleInScreen))
            .then_some(view.object_name?)
            .filter(|name| !name.is_empty())
        });
    let word = labels.next()?;
    labels.next().is_none().then_some(word)
}

// Use the existing editor identification for focused text presentation.
pub(in crate::screen_reader::event_loop) fn is_code_editor(
    mirror: &Mirror,
    object: ObjectId,
) -> bool {
    let Some(view) = mirror.accessible_object(object) else {
        return false;
    };
    if view.obsolete(option_flags::OBSOLETE_ATTRIBUTES) {
        return false;
    }
    let Some(attributes) = mirror.attributes(object) else {
        return false;
    };
    code_editor(mirror, &view, attributes.retrieve_value("class"))
}

// Identify the editor from its application root and input class.
fn code_editor(
    mirror: &Mirror,
    view: &infrastructure_atspi::mirror::ViewObject<'_>,
    classes: Option<&str>,
) -> bool {
    if view.as_domain().role != Role::FieldOfText
        || !view.states.includes(State::Editable)
        || view.obsolete(option_flags::OBSOLETE_STATES)
        || !domain::object_current(view.states)
    {
        return false;
    }
    let Some(classes) = classes else {
        return false;
    };
    mirror
        .reference(view.id)
        .and_then(|(bus, _)| super::super::overview::name_application(mirror, bus))
        .and_then(domain::ElectronApplication::from_root_name)
        .is_some_and(|app| app.is_code_editor(classes))
}
