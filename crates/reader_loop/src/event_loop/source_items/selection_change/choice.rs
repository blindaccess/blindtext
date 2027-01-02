//! The way from a changed selection to the name of the chosen object, one question at a time.
//!
//! No other event brings the name, so a question that has no room among those in flight is asked
//! again. So is one that comes too early: Firefox tells that the choice changed some milliseconds
//! before it creates the new tab.

use std::time::{Duration, Instant};

use crate::applications::AppQueries;
use crate::applications::RequestNameRelated;
use crate::applications::RequestSelectedChild;
use domain::{ObjectAddress, ReferenceObject, TextFixed};

use super::REFERENCE_BYTES;
use application_layer::{
    chosen_item::{SelectionScope, is_chromium},
    queries::{ChosenChildQueries, NameQueries, QueryRefusal, Search},
};

/// The wait for a question that does not fit among those in flight.
const PAUSE_WITHOUT_ROOM: Duration = Duration::from_millis(20);
/// The wait before asking again an owner that has nothing chosen yet, doubled each time.
const FIRST_RETRY: Duration = Duration::from_millis(15);
const MAXIMUM_RETRIES: u8 = 5;

pub(super) enum ChoiceStep {
    /// The owner has to be asked.
    Owner,
    Child(Box<RequestSelectedChild>),
    /// The chosen object is known, and its name has to be asked.
    Chosen(TextFixed<REFERENCE_BYTES>),
    Name {
        request: RequestNameRelated,
        chromium: bool,
    },
}

pub(super) struct Choice {
    pub(super) step: ChoiceStep,
    /// The focus when the choice changed, which the user may leave before its name comes.
    pub(super) focus: ObjectAddress,
    /// The object that has the choice.
    pub(super) owner: ObjectAddress,
    pub(super) order: u32,
    scope: SelectionScope,
    /// When to ask again.
    pub(super) ask_at: Option<Instant>,
    /// Times that the owner had nothing to say.
    retries: u8,
}

impl Choice {
    // Follow a new choice, unless its owner cannot be asked.
    pub(super) fn start(
        service: &mut AppQueries,
        focus: ReferenceObject<'_>,
        (owner, scope, order): (ReferenceObject<'_>, SelectionScope, u32),
    ) -> Option<Self> {
        let choice = Self {
            step: ChoiceStep::Owner,
            focus: ObjectAddress::from_reference(focus)?,
            owner: ObjectAddress::from_reference(owner)?,
            order,
            scope,
            ask_at: None,
            retries: 0,
        };
        choice.ask(service)
    }

    // Tell whether the chosen object is already known.
    pub(super) const fn is_found(&self) -> bool {
        matches!(self.step, ChoiceStep::Chosen(_) | ChoiceStep::Name { .. })
    }

    // Send the question that waits, when it is time. A choice that is refused ends here.
    pub(super) fn ask(mut self, service: &mut AppQueries) -> Option<Self> {
        if self.ask_at.is_some_and(|when| Instant::now() < when) {
            return Some(self);
        }
        let owner = self.owner.as_reference();
        let sent = match &self.step {
            ChoiceStep::Owner => ask_owner(service, owner, self.scope),
            ChoiceStep::Chosen(path) => ask_name(service, owner.sender, path.as_str()),
            ChoiceStep::Child(_) | ChoiceStep::Name { .. } => return Some(self),
        };
        match sent {
            Ok(step) => {
                self.step = step;
                self.ask_at = None;
                Some(self)
            }
            Err(error) => self.wait_for_room(&error),
        }
    }

    // Go from the chosen child to its name, unless it already has the focus.
    pub(super) fn follow_child(
        mut self,
        service: &mut AppQueries,
        focus: (&str, &str),
    ) -> Option<Self> {
        let ChoiceStep::Child(request) = &mut self.step else {
            return Some(self);
        };
        let bus = self.owner.as_reference().sender;
        let mut path = TextFixed::new();
        match service.advance_selected_child(request, bus, &mut path) {
            Ok(Search::Pending) => Some(self),
            Ok(Search::Found) if (bus, path.as_str()) != focus => {
                self.step = ChoiceStep::Chosen(path);
                self.ask(service)
            }
            Ok(Search::Nothing) => self.start_again(),
            Ok(_) => None,
            Err(error) => {
                self.step = ChoiceStep::Owner;
                self.wait_for_room(&error)
            }
        }
    }

    // Keep the question for later if it only had no room.
    fn wait_for_room(mut self, error: &QueryRefusal) -> Option<Self> {
        self.ask_at = Some(Instant::now() + PAUSE_WITHOUT_ROOM);
        error.lacks_room().then_some(self)
    }

    // Go back to the owner once there is room.
    pub(super) fn ask_owner_later(mut self) -> Self {
        self.step = ChoiceStep::Owner;
        self.ask_at = Some(Instant::now() + PAUSE_WITHOUT_ROOM);
        self
    }

    // Ask the owner again a bit later, some times.
    pub(super) fn start_again(mut self) -> Option<Self> {
        self.step = ChoiceStep::Owner;
        self.ask_at = Some(Instant::now() + FIRST_RETRY * (1 << self.retries));
        self.retries += 1;
        (self.retries <= MAXIMUM_RETRIES).then_some(self)
    }

    // Withdraw the question that is on its way.
    pub(super) fn cancel(&mut self, service: &mut AppQueries) {
        match &mut self.step {
            ChoiceStep::Child(request) => service.cancel_selected_child(request),
            ChoiceStep::Name { request, .. } => service.cancel_name_related(request),
            ChoiceStep::Owner | ChoiceStep::Chosen(_) => {}
        }
    }
}

// Ask for the object that an owner has chosen, or first what the owner is.
fn ask_owner(
    service: &mut AppQueries,
    owner: ReferenceObject<'_>,
    scope: SelectionScope,
) -> Result<ChoiceStep, QueryRefusal> {
    let mut request = Box::new(RequestSelectedChild::default());
    match scope {
        SelectionScope::Asked(roles) => {
            service.start_browser_selection(&mut request, owner, roles)?;
        }
        SelectionScope::Local => service.start_selected_child(&mut request, owner, 0)?,
    }
    Ok(ChoiceStep::Child(request))
}

fn ask_name(service: &mut AppQueries, bus: &str, path: &str) -> Result<ChoiceStep, QueryRefusal> {
    let mut request = RequestNameRelated::default();
    service.start_name_related(&mut request, bus, path)?;
    Ok(ChoiceStep::Name {
        request,
        chromium: is_chromium(service.mirror(), bus),
    })
}
