//! The link that an application marks inside the text that has the focus, until its name is said.

use std::time::{Duration, Instant};

use accessible_mirror::Mirror;
use domain::{AccessibleEvent, Happening, MAXIMUM_ANCESTORS, ObjectId, object_current};

use crate::queries::{IndexLink, QueryRefusal};

/// The wait for a question that does not fit among those in flight.
const PAUSE_WITHOUT_ROOM: Duration = Duration::from_millis(20);
/// Times that an application without an answer is asked again. After them the link has no name.
const MAXIMUM_LATE: u8 = 2;

/// The place of a link, and the focus that holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkPlace {
    pub focus: ObjectId,
    pub hypertext: ObjectId,
    pub index: IndexLink,
}

/// How far the question about a link has gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Asked,
    Answered,
    /// The question had no room, and it is asked again at this time.
    Waiting(Instant),
}

/// What to do now about the marked link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkTurn {
    Nothing,
    Ask(LinkPlace),
    Collect(LinkPlace),
    Say(LinkPlace),
}

/// The marked link that has not been said, and the last one that was.
#[derive(Debug, Default)]
pub struct ChosenLink {
    current: Option<(LinkPlace, Stage)>,
    /// Times that the application did not answer in time about the same notice.
    late: u8,
    /// What was said last, with the mark of the link that was there.
    said: Option<(LinkPlace, u64)>,
}

impl ChosenLink {
    /// The place of the link that has not been said.
    #[must_use]
    pub fn place(&self) -> Option<LinkPlace> {
        self.current.map(|(place, _)| place)
    }

    /// When the question that had no room is asked again.
    #[must_use]
    pub const fn deadline(&self) -> Option<Instant> {
        match self.current {
            Some((_, Stage::Waiting(when))) => Some(when),
            _ => None,
        }
    }

    /// What to do now.
    #[must_use]
    pub fn turn(&self, now: Instant) -> LinkTurn {
        match self.current {
            Some((place, Stage::Waiting(when))) if when <= now => LinkTurn::Ask(place),
            None | Some((_, Stage::Waiting(_))) => LinkTurn::Nothing,
            Some((place, Stage::Asked)) => LinkTurn::Collect(place),
            Some((place, Stage::Answered)) => LinkTurn::Say(place),
        }
    }

    /// The application marked a link. The same place may have another one by now.
    pub const fn note_event(&mut self) {
        self.late = 0;
    }

    /// The question about a place was sent, or it was refused. The one of before is already lost, so one
    /// without room waits.
    pub fn note_question(
        &mut self,
        place: LinkPlace,
        refusal: Option<&QueryRefusal>,
        now: Instant,
    ) {
        let stage = match refusal {
            None => Some(Stage::Asked),
            Some(refusal) => refusal
                .lacks_room()
                .then_some(Stage::Waiting(now + PAUSE_WITHOUT_ROOM)),
        };
        self.current = stage.map(|stage| (place, stage));
    }

    /// The name of the link came.
    pub const fn note_answer(&mut self, place: LinkPlace) {
        self.current = Some((place, Stage::Answered));
    }

    /// The question did not bring the link, and no other event would. Without a refusal the application only
    /// was late, unless its answer is final.
    pub fn note_failure(
        &mut self,
        place: LinkPlace,
        (refusal, is_final): (Option<&QueryRefusal>, bool),
        now: Instant,
    ) {
        if refusal.is_some() {
            self.note_question(place, refusal, now);
        } else if is_final {
            self.current = None;
        } else if self.late < MAXIMUM_LATE {
            self.late += 1;
            self.current = Some((place, Stage::Waiting(now)));
        } else {
            self.current = Some((place, Stage::Answered));
        }
    }

    /// Tells whether this link was the last one that was said.
    #[must_use]
    pub fn was_said(&self, place: LinkPlace, mark: u64) -> bool {
        self.said == Some((place, mark))
    }

    /// Ends the notice, with the link that was said if there was something to say.
    pub fn finish(&mut self, said: Option<(LinkPlace, u64)>) {
        self.current = None;
        self.said = said.or(self.said);
    }

    /// Tells whether the last link that was said is of another focus.
    #[must_use]
    pub fn is_of_another(&self, focus: Option<ObjectId>) -> bool {
        self.said
            .is_some_and(|(place, _)| Some(place.focus) != focus)
    }
}

/// Tells whether a text is around the focus, and still in the page.
#[must_use]
pub fn contains_focus(mirror: &Mirror, hypertext: ObjectId, focus: ObjectId) -> bool {
    std::iter::successors(Some(focus), |id| {
        mirror.accessible_object(*id)?.as_domain().parent_node
    })
    .take(MAXIMUM_ANCESTORS)
    .any(|id| id == hypertext)
        && mirror
            .accessible_object(hypertext)
            .is_some_and(|view| !view.defunct() && object_current(view.states))
}

/// The place that an event marks, if it is around the focus.
#[must_use]
pub fn marked_link(
    mirror: &Mirror,
    focus: ObjectId,
    event: &AccessibleEvent<'_>,
) -> Option<LinkPlace> {
    let Happening::Link(index) = event.what else {
        return None;
    };
    let index = IndexLink::new(index)?;
    let hypertext = mirror.id_of(event.source.sender, event.source.path)?;
    contains_focus(mirror, hypertext, focus).then_some(LinkPlace {
        focus,
        hypertext,
        index,
    })
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn place() -> LinkPlace {
        let object = ObjectId::new(1).unwrap();
        LinkPlace {
            focus: object,
            hypertext: object,
            index: IndexLink::new(2).unwrap(),
        }
    }

    // The second notice of a link cancels the question of the first one, so it cannot be lost too.
    #[test]
    fn a_link_without_room_is_asked_again() {
        let now = Instant::now();
        let mut link = ChosenLink::default();
        assert_eq!(link.turn(now), LinkTurn::Nothing);
        link.note_question(place(), Some(&QueryRefusal::NoRoom), now);
        let again = link.deadline().unwrap();
        assert_eq!(again, now + PAUSE_WITHOUT_ROOM);
        assert_eq!(link.turn(now), LinkTurn::Nothing);
        assert_eq!(link.turn(again), LinkTurn::Ask(place()));
        link.note_question(place(), None, now);
        assert_eq!(link.turn(now), LinkTurn::Collect(place()));
        assert_eq!(link.deadline(), None);
        link.note_question(place(), Some(&QueryRefusal::Omitted), now);
        assert_eq!(link.place(), None);
    }

    // An answer that does not come is asked again, and in the end the link is said without it.
    #[test]
    fn a_late_application_is_not_asked_for_ever() {
        let now = Instant::now();
        let mut link = ChosenLink::default();
        for _ in 0..MAXIMUM_LATE {
            link.note_failure(place(), (None, false), now);
            assert_eq!(link.turn(now), LinkTurn::Ask(place()));
        }
        link.note_failure(place(), (None, false), now);
        assert_eq!(link.turn(now), LinkTurn::Say(place()));
        // another event starts the count again, and a question without room does not count
        link.note_event();
        link.note_failure(place(), (Some(&QueryRefusal::NoRoom), false), now);
        assert!(link.deadline().is_some());
        link.note_failure(place(), (None, false), now);
        assert_eq!(link.turn(now), LinkTurn::Ask(place()));
        link.note_failure(place(), (None, true), now);
        assert_eq!(link.place(), None);
    }

    // The same link is not said twice, and another one in its place is.
    #[test]
    fn a_link_is_said_once() {
        let mut link = ChosenLink::default();
        link.note_answer(place());
        link.finish(Some((place(), 7)));
        assert_eq!(link.place(), None);
        assert!(link.was_said(place(), 7) && !link.was_said(place(), 8));
        link.finish(None);
        assert!(link.was_said(place(), 7));
        assert!(!link.is_of_another(ObjectId::new(1)) && link.is_of_another(None));
    }
}
