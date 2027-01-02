//! Says the chosen item when the selection changes without moving focus.
//!
//! Also says the new page tab when a tab list of the focused application changes its
//! selection: Firefox keeps the focus on its single address bar across tabs (f23.007).

use crate::LoopError;
use std::time::Instant;

use crate::applications::AppQueries;
use accessible_mirror::Mirror;
use domain::{ClassAnnouncement, Happening, ReferenceObject, TextFixed, say_if_cut};

use super::super::ReaderLoop;
use application_layer::{
    chosen_item::{
        SelectionScope, ancestors_of, is_in_another_window, selection_scope, selection_title,
    },
    queries::{EventBatch, NameQueries, Reply},
    waiting_speech::Scope,
};
use messages::screen_reader::name_cut;

mod choice;
use choice::{Choice, ChoiceStep};

const REFERENCE_BYTES: usize = 256;
const NAME_BYTES: usize = 256;

/// The choices that are followed at the same time.
const MOST_CHOICES: usize = 5;

/// The last choice of a known owner, and the ones of the owners that are asked what they are. Those may
/// be nothing that the user wants to hear, so none takes the place of another until it answers.
#[derive(Default)]
pub(in super::super) struct SelectionChange {
    choices: [Option<Choice>; MOST_CHOICES],
    /// The choices that came so far.
    arrived: u32,
}

/// An owner whose choice changed, whether it has to be asked what it is, and when it came.
type Source<'a> = (ReferenceObject<'a>, SelectionScope, u32);

// Where to put the choice of an owner that has to be asked: in the place of its own one, in a free place
// or in the one of the oldest. The first place is of the owner that is already known.
fn place_of_asked<T>(
    places: &[Option<T>; MOST_CHOICES],
    is_same: impl Fn(&T) -> bool,
    order: impl Fn(&T) -> u32,
) -> usize {
    let asked = || places.iter().enumerate().skip(1);
    let own = asked().find(|(_, place)| place.as_ref().is_some_and(&is_same));
    own.or_else(|| asked().min_by_key(|(_, place)| place.as_ref().map(&order)))
        .map_or(0, |(place, _)| place)
}

// The last choice of each owner that the focus may have to do with. The one of a known owner goes first.
fn chosen_sources<'a>(
    mirror: &Mirror,
    focus: ReferenceObject<'_>,
    owners: impl Iterator<Item = ReferenceObject<'a>>,
    arrived: &mut u32,
) -> [Option<Source<'a>>; MOST_CHOICES] {
    let focus = (focus.sender, focus.path);
    let ancestors = ancestors_of(mirror, focus);
    let mut sources = [None; MOST_CHOICES];
    for owner in owners {
        let Some(scope) = selection_scope(mirror, focus, &ancestors, owner) else {
            continue;
        };
        let place = if matches!(scope, SelectionScope::Asked(_)) {
            let is_same = |(other, ..): &Source<'_>| *other == owner;
            place_of_asked(&sources, is_same, |(_, _, order)| *order)
        } else {
            0
        };
        *arrived = arrived.wrapping_add(1);
        sources[place] = Some((owner, scope, *arrived));
    }
    sources
}

impl SelectionChange {
    // Ask for the choices that came, in the place of the ones that their owners had before.
    fn follow(
        &mut self,
        service: &mut AppQueries,
        focus: ReferenceObject<'_>,
        mut sources: [Option<Source<'_>>; MOST_CHOICES],
    ) {
        for (from, _, _) in sources.iter().flatten() {
            self.leave_choice_of(service, *from);
        }
        sources.sort_unstable_by_key(|source| source.map(|(_, _, order)| order));
        for source in sources.into_iter().flatten() {
            let place = if matches!(source.1, SelectionScope::Asked(_)) {
                place_of_asked(&self.choices, |_| false, |choice| choice.order)
            } else {
                0
            };
            let slot = &mut self.choices[place];
            if let Some(mut old) = slot.take() {
                old.cancel(service);
            }
            *slot = Choice::start(service, focus, source);
        }
    }

    // Leave the choices that are older than this one.
    fn supersede(&mut self, service: &mut AppQueries, order: u32) {
        for slot in &mut self.choices {
            if let Some(mut old) = slot.take_if(|choice| choice.order < order) {
                old.cancel(service);
            }
        }
    }

    // Leave what this owner had chosen before, also if nobody knew yet what it was.
    fn leave_choice_of(&mut self, service: &mut AppQueries, owner: ReferenceObject<'_>) {
        for slot in &mut self.choices {
            if let Some(mut old) = slot.take_if(|choice| choice.owner.as_reference() == owner) {
                old.cancel(service);
            }
        }
    }

    // When the reader has to wake up to ask again.
    pub(in super::super) fn deadline(&self) -> Option<Instant> {
        let choices = self.choices.iter().flatten();
        choices.filter_map(|choice| choice.ask_at).min()
    }
}

impl ReaderLoop {
    /// Requests the chosen child of the focus or of an ancestor if the batch brings a selection
    /// change.
    pub(super) fn start_selection_change(&mut self) {
        if self.desk.bus.is_empty() {
            return;
        }
        let service = self.desk.live.service();
        let focus = ReferenceObject {
            sender: self.desk.bus.as_str(),
            path: self.desk.path.as_str(),
        };
        let chosen = self.events.told();
        let chosen = chosen.filter(|(event, _)| event.what == Happening::ChosenItems);
        let owners = chosen.map(|(event, _)| event.source);
        let selection = &mut self.announcement.selection_change;
        let sources = chosen_sources(service.mirror(), focus, owners, &mut selection.arrived);
        if sources[0].is_some() {
            // the title that waits for the voice is of the choice before
            self.announcement
                .unsaid
                .leave_if(|scope| matches!(scope, Scope::Choice(_)));
        }
        selection.follow(service, focus, sources);
    }

    /// Goes from the chosen child to its name and says it, unless focus is already on it.
    pub(super) fn advance_selection_change(&mut self) -> Result<(), LoopError> {
        for index in 0..self.announcement.selection_change.choices.len() {
            if let Some(choice) = self.announcement.selection_change.choices[index].take() {
                let choice = self.advance_choice(choice)?;
                self.announcement.selection_change.choices[index] = choice;
            }
        }
        Ok(())
    }

    // Tell whether the user is not any more where the choice was made.
    fn is_choice_left(&self, choice: &Choice) -> bool {
        let focus = (self.desk.bus.as_str(), self.desk.path.as_str());
        let (asked_from, owner) = (choice.focus.as_reference(), choice.owner.as_reference());
        let mirror = self.desk.live.service_ref().mirror();
        // the window of the owner may only be known by now
        (asked_from.sender, asked_from.path) != focus
            || self.window_of_focus_disabled()
            || is_in_another_window(mirror, focus, (owner.sender, owner.path))
    }

    // The chosen object is known, so the choices before it do not matter.
    fn leave_older_choices(&mut self, order: u32) {
        let selection = &mut self.announcement.selection_change;
        selection.supersede(self.desk.live.service(), order);
        self.announcement
            .unsaid
            .leave_if(|scope| matches!(scope, Scope::Choice(_)));
    }

    // Take a choice a step further, and give it back if it is not finished.
    fn advance_choice(&mut self, mut choice: Choice) -> Result<Option<Choice>, LoopError> {
        let focus = (self.desk.bus.as_str(), self.desk.path.as_str());
        let is_left = self.is_choice_left(&choice);
        let service = self.desk.live.service();
        if is_left {
            choice.cancel(service);
            return Ok(None);
        }
        let was_found = choice.is_found();
        let Some(choice) = choice
            .ask(service)
            .and_then(|choice| choice.follow_child(service, focus))
        else {
            return Ok(None);
        };
        if choice.is_found() && !was_found {
            self.leave_older_choices(choice.order);
        }
        self.collect_choice_name(choice)
    }

    // Read the name of the chosen object and say it, and give the choice back if it is not finished.
    fn collect_choice_name(&mut self, mut choice: Choice) -> Result<Option<Choice>, LoopError> {
        let ChoiceStep::Name { request, chromium } = &mut choice.step else {
            return Ok(Some(choice));
        };
        let mut name = TextFixed::<NAME_BYTES>::new();
        match self
            .desk
            .live
            .service()
            .advance_name_related(request, &mut name)
        {
            Ok(Reply::Pending) => Ok(Some(choice)),
            Ok(Reply::Ready(())) if name.as_str().trim().is_empty() => Ok(choice.start_again()),
            Ok(Reply::Ready(())) => {
                let chromium = *chromium;
                self.say_choice(name, chromium)?;
                Ok(None)
            }
            // the role came, and there was no room to ask for the name
            Err(refusal) if refusal.lacks_room() => Ok(Some(choice.ask_owner_later())),
            _ => Ok(None),
        }
    }

    // Say the name of a choice. It is not said if the user leaves this focus before there is room.
    fn say_choice(
        &mut self,
        mut name: TextFixed<NAME_BYTES>,
        chromium: bool,
    ) -> Result<(), LoopError> {
        let is_whole = !name.trimmed();
        say_if_cut(&mut name, name_cut(self.desk.language));
        let title = selection_title(name.as_str(), chromium && is_whole);
        let class_kind = self.class_of_choice();
        let application = Scope::of_application(self.desk.bus.as_str());
        let scope = self.focus_current().map_or(application, Scope::Choice);
        self.speak_in(scope, title, class_kind)?;
        Ok(())
    }

    // A suggestion goes after the letter that brought it; any other choice cuts what sounds.
    fn class_of_choice(&mut self) -> ClassAnnouncement {
        let now = self.desk.marker.now_ns();
        if self.follows_last_answer(now) {
            return ClassAnnouncement::ContinuationFocus;
        }
        ClassAnnouncement::Focus
    }

    /// Discards the request from the previous connection.
    pub(super) fn discard_selection_change(&mut self) {
        let selection = &mut self.announcement.selection_change;
        for slot in &mut selection.choices {
            if let Some(mut choice) = slot.take() {
                choice.cancel(self.desk.live.service());
            }
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // The suggestions of a browser may turn out to be nothing, so its tabs are asked too.
    #[test]
    fn an_unknown_owner_does_not_take_the_place_of_another() {
        let mut places: [Option<(&str, u32)>; MOST_CHOICES] = [None; MOST_CHOICES];
        let mut put = |owner, order| {
            let is_same = |(other, _): &(&str, u32)| *other == owner;
            let place = place_of_asked(&places, is_same, |(_, order)| *order);
            places[place] = Some((owner, order));
            place
        };
        assert_eq!(put("tabs", 1), 1);
        assert_eq!(put("suggestions", 2), 2);
        assert_eq!(put("tabs", 3), 1);
        assert_eq!((put("three", 4), put("four", 5)), (3, 4));
        // without a free place the oldest leaves its own
        assert_eq!(put("five", 6), 2);
    }
}
