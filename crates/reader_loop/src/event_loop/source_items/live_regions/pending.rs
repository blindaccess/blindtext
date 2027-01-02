//! Bounded queries to resolve a live-region utterance.

use std::time::{Duration, Instant};

use crate::applications::AppQueries;
use crate::applications::BatchFocus;
use crate::applications::RequestObjectAttributes;
use crate::applications::RequestText;
use accessible_mirror::{Mirror, ViewObject, live_attributes::knows_live_attributes, option_flags};
use domain::{LivePoliteness, ObjectId};

use application_layer::waiting_speech::NoticeText as Phrase;
use application_layer::{
    live_regions::{
        ReadyRegion,
        permissions::{address_of, allows_text},
        sources::{RegionChange, UnresolvedChange},
    },
    queries::{Applications, AttributeQueries, CardQueries, Reply, TextQueries},
};

mod confirmation;
mod content;
mod embedded;
mod policy;
mod resolution;
pub(super) use confirmation::Confirming;
use content::{finish_text, name_text, read_object};
use embedded::{Embedded, Progress};
use policy::{interpret, or_its_words};
pub(in super::super) use resolution::restart_batch;

/// The wait before asking again for attributes that came incomplete, doubled each time.
const FIRST_COMPLETION: Duration = Duration::from_millis(20);
const MAXIMUM_INCOMPLETE: u8 = 6;
/// Nobody wants to hear a change that is older than this.
const LONGEST_ASKING: Duration = Duration::from_secs(10);

#[derive(Clone, Copy)]
enum Target {
    Source,
    Atomic {
        distance: usize,
        politeness: LivePoliteness,
    },
}

enum Step {
    Inspect(ObjectId, Target),
    Attributes(ObjectId, Target),
    Read(ObjectId, LivePoliteness),
    Text(ObjectId, LivePoliteness),
    Embedded(ObjectId, LivePoliteness),
}

// The utterance is held in a fixed buffer without reserving memory when delivered.
#[allow(clippy::large_enum_variant)]
enum Outcome {
    Next(Step),
    /// The application has enough questions to answer, so this step waits for another turn.
    Later(Step),
    /// The attributes did not come, or came with little more than the tag, so they are asked again a
    /// bit later.
    Incomplete(Step),
    Pending,
    Ready(ObjectId, LivePoliteness, Phrase),
    /// Only the name of the object is known, which may say nothing about the change.
    Named(ObjectId, LivePoliteness, Phrase),
    Discard,
}

/// The questions of a change.
struct Requests<'a> {
    attributes: &'a mut RequestObjectAttributes,
    text: &'a mut RequestText,
    embedded: &'a mut Embedded,
    /// Nobody asks again after this answer.
    is_last: bool,
}

pub(super) struct PendingRegion {
    /// The place of this change among those that arrived.
    pub(super) order: u64,
    /// Where the change is in the page, if the mirror knows it.
    pub(super) place: Option<ObjectId>,
    /// When the change came.
    pub(super) arrival: Instant,
    /// Its object was known to be a live region when it came.
    pub(super) is_sure: bool,
    pub(super) ready: Option<(ReadyRegion, Instant)>,
    pub event: Option<RegionChange>,
    pub(super) unresolved: Option<UnresolvedChange>,
    /// When to ask again for the attributes that came incomplete, and how many times it was done.
    pub(super) again: Option<Instant>,
    incomplete: u8,
    pub(super) confirming: Confirming,
    batch: Option<BatchFocus>,
    step: Option<Step>,
    attributes: RequestObjectAttributes,
    text: RequestText,
    embedded: Embedded,
}

impl Default for PendingRegion {
    // Reserves query storage before using it.
    fn default() -> Self {
        Self {
            order: 0,
            place: None,
            arrival: Instant::now(),
            is_sure: false,
            ready: None,
            event: None,
            unresolved: None,
            again: None,
            incomplete: 0,
            confirming: Confirming::No,
            batch: None,
            step: None,
            attributes: RequestObjectAttributes::default(),
            text: RequestText::default(),
            embedded: Embedded::default(),
        }
    }
}

impl PendingRegion {
    // Start with the attributes of the emitter, except for an alert, which is said whole.
    pub(super) fn load(&mut self, event: RegionChange) {
        self.step = Some(if event.alert {
            Step::Read(event.source, LivePoliteness::Assertive)
        } else {
            Step::Inspect(event.source, Target::Source)
        });
        self.event = Some(event);
        (self.again, self.incomplete) = (None, 0);
        // the objects of a change that failed say nothing about this one
        self.embedded.forget_objects();
    }

    // Indicates whether the slot is still occupied by a change.
    pub(super) fn busy(&self) -> bool {
        self.event.is_some() || self.unresolved.is_some() || self.ready.is_some()
    }

    // Tell whether it is still to be known if the page wants to tell this change.
    pub(super) fn is_in_doubt(&self) -> bool {
        let is_asking = matches!(self.step, Some(Step::Inspect(..) | Step::Attributes(..)));
        !self.is_sure && self.ready.is_none() && (self.unresolved.is_some() || is_asking)
    }

    // Cancels a query for a document that lost focus.
    pub(super) fn discard(&mut self, service: &mut AppQueries) {
        service.cancel_object_attributes(&mut self.attributes);
        service.cancel_text(&mut self.text);
        self.embedded.cancel(service);
        if let Some(batch) = self.batch.as_mut() {
            service.cancel_batch_focus(batch);
        }
        self.unresolved = None;
        self.step = None;
        self.event = None;
        self.ready = None;
        self.again = None;
        self.confirming = Confirming::No;
    }

    // Advances without waiting for the provider and returns the finished utterances.
    pub(super) fn advance(
        &mut self,
        service: &mut AppQueries,
        now: Instant,
    ) -> Option<ReadyRegion> {
        if self.unresolved.is_some() {
            self.advance_resolution(service);
        }
        if self.again.is_some_and(|when| now < when) {
            return None;
        }
        self.again = None;
        // What was said would be about another moment, and nobody else could use the slot.
        if self.busy() && now.saturating_duration_since(self.arrival) >= LONGEST_ASKING {
            self.discard(service);
            return None;
        }
        let event = self.event.as_ref()?;
        let mut step = self.step.take()?;
        let is_last = self.incomplete >= MAXIMUM_INCOMPLETE;
        let outcome = loop {
            let mut requests = Requests {
                attributes: &mut self.attributes,
                text: &mut self.text,
                embedded: &mut self.embedded,
                is_last,
            };
            match advance_step(service, &mut requests, event, &step) {
                Outcome::Next(next) => step = next,
                Outcome::Pending => break Outcome::Later(step),
                outcome => break outcome,
            }
        };
        self.settle(outcome, now)
    }

    // Keep what is left to do, or give what is ready.
    fn settle(&mut self, outcome: Outcome, now: Instant) -> Option<ReadyRegion> {
        match outcome {
            Outcome::Next(next) | Outcome::Later(next) => self.step = Some(next),
            Outcome::Incomplete(next) if self.incomplete < MAXIMUM_INCOMPLETE => {
                self.again = Some(now + FIRST_COMPLETION * (1 << self.incomplete));
                self.incomplete += 1;
                self.step = Some(next);
            }
            Outcome::Ready(part, politeness, text) | Outcome::Named(part, politeness, text) => {
                // Keep child additions and text insertions tied to their emitting region.
                let event = self.event.take()?;
                let is_child = event.child == Some(part);
                return Some(ReadyRegion {
                    region: if is_child { event.source } else { part },
                    part,
                    politeness,
                    text,
                    arrival: self.arrival,
                    expansion: self.embedded.take_expansion(),
                });
            }
            Outcome::Pending | Outcome::Incomplete(_) | Outcome::Discard => self.event = None,
        }
        None
    }
}

// Checks that the object keeps its role before querying or reading its reply.
fn advance_step(
    service: &mut AppQueries,
    requests: &mut Requests<'_>,
    event: &RegionChange,
    step: &Step,
) -> Outcome {
    let object = match *step {
        Step::Inspect(object, _)
        | Step::Attributes(object, _)
        | Step::Read(object, _)
        | Step::Text(object, _)
        | Step::Embedded(object, _) => object,
    };
    let mirror = service.mirror();
    let Some(view) = mirror
        .accessible_object(object)
        .filter(|&view| allows_text(view))
    else {
        service.cancel_object_attributes(requests.attributes);
        service.cancel_text(requests.text);
        requests.embedded.cancel(service);
        return Outcome::Discard;
    };
    match *step {
        Step::Inspect(_, target) if knows_live_attributes(mirror, &view) => {
            interpret(service, requests.text, event, object, target)
        }
        Step::Inspect(_, target) => start_attributes(service, requests, object, target),
        Step::Attributes(_, target) => {
            finish_attributes(service, requests, event, (object, target))
        }
        Step::Read(_, politeness) => {
            let outcome = read_object(service, requests.text, object, politeness);
            or_its_words(outcome, event, politeness)
        }
        Step::Text(_, politeness) => {
            let requests = (&mut *requests.text, &mut *requests.embedded);
            let outcome = finish_text(service, requests, object, politeness);
            or_its_words(outcome, event, politeness)
        }
        Step::Embedded(_, politeness) => {
            let outcome = advance_embedded(service, requests.embedded, object, politeness);
            or_its_words(outcome, event, politeness)
        }
    }
}

// Take the answer about the attributes, and go on with what they say. What did not come is asked
// again, and at the end an answer with little is enough, but not the one from before a change.
fn finish_attributes(
    service: &mut AppQueries,
    requests: &mut Requests<'_>,
    event: &RegionChange,
    (object, target): (ObjectId, Target),
) -> Outcome {
    let Some(address) = address_of(service.mirror(), object) else {
        service.cancel_object_attributes(requests.attributes);
        return Outcome::Discard;
    };
    let reply = service.advance_object_attributes(requests.attributes, address.as_reference());
    let (is_whole, is_current) = match reply {
        Ok(Reply::Pending) => return Outcome::Pending,
        Ok(Reply::Ready(())) => {
            let mirror = service.mirror();
            let view = mirror.accessible_object(object);
            let is_old = |view: ViewObject<'_>| view.obsolete(option_flags::OBSOLETE_ATTRIBUTES);
            let is_current = view.is_none_or(|view| !is_old(view));
            (has_whole_attributes(mirror, object), is_current)
        }
        _ => (false, false),
    };
    // The policy from before a change says nothing about now.
    if is_whole || requests.is_last && is_current {
        interpret(service, requests.text, event, object, target)
    } else {
        Outcome::Incomplete(Step::Inspect(object, target))
    }
}

// Tell whether the answer has more than the little that comes first about a new page.
fn has_whole_attributes(mirror: &Mirror, object: ObjectId) -> bool {
    mirror
        .accessible_object(object)
        .is_none_or(|view| knows_live_attributes(mirror, &view))
}

// Continues with the next embedded object of the atomic region.
fn advance_embedded(
    service: &mut AppQueries,
    embedded: &mut Embedded,
    object: ObjectId,
    politeness: LivePoliteness,
) -> Outcome {
    let Some(address) = address_of(service.mirror(), object) else {
        embedded.cancel(service);
        return Outcome::Discard;
    };
    let progress = embedded.advance(service, &address);
    embedded_outcome(service.mirror(), &progress, object, politeness, false)
}

// Translates the advance of embedded objects; if they fail, the accessible name remains.
fn embedded_outcome(
    mirror: &Mirror,
    progress: &Progress,
    object: ObjectId,
    politeness: LivePoliteness,
    starting: bool,
) -> Outcome {
    match progress {
        Progress::Pending if starting => Outcome::Next(Step::Embedded(object, politeness)),
        Progress::Pending => Outcome::Pending,
        Progress::Ready(text) => Outcome::Ready(object, politeness, *text),
        Progress::Failed => name_text(mirror, object, politeness),
    }
}

// Starts GetAttributes when the local copy has expired.
fn start_attributes(
    service: &mut AppQueries,
    requests: &mut Requests<'_>,
    object: ObjectId,
    target: Target,
) -> Outcome {
    let Some(address) = address_of(service.mirror(), object) else {
        return Outcome::Discard;
    };
    if !service.has_room_for_notices(address.as_reference().sender) {
        return Outcome::Later(Step::Inspect(object, target));
    }
    if service
        .start_object_attributes(requests.attributes, address.as_reference())
        .is_err()
    {
        return Outcome::Incomplete(Step::Inspect(object, target));
    }
    Outcome::Next(Step::Attributes(object, target))
}
