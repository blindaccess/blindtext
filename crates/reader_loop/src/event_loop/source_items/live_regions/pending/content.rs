//! Reads the content of a region: its text, its embedded objects or its name.

use std::fmt::Write as _;

use crate::applications::AppQueries;
use crate::applications::RequestText;
use accessible_mirror::{Mirror, interfaces::Interface};
use domain::{LivePoliteness, ObjectId};

use super::embedded::Embedded;
use super::{Outcome, Step, embedded_outcome};
use application_layer::waiting_speech::NoticeText as Phrase;
use application_layer::{
    live_regions::{
        permissions::{address_of, allows_text},
        sources::EMBEDDED,
    },
    queries::{Applications, Reply, TextQueries},
};

// Requests plain text, with the accessible name as fallback.
pub(super) fn read_object(
    service: &mut AppQueries,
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
    if !view.interfaces.has(Interface::Text) {
        return name_text(mirror, object, politeness);
    }
    let Some(address) = address_of(mirror, object) else {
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
    service: &mut AppQueries,
    (request, embedded): (&mut RequestText, &mut Embedded),
    object: ObjectId,
    politeness: LivePoliteness,
) -> Outcome {
    let mut text = Phrase::new();
    match service.advance_text(request, &mut text) {
        Ok(Reply::Pending) => Outcome::Pending,
        Ok(Reply::Ready(())) if text.as_str().trim().is_empty() => {
            name_text(service.mirror(), object, politeness)
        }
        Ok(Reply::Ready(())) if text.as_str().contains(EMBEDDED) => {
            let Some(address) = address_of(service.mirror(), object) else {
                return Outcome::Discard;
            };
            let progress = embedded.start(service, &address, &text);
            embedded_outcome(service.mirror(), &progress, object, politeness, true)
        }
        Ok(Reply::Ready(())) => {
            text.drop_cut_word();
            Outcome::Ready(object, politeness, text)
        }
        _ => name_text(service.mirror(), object, politeness),
    }
}

// Use the name of the object when it has no text of its own. It may also be a fixed one, which says
// nothing about the change.
pub(super) fn name_text(mirror: &Mirror, object: ObjectId, politeness: LivePoliteness) -> Outcome {
    let mut text = Phrase::new();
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
