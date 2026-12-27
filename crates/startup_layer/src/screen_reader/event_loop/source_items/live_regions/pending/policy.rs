//! Decides what a change says, once the attributes of its object are known.

use domain::{LivePoliteness, ObjectId};
use infrastructure_atspi::live_region::LiveAttributes;
use infrastructure_atspi::service::{RequestText, ServiceMirror};

use super::super::source::{EMBEDDED, RegionChange};
use super::{Outcome, Step, Target, read_object};

// Uses the event's text or looks for the object containing the atomic region.
pub(super) fn interpret(
    service: &mut ServiceMirror,
    text: &mut RequestText,
    event: &RegionChange,
    object: ObjectId,
    target: Target,
) -> Outcome {
    let mirror = service.mirror();
    let Some(attributes) = mirror
        .attributes(object)
        .and_then(|attributes| LiveAttributes::from_attributes(&attributes))
    else {
        return Outcome::Discard;
    };
    let (politeness, distance) = match target {
        Target::Source if !attributes.region.relevance.includes(event.kind) => {
            return Outcome::Discard;
        }
        Target::Source if !attributes.region.atomic => {
            return read_change(service, text, event, attributes.region.politeness);
        }
        Target::Source => (attributes.region.politeness, 0),
        Target::Atomic {
            distance,
            politeness,
        } => (politeness, distance),
    };
    let outcome = atomic_text(service, text, object, attributes, (politeness, distance));
    or_its_words(outcome, event, politeness)
}

// Climbs in a bounded way to the object that declares the atomic context.
fn atomic_text(
    service: &mut ServiceMirror,
    request: &mut RequestText,
    object: ObjectId,
    attributes: LiveAttributes,
    (politeness, distance): (LivePoliteness, usize),
) -> Outcome {
    if attributes.atomic_root || attributes.region_root {
        return read_object(service, request, object, politeness);
    }
    if distance >= domain::MAXIMUM_ANCESTORS {
        return Outcome::Discard;
    }
    service
        .mirror()
        .accessible_object(object)
        .and_then(|view| view.parent_node)
        .map_or(Outcome::Discard, |parent| {
            Outcome::Next(Step::Inspect(
                parent,
                Target::Atomic {
                    distance: distance + 1,
                    politeness,
                },
            ))
        })
}

// Presents the inserted span or requests the new child's content.
fn read_change(
    service: &mut ServiceMirror,
    request: &mut RequestText,
    event: &RegionChange,
    politeness: LivePoliteness,
) -> Outcome {
    let has_objects = event.text.as_str().contains(EMBEDDED);
    if !event.text.is_empty() && !has_objects {
        return Outcome::Ready(event.source, politeness, event.text);
    }
    // The text of the source begins with the change, so each object can be read in its place.
    let whole = (has_objects && event.from_start).then_some(event.source);
    let outcome = match event.child.or(whole) {
        Some(object) => read_object(service, request, object, politeness),
        None => Outcome::Discard,
    };
    or_its_words(outcome, event, politeness)
}

// Say at least the words that the change brought when its object could not be read, before its name.
pub(super) fn or_its_words(
    outcome: Outcome,
    event: &RegionChange,
    politeness: LivePoliteness,
) -> Outcome {
    match (outcome, event.words()) {
        (Outcome::Discard | Outcome::Named(..), Some(words)) => {
            Outcome::Ready(event.source, politeness, words)
        }
        (outcome, _) => outcome,
    }
}
