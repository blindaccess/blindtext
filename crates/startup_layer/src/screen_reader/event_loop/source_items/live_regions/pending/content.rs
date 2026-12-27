//! Reads the content of a region: its text, its embedded objects or its name.

use std::fmt::Write as _;

use domain::{LivePoliteness, ObjectId};
use infrastructure_atspi::mirror::Mirror;
use infrastructure_atspi::service::{RequestText, ServiceMirror, StateText};

use super::super::source::{Address, EMBEDDED, Phrase, allows_text};
use super::embedded::Embedded;
use super::{Outcome, Step, embedded_outcome};

// Requests plain text, with the accessible name as fallback.
pub(super) fn read_object(
    service: &mut ServiceMirror,
    request: &mut RequestText,
    object: ObjectId,
    politeness: LivePoliteness,
) -> Outcome {
    let mirror = service.mirror();
    let Some(view) = mirror
        .accessible_object(object)
        .filter(|&view| allows_text(view))
    else {
        return Outcome::Discard;
    };
    if !view.interfaces.has("org.a11y.atspi.Text") {
        return name_text(mirror, object, politeness);
    }
    let Some(address) = Address::of(mirror, object) else {
        return Outcome::Discard;
    };
    if !service.has_room_for_notices(address.as_reference().sender) {
        return Outcome::Later(Step::Read(object, politeness));
    }
    if service
        .start_whole_text(request, address.as_reference())
        .is_err()
    {
        return Outcome::Discard;
    }
    Outcome::Next(Step::Text(object, politeness))
}

// Avoids saying incomplete spans or unresolved embedded objects.
pub(super) fn finish_text(
    service: &mut ServiceMirror,
    (request, embedded): (&mut RequestText, &mut Embedded),
    object: ObjectId,
    politeness: LivePoliteness,
) -> Outcome {
    let mut text = Phrase::new_item();
    match service.advance_text(request, &mut text) {
        Ok(StateText::InProgress) => Outcome::Pending,
        Ok(StateText::Completed) if text.as_str().trim().is_empty() => {
            name_text(service.mirror(), object, politeness)
        }
        Ok(StateText::Completed) if text.as_str().contains(EMBEDDED) => {
            let Some(address) = Address::of(service.mirror(), object) else {
                return Outcome::Discard;
            };
            let progress = embedded.start(service, &address, &text);
            embedded_outcome(service.mirror(), &progress, object, politeness, true)
        }
        Ok(StateText::Completed) => {
            text.drop_cut_word();
            Outcome::Ready(object, politeness, text)
        }
        _ => name_text(service.mirror(), object, politeness),
    }
}

// Use the name of the object when it has no text of its own. It may also be a fixed one, which says
// nothing about the change.
pub(super) fn name_text(mirror: &Mirror, object: ObjectId, politeness: LivePoliteness) -> Outcome {
    let mut text = Phrase::new_item();
    let Some(name) = mirror
        .accessible_object(object)
        .and_then(|view| view.as_domain().object_name)
    else {
        return Outcome::Discard;
    };
    let _ = text.write_str(name.trim());
    if text.is_empty() {
        return Outcome::Discard;
    }
    text.drop_cut_word();
    Outcome::Named(object, politeness, text)
}
