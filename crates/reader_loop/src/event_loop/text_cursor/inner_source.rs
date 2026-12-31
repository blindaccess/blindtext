//! The text inside the focus.
//!
//! A mail keeps the focus in its document while the cursor moves through its paragraphs, and
//! each paragraph sends its own events. Their text is read only once the mirror knows what they
//! are and that they belong to the focus.

use crate::applications::BatchFocus;
use accessible_mirror::{Mirror, navigation_target::web_document, option_flags};
use domain::{
    AccessibleEvent, ObjectAddress, ObjectId, ReferenceObject, Role, State, object_current,
};

use super::super::ReaderLoop;
use application_layer::{
    cursor_moves::Insistence,
    known_objects::{ancestry::ancestor_check, privacy::allows_provider_text},
    queries::{CardQueries, QueryRefusal, StateBatchFocus},
    typed_letters::Author,
};

/// Objects without a card that may write at the same time.
const WRITERS: usize = 4;

/// The paragraph where the cursor is, and the question about what an object is.
pub(in super::super) struct InnerSource {
    place: Option<ObjectAddress>,
    /// The objects without a card that wrote in the focus. Their text waits until they are known.
    writers: [Option<ObjectAddress>; WRITERS],
    card: Box<BatchFocus>,
    /// The object whose card was asked.
    asked: Option<ObjectAddress>,
}

impl InnerSource {
    pub(super) fn new() -> Self {
        Self {
            place: None,
            writers: [None; WRITERS],
            card: Box::new(BatchFocus::default()),
            asked: None,
        }
    }

    // The cursor is in the focus itself.
    pub(super) const fn is_focus(&self) -> bool {
        self.place.is_none()
    }

    pub(super) fn forget(&mut self) {
        self.place = None;
        self.writers = [None; WRITERS];
    }

    // Tell who wrote in the focus. Without room for one more, its change is left out.
    pub(in super::super) fn author(
        &mut self,
        mirror: &Mirror,
        focus: ReferenceObject<'_>,
        object: ReferenceObject<'_>,
    ) -> Option<Author> {
        if object.path == focus.path || known_object(mirror, object).is_some() {
            return Some(Author::Known);
        }
        let writer = ObjectAddress::from_reference(object)?;
        let mut places = self.writers.iter();
        let place = places
            .position(|known| known.as_ref() == Some(&writer))
            .or_else(|| self.writers.iter().position(Option::is_none))?;
        self.writers[place] = Some(writer);
        Some(Author::Unknown(place))
    }
}

// Tell whether the focus is a web text that may write in the objects inside it.
fn writes_inside(mirror: &Mirror, focus: ObjectId) -> bool {
    mirror.accessible_object(focus).is_some_and(|view| {
        view.states.includes(State::Editable)
            && object_current(view.states)
            && !view.obsolete(option_flags::OBSOLETE_ROLE | option_flags::OBSOLETE_STATES)
            && view.role != Role::FieldOfPassword
            && (view.role == Role::DocumentWeb || web_document(mirror, focus).is_some())
    })
}

// Tell whether an event about a text comes from the focus or may come from inside it.
pub(in super::super) fn event_in_focus(
    mirror: &Mirror,
    focus: ReferenceObject<'_>,
    event: &AccessibleEvent<'_>,
) -> bool {
    let object = event.source;
    if object.sender != focus.sender || object.path == focus.path {
        return object.sender == focus.sender;
    }
    let Some(focus) = mirror
        .id_of(focus.sender, focus.path)
        .filter(|focus| writes_inside(mirror, *focus))
    else {
        return false;
    };
    // An object without a card may be a new paragraph.
    known_object(mirror, object).is_none_or(|source| {
        ancestor_check(mirror, focus, source) && allows_provider_text(mirror, object)
    })
}

// The object, if the mirror has its card.
fn known_object(mirror: &Mirror, object: ReferenceObject<'_>) -> Option<ObjectId> {
    mirror
        .id_of(object.sender, object.path)
        .filter(|source| mirror.accessible_object(*source).is_some())
}

impl ReaderLoop {
    // The object whose text the cursor is in.
    pub(in super::super) fn text_source(&self) -> ReferenceObject<'_> {
        let focus = ReferenceObject {
            sender: self.desk.bus.as_str(),
            path: self.desk.path.as_str(),
        };
        let inner = &self.cursor_text.inner;
        inner
            .place
            .as_ref()
            .map_or(focus, ObjectAddress::as_reference)
    }

    // Find out what each unknown writer is, and leave out the changes that cannot be said.
    pub(in super::super) fn settle_writers(&mut self) -> bool {
        for place in 0..WRITERS {
            let Some(writer) = self.cursor_text.inner.writers[place] else {
                continue;
            };
            if !self.card_ready(&writer) {
                return false;
            }
            let allowed = self.is_text_of_focus(writer.as_reference());
            self.cursor_text.inner.writers[place] = None;
            self.writing.confirmed.letters.settle_author(place, allowed);
            self.writing.edits.settle_author(place, allowed);
        }
        true
    }

    // Tell whether an object is known to be the focus, or a text inside it, that can be said.
    pub(in super::super) fn is_text_of_focus(&self, object: ReferenceObject<'_>) -> bool {
        let mirror = self.desk.live.service_ref().mirror();
        mirror
            .id_of(self.desk.bus.as_str(), self.desk.path.as_str())
            .zip(known_object(mirror, object))
            .is_some_and(|(focus, source)| focus == source || ancestor_check(mirror, focus, source))
            && allows_provider_text(mirror, object)
    }

    // Keep the object of the last movement, unless it is the focus.
    pub(super) fn note_text_source(&mut self, source: Option<&ObjectAddress>) {
        if self.cursor_text.inner.place.as_ref() != source {
            self.cancel_text_card();
            self.cursor_text.inner.place = source.copied();
            // The same column of another paragraph has not been read, and the place that waits to be
            // asked again is of the paragraph before.
            self.cursor_text.moves.leave_text();
            self.cursor_text.insistence = Insistence::default();
        }
    }

    // Ask for the card of an unknown paragraph, and tell when its text can be read.
    pub(super) fn text_source_ready(&mut self) -> bool {
        let arrival = &self.cursor_text.arrival;
        // The text of a paragraph goes after all that is said of the way to it.
        if arrival.is_unknown() || (arrival.has_context() && self.there_is_continuation_of_focus())
        {
            return false;
        }
        let Some(source) = self.cursor_text.inner.place else {
            return true;
        };
        self.card_ready(&source)
    }

    // Ask for the card of an object, and tell when there is nothing more to wait for.
    fn card_ready(&mut self, object: &ObjectAddress) -> bool {
        let is_proven = self.is_text_of_focus(object.as_reference());
        let inner = &mut self.cursor_text.inner;
        let service = self.desk.live.service();
        let mut asked = inner.asked.take();
        if let Some(other) = asked.filter(|other| other != object) {
            // One question at a time: the one about another object ends first.
            if waits(&service.advance_batch_focus(&mut inner.card)) {
                inner.asked = Some(other);
                return false;
            }
            asked = None;
        }
        let source = object.as_reference();
        // its card may have come before the ones of the way to the focus
        if known_object(service.mirror(), source).is_some() && (is_proven || asked.is_none()) {
            if asked.is_some() {
                service.cancel_batch_focus(&mut inner.card);
            }
            return true;
        }
        let reply = if asked.is_some() {
            service.advance_batch_focus(&mut inner.card)
        } else {
            service.send_patient_focus(&mut inner.card, source.sender, source.path)
        };
        inner.asked = waits(&reply).then_some(*object);
        inner.asked.is_none()
    }

    // Tell whether the text on its way can still be said: the one of "say all", or the one of the
    // object that a movement asked, although the cursor is already in another one.
    pub(in super::super) fn asked_text_allowed(&self) -> bool {
        if self.cursor_text.say_everything {
            return self.reading_source_allowed();
        }
        let asked = self.cursor_text.asked.as_ref();
        asked.is_some_and(|source| self.is_text_of_focus(source.as_reference()))
    }

    // Drop the question about a paragraph that no longer matters.
    pub(super) fn cancel_text_card(&mut self) {
        let inner = &mut self.cursor_text.inner;
        if inner.asked.take().is_some() {
            self.desk.live.service().cancel_batch_focus(&mut inner.card);
        }
    }
}

// Tell whether a card is still on its way.
const fn waits(reply: &Result<StateBatchFocus, QueryRefusal>) -> bool {
    matches!(reply, Ok(StateBatchFocus::InProgress))
}

#[cfg(test)]
mod test_suite {

    use super::*;
    use accessible_mirror::LimitsMirror;

    const BUS: &str = ":1.7";

    fn object(path: &str) -> ReferenceObject<'_> {
        ReferenceObject { sender: BUS, path }
    }

    // Each unknown object has its own place, and one too many is left out.
    #[test]
    fn each_unknown_writer_has_its_place() {
        let mirror = Mirror::new(LimitsMirror::default()).unwrap();
        let mut inner = InnerSource::new();
        let focus = object("/focus");
        let mut author = |path| inner.author(&mirror, focus, object(path));
        assert_eq!(author("/focus"), Some(Author::Known));
        assert_eq!(author("/a"), Some(Author::Unknown(0)));
        assert_eq!(author("/b"), Some(Author::Unknown(1)));
        assert_eq!(author("/a"), Some(Author::Unknown(0)));
        assert_eq!(author("/c"), Some(Author::Unknown(2)));
        assert_eq!(author("/d"), Some(Author::Unknown(3)));
        assert_eq!(author("/e"), None);
    }

    // What one object is says nothing about the text of another one.
    #[test]
    fn a_writer_settles_only_its_own_changes() {
        let mut authors = [Author::Unknown(0), Author::Unknown(1), Author::Known];
        let stays = authors.each_mut().map(|author| author.settle(1, false));
        assert_eq!(stays, [true, false, true]);
        assert!(authors[0].settle(0, true));
        assert_eq!(authors[0], Author::Known);
    }
}
