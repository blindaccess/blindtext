//! The text inside the focus.
//!
//! A mail keeps the focus in its document while the cursor moves through its paragraphs, and
//! each paragraph sends its own events. Their text is read only once the mirror knows what they
//! are and that they belong to the focus.

use domain::{ObjectId, Role, State, object_current};
use infrastructure_atspi::input_event::{AtspiEvent, ReferenceObject};
use infrastructure_atspi::mirror::{Mirror, table::option_flags};
use infrastructure_atspi::navigation_target::web_document;
use infrastructure_atspi::service::{BatchFocus, ErrorService, StateBatchFocus};

use super::super::ReaderLoop;
use super::super::descendant::ancestor_check;
use super::super::relations::Destination;
use super::super::reverberation::allows_provider_text;

/// Objects without a card that may write at the same time.
const WRITERS: usize = 4;

/// Who wrote a change of the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Author {
    Known,
    /// An object without a card, by its place among those that wrote.
    Unknown(usize),
}

impl Author {
    // Once a writer is known, tell whether this change stays.
    pub(in super::super) fn settle(&mut self, writer: usize, allowed: bool) -> bool {
        if *self != Self::Unknown(writer) {
            return true;
        }
        *self = Self::Known;
        allowed
    }
}

/// The paragraph where the cursor is, and the question about what an object is.
pub(in super::super) struct InnerSource {
    place: Option<Destination>,
    /// The objects without a card that wrote in the focus. Their text waits until they are known.
    writers: [Option<Destination>; WRITERS],
    card: Box<BatchFocus>,
    /// The object whose card was asked.
    asked: Option<Destination>,
}

impl InnerSource {
    pub(super) fn new_item() -> Self {
        Self {
            place: None,
            writers: [None; WRITERS],
            card: Box::new(BatchFocus::new_item()),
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
        if object.file_path == focus.file_path || known_object(mirror, object).is_some() {
            return Some(Author::Known);
        }
        let writer = Destination::desde(object)?;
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
    event: &AtspiEvent<'_>,
) -> bool {
    let object = event.accessible_object;
    if object.sender != focus.sender || object.file_path == focus.file_path {
        return object.sender == focus.sender;
    }
    let Some(focus) = mirror
        .id_de(focus.sender, focus.file_path)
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
        .id_de(object.sender, object.file_path)
        .filter(|source| mirror.accessible_object(*source).is_some())
}

impl ReaderLoop {
    // The object whose text the cursor is in.
    pub(in super::super) fn text_source(&self) -> ReferenceObject<'_> {
        let focus = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        let inner = &self.spoken_text.inner;
        inner.place.as_ref().map_or(focus, Destination::reference)
    }

    // Find out what each unknown writer is, and leave out the changes that cannot be said.
    pub(in super::super) fn settle_writers(&mut self) -> bool {
        for place in 0..WRITERS {
            let Some(writer) = self.spoken_text.inner.writers[place] else {
                continue;
            };
            if !self.card_ready(&writer) {
                return false;
            }
            let allowed = self.is_text_of_focus(writer.reference());
            self.spoken_text.inner.writers[place] = None;
            self.confirmed_echo.settle_author(place, allowed);
            self.revision_edit.settle_author(place, allowed);
        }
        true
    }

    // Tell whether an object is known to be the focus, or a text inside it, that can be said.
    pub(in super::super) fn is_text_of_focus(&self, object: ReferenceObject<'_>) -> bool {
        let mirror = self.live.service_ref().mirror();
        mirror
            .id_de(self.bus.as_str(), self.file_path.as_str())
            .zip(known_object(mirror, object))
            .is_some_and(|(focus, source)| focus == source || ancestor_check(mirror, focus, source))
            && allows_provider_text(mirror, object)
    }

    // Keep the object of the last movement, unless it is the focus.
    pub(super) fn note_text_source(&mut self, source: Option<&Destination>) {
        if self.spoken_text.inner.place.as_ref() != source {
            self.cancel_text_card();
            self.spoken_text.inner.place = source.copied();
            // The same column of another paragraph has not been read.
            self.spoken_text.navigation.forget_offset();
        }
    }

    // Ask for the card of an unknown paragraph, and tell when its text can be read.
    pub(super) fn text_source_ready(&mut self) -> bool {
        let paragraph = &self.spoken_text.next_paragraph;
        // The text of a paragraph goes after all that is said of the way to it.
        if paragraph.is_unknown()
            || (paragraph.has_context() && self.there_is_continuation_of_focus())
        {
            return false;
        }
        let Some(source) = self.spoken_text.inner.place else {
            return true;
        };
        self.card_ready(&source)
    }

    // Ask for the card of an object, and tell when there is nothing more to wait for.
    fn card_ready(&mut self, object: &Destination) -> bool {
        let is_proven = self.is_text_of_focus(object.reference());
        let inner = &mut self.spoken_text.inner;
        let service = self.live.service();
        let mut asked = inner.asked.take();
        if let Some(other) = asked.filter(|other| other != object) {
            // One question at a time: the one about another object ends first.
            if waits(&service.advance_batch_focus(&mut inner.card)) {
                inner.asked = Some(other);
                return false;
            }
            asked = None;
        }
        let source = object.reference();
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
            service.send_patient_focus(&mut inner.card, source.sender, source.file_path)
        };
        inner.asked = waits(&reply).then_some(*object);
        inner.asked.is_none()
    }

    // Tell whether the text on its way can still be said: the one of "say all", or the one of the
    // object that a movement asked, although the cursor is already in another one.
    pub(super) fn asked_text_allowed(&self) -> bool {
        if self.spoken_text.say_everything {
            return self.reading_source_allowed();
        }
        let asked = self.spoken_text.asked.as_ref();
        asked.is_some_and(|source| self.is_text_of_focus(source.reference()))
    }

    // Drop the question about a paragraph that no longer matters.
    pub(super) fn cancel_text_card(&mut self) {
        let inner = &mut self.spoken_text.inner;
        if inner.asked.take().is_some() {
            self.live.service().cancel_batch_focus(&mut inner.card);
        }
    }
}

// Tell whether a card is still on its way.
const fn waits(reply: &Result<StateBatchFocus, ErrorService>) -> bool {
    matches!(reply, Ok(StateBatchFocus::InProgress))
}

#[cfg(test)]
mod test_suite {
    use infrastructure_atspi::mirror::LimitsMirror;

    use super::*;

    const BUS: &str = ":1.7";

    fn object(file_path: &str) -> ReferenceObject<'_> {
        ReferenceObject {
            sender: BUS,
            file_path,
        }
    }

    // Each unknown object has its own place, and one too many is left out.
    #[test]
    fn each_unknown_writer_has_its_place() {
        let mirror = Mirror::new_item(LimitsMirror::default()).unwrap();
        let mut inner = InnerSource::new_item();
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
