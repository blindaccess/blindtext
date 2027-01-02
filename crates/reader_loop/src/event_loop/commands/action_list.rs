//! Allows exploring and running the actions of the focused object.

use std::fmt::Write as _;

use crate::applications::AppQueries;
use crate::applications::RequestActions;
use application_layer::queries::{ActionQueries, AvailableAction, ObjectActions, Reply};
use domain::{ObjectAddress, ReaderCommand, ReferenceObject, TextFixed};
use messages::action_list::{
    ActionNotice, write_action_notice, write_actions, write_selected_action,
};
use messages::command_notice::CommandNotice;
use messages::screen_reader::text_cut;

use super::super::desk::{Answer, Desk};

#[derive(Clone, Copy)]
enum RequestStage {
    Idle,
    Listing(u32),
    /// The object is asked again right before its chosen action is performed.
    Checking(u32),
    Executing(u32),
}

struct ActionFocus {
    destination: ObjectAddress,
    generation: u32,
}

/// Keeps the queried actions and the focus that offers them.
pub(in super::super) struct ActionsRequest {
    request: RequestActions,
    list: ObjectActions,
    /// What the object offers right before an action is performed.
    fresh: ObjectActions,
    selected: usize,
    focus: Option<ActionFocus>,
    stage: RequestStage,
    /// Another key came after the one that performs the action, and has its own answer.
    is_superseded: bool,
}

impl ActionsRequest {
    // Reserves the buffers once per reader.
    pub(in super::super) fn new() -> Self {
        Self {
            request: RequestActions::default(),
            list: ObjectActions::new(),
            fresh: ObjectActions::new(),
            selected: 0,
            focus: None,
            stage: RequestStage::Idle,
            is_superseded: false,
        }
    }

    // Leave a list that has not come without an answer. An action that has begun goes on.
    pub(super) fn note_key(&mut self, service: &mut AppQueries) {
        self.is_superseded = true;
        if matches!(self.stage, RequestStage::Listing(_)) {
            self.forget(service);
        }
    }

    // Forgets the list and its request.
    fn forget(&mut self, service: &mut AppQueries) {
        if self.focus.take().is_some() {
            service.cancel_actions(&mut self.request);
            self.stage = RequestStage::Idle;
            self.list.clear();
        }
    }

    // Keeps the list only for the same object and the same focus instance.
    fn belongs_to(&self, source: ReferenceObject<'_>, generation: u32) -> bool {
        self.focus.as_ref().is_some_and(|focus| {
            focus.generation == generation && focus.destination.as_reference() == source
        })
    }

    // Give the chosen action if the object still offers it, or take the list that it offers now.
    fn confirm_selection(&mut self) -> Option<AvailableAction> {
        let chosen = self.list.entries().get(self.selected).copied();
        let confirmed = chosen.filter(|action| self.fresh.entries().contains(action));
        if confirmed.is_none() {
            std::mem::swap(&mut self.list, &mut self.fresh);
            self.selected = 0;
        }
        confirmed
    }

    // Moves the selection in the available list, wrapping around the ends.
    fn move_selection(&mut self, forward: bool) {
        let count = self.list.entries().len();
        if count != 0 {
            self.selected = if forward {
                (self.selected + 1) % count
            } else {
                (self.selected + count - 1) % count
            };
        }
    }
}

impl ActionsRequest {
    /// Opens, explores or runs the action list.
    pub(super) fn execute(
        &mut self,
        desk: &mut Desk,
        generation: u32,
        command: ReaderCommand,
    ) -> Answer {
        match command {
            ReaderCommand::ShowTheListOfActionsOfObject => self.say_actions(desk, generation),
            ReaderCommand::SelectPreviousObjectAction => {
                self.select_action(desk, generation, false)
            }
            ReaderCommand::SelectNextObjectAction => self.select_action(desk, generation, true),
            ReaderCommand::ExecuteSelectedObjectAction => {
                self.perform_selected_action(desk, generation)
            }
            _ => Answer::Nothing,
        }
    }

    /// Opens the list for the current focus and selects the first action.
    fn say_actions(&mut self, desk: &mut Desk, generation: u32) -> Answer {
        let cause = desk.new_cause();
        if !matches!(self.stage, RequestStage::Idle) {
            return action_notice(desk, cause, ActionNotice::Busy);
        }
        self.selected = 0;
        self.list.clear();
        let source = ReferenceObject {
            sender: desk.bus.as_str(),
            path: desk.path.as_str(),
        };
        self.focus = ObjectAddress::from_reference(source).map(|destination| ActionFocus {
            destination,
            generation,
        });
        if desk
            .live
            .service()
            .start_actions(&mut self.request, source)
            .is_ok()
        {
            self.stage = RequestStage::Listing(cause);
            return Answer::Nothing;
        }
        self.refuse_action_list(desk)
    }

    // A list that did not come is not an empty one.
    fn refuse_action_list(&mut self, desk: &mut Desk) -> Answer {
        self.discard_actions(desk);
        desk.notice(CommandNotice::Unavailable)
    }

    /// Announces the chosen action by its name and position.
    fn select_action(&mut self, desk: &mut Desk, generation: u32, forward: bool) -> Answer {
        let cause = desk.new_cause();
        if !self.actions_belong_to_focus(desk, generation) {
            return action_notice(desk, cause, ActionNotice::OpenList);
        }
        if !matches!(self.stage, RequestStage::Idle) {
            return action_notice(desk, cause, ActionNotice::Busy);
        }
        self.move_selection(forward);
        let entries = self.list.entries();
        let Some(action) = entries.get(self.selected) else {
            return self.say_action_list(desk, cause);
        };
        desk.phrase.clear();
        let _ = write_selected_action(
            &mut desk.phrase,
            action.name(),
            self.selected + 1,
            entries.len(),
            desk.language,
        );
        if action.is_cut() {
            let _ = write!(desk.phrase, ". {}", text_cut(desk.language));
        }
        Answer::Phrase(cause)
    }

    /// Runs the selection only if it is still on the focus it was queried for.
    fn perform_selected_action(&mut self, desk: &mut Desk, generation: u32) -> Answer {
        let cause = desk.new_cause();
        if !self.actions_belong_to_focus(desk, generation) {
            return action_notice(desk, cause, ActionNotice::OpenList);
        }
        if !matches!(self.stage, RequestStage::Idle) {
            return action_notice(desk, cause, ActionNotice::Busy);
        }
        if self.list.entries().get(self.selected).is_none() {
            return self.say_action_list(desk, cause);
        }
        let source = ReferenceObject {
            sender: desk.bus.as_str(),
            path: desk.path.as_str(),
        };
        let service = desk.live.service();
        self.is_superseded = false;
        if service.start_actions(&mut self.request, source).is_ok() {
            self.stage = RequestStage::Checking(cause);
            return Answer::Nothing;
        }
        action_notice(desk, cause, ActionNotice::Failed)
    }

    // Perform the chosen action, unless its place belongs to another one by now.
    fn perform_confirmed_action(&mut self, desk: &mut Desk, cause: u32) -> Answer {
        let Some(action) = self.confirm_selection() else {
            return self.say_action_outcome(desk, cause, ActionNotice::Changed);
        };
        let source = ReferenceObject {
            sender: desk.bus.as_str(),
            path: desk.path.as_str(),
        };
        let service = desk.live.service();
        let started = service.start_action_execution(&mut self.request, source, action);
        if started.is_ok() {
            self.stage = RequestStage::Executing(cause);
            return Answer::Nothing;
        }
        self.say_action_outcome(desk, cause, ActionNotice::Failed)
    }

    /// Collects a reply and discards those that belong to another focus.
    pub(super) fn advance(&mut self, desk: &mut Desk, generation: u32) -> Answer {
        if !self.actions_belong_to_focus(desk, generation) {
            self.discard_actions(desk);
            return Answer::Nothing;
        }
        let stage = self.stage;
        let service = desk.live.service();
        let outcome = match stage {
            RequestStage::Idle => return Answer::Nothing,
            RequestStage::Listing(_) | RequestStage::Checking(_) => {
                let source = ReferenceObject {
                    sender: desk.bus.as_str(),
                    path: desk.path.as_str(),
                };
                let list = if matches!(stage, RequestStage::Listing(_)) {
                    &mut self.list
                } else {
                    &mut self.fresh
                };
                service.advance_actions(&mut self.request, source, list)
            }
            RequestStage::Executing(_) => service.advance_action_execution(&mut self.request),
        };
        if matches!(outcome, Ok(Reply::Pending)) {
            return Answer::Nothing;
        }
        self.stage = RequestStage::Idle;
        service.cancel_actions(&mut self.request);
        self.finish_action_request(
            desk,
            stage,
            outcome.is_ok_and(|status| status == Reply::Ready(())),
        )
    }

    /// Announces the result of the query or the execution.
    fn finish_action_request(
        &mut self,
        desk: &mut Desk,
        stage: RequestStage,
        succeeded: bool,
    ) -> Answer {
        match stage {
            RequestStage::Listing(cause) if succeeded => self.say_action_list(desk, cause),
            RequestStage::Listing(_) => self.refuse_action_list(desk),
            RequestStage::Checking(cause) if succeeded => {
                self.perform_confirmed_action(desk, cause)
            }
            RequestStage::Checking(cause) | RequestStage::Executing(cause) if !succeeded => {
                self.say_action_outcome(desk, cause, ActionNotice::Failed)
            }
            RequestStage::Checking(_) | RequestStage::Executing(_) | RequestStage::Idle => {
                Answer::Nothing
            }
        }
    }

    /// Checks the object's identity and the focus generation.
    fn actions_belong_to_focus(&self, desk: &Desk, generation: u32) -> bool {
        self.belongs_to(
            ReferenceObject {
                sender: desk.bus.as_str(),
                path: desk.path.as_str(),
            },
            generation,
        )
    }

    /// Forgets the list when the focus changes or the connection is lost.
    fn discard_actions(&mut self, desk: &mut Desk) {
        self.forget(desk.live.service());
    }

    /// Keeps the full announcement of Insert+O.
    fn say_action_list(&mut self, desk: &mut Desk, cause: u32) -> Answer {
        let list = &self.list;
        // an object whose names did not come has actions
        if list.entries().is_empty() && !list.tells_all() {
            return self.refuse_action_list(desk);
        }
        let mut names = TextFixed::<1024>::new();
        for action in list.entries() {
            if !names.is_empty() {
                let _ = names.write_str(", ");
            }
            let _ = names.write_str(action.name());
        }
        desk.phrase.clear();
        let _ = write_actions(
            &mut desk.phrase,
            Some(names.as_str()),
            !list.tells_all()
                || names.trimmed()
                || list.entries().iter().any(AvailableAction::is_cut),
            desk.language,
        );
        Answer::Phrase(cause)
    }

    // Say why an action was not performed, after the answer of a newer key if there is one.
    fn say_action_outcome(&mut self, desk: &mut Desk, cause: u32, notice: ActionNotice) -> Answer {
        if !self.is_superseded {
            return action_notice(desk, cause, notice);
        }
        late_action_failure(desk, notice)
    }
}

/// Warns that the list still needs to be opened or that the provider rejected the action.
pub(super) fn action_notice(desk: &mut Desk, cause: u32, notice: ActionNotice) -> Answer {
    desk.phrase.clear();
    let _ = write_action_notice(&mut desk.phrase, notice, desk.language);
    Answer::Phrase(cause)
}

/// Tells a failure after what another key asked.
pub(super) fn late_action_failure(desk: &mut Desk, notice: ActionNotice) -> Answer {
    desk.phrase.clear();
    let _ = write_action_notice(&mut desk.phrase, notice, desk.language);
    Answer::Late
}
