//! Says the chosen item when the selection changes without moving focus.
//!
//! Also says the new page tab when a tab list of the focused application changes its
//! selection: Firefox keeps the focus on its single address bar across tabs (f23.007).

use crate::LoopError;
use std::time::Instant;

use crate::applications::Service;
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

/// The last choice of a known owner, and the one of an owner that is asked what it is. That one may be
/// nothing that the user wants to hear, so it does not take the place of the other until it answers.
#[derive(Default)]
pub(in super::super) struct SelectionChange {
    choices: [Option<Choice>; 2],
    /// The choices that came so far.
    arrived: u32,
}

impl SelectionChange {
    // Leave the choices that are older than this one.
    fn supersede(&mut self, service: &mut Service, order: u32) {
        for slot in &mut self.choices {
            if let Some(mut old) = slot.take_if(|choice| choice.order < order) {
                old.cancel(service);
            }
        }
    }

    // Leave what this owner had chosen before, also if nobody knew yet what it was.
    fn leave_choice_of(&mut self, service: &mut Service, owner: ReferenceObject<'_>) {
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
        if self.bus.is_empty() {
            return;
        }
        let service = self.live.service();
        let mirror = service.mirror();
        let focus = (self.bus.as_str(), self.path.as_str());
        let ancestors = ancestors_of(mirror, focus);
        let mut sources = [None, None];
        let mut arrived = self.announcement.selection_change.arrived;
        for (event, _) in self.events.told() {
            if event.what != Happening::ChosenItems {
                continue;
            }
            let from = event.source;
            if let Some(scope) = selection_scope(mirror, focus, &ancestors, from) {
                if matches!(scope, SelectionScope::Local) {
                    // the title that waits for the voice is of the choice before
                    self.announcement
                        .unsaid
                        .leave_if(|scope| matches!(scope, Scope::Choice(_)));
                }
                let place = usize::from(matches!(scope, SelectionScope::Asked(_)));
                arrived = arrived.wrapping_add(1);
                sources[place] = Some((from, scope, arrived));
            }
        }
        let selection = &mut self.announcement.selection_change;
        selection.arrived = arrived;
        for (from, _, _) in sources.iter().flatten() {
            selection.leave_choice_of(service, *from);
        }
        for (slot, source) in selection.choices.iter_mut().zip(sources) {
            let Some(source) = source else {
                continue;
            };
            if let Some(mut old) = slot.take() {
                old.cancel(service);
            }
            let focus = ReferenceObject {
                sender: focus.0,
                path: focus.1,
            };
            *slot = Choice::start(service, focus, source);
        }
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

    // Take a choice a step further, and give it back if it is not finished.
    fn advance_choice(&mut self, mut choice: Choice) -> Result<Option<Choice>, LoopError> {
        let focus = (self.bus.as_str(), self.path.as_str());
        let asked_from = choice.focus.as_reference();
        let is_same_focus = (asked_from.sender, asked_from.path) == focus;
        let owner = choice.owner.as_reference();
        let service = self.live.service();
        // The window of the owner may only be known by now.
        let is_elsewhere =
            is_in_another_window(service.mirror(), focus, (owner.sender, owner.path));
        if !is_same_focus || is_elsewhere {
            choice.cancel(service);
            return Ok(None);
        }
        let was_found = choice.is_found();
        let Some(mut choice) = choice
            .ask(service)
            .and_then(|choice| choice.follow_child(service, focus))
        else {
            return Ok(None);
        };
        if choice.is_found() && !was_found {
            let selection = &mut self.announcement.selection_change;
            selection.supersede(service, choice.order);
            self.announcement
                .unsaid
                .leave_if(|scope| matches!(scope, Scope::Choice(_)));
        }
        if let ChoiceStep::Name { request, chromium } = &mut choice.step {
            let mut name = TextFixed::<NAME_BYTES>::new();
            match service.advance_name_related(request, &mut name) {
                Ok(Reply::Pending) => {}
                Ok(Reply::Ready(())) => {
                    if name.as_str().trim().is_empty() {
                        return Ok(choice.start_again());
                    }
                    let chromium = *chromium;
                    self.say_choice(name, chromium)?;
                    return Ok(None);
                }
                _ => return Ok(None),
            }
        }
        Ok(Some(choice))
    }

    // Say the name of a choice. It is not said if the user leaves this focus before there is room.
    fn say_choice(
        &mut self,
        mut name: TextFixed<NAME_BYTES>,
        chromium: bool,
    ) -> Result<(), LoopError> {
        let is_whole = !name.trimmed();
        say_if_cut(&mut name, name_cut(self.language));
        let title = selection_title(name.as_str(), chromium && is_whole);
        let class_kind = self.class_of_choice();
        let application = Scope::of_application(self.bus.as_str());
        let scope = self.focus_current().map_or(application, Scope::Choice);
        self.speak_in(scope, title, class_kind)?;
        Ok(())
    }

    // A suggestion goes after the letter that brought it; any other choice cuts what sounds.
    fn class_of_choice(&mut self) -> ClassAnnouncement {
        let now = self.marker.now_ns();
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
                choice.cancel(self.live.service());
            }
        }
    }
}
