//! Allows exploring and running the actions of the focused object.

use std::error::Error;
use std::fmt::Write as _;

use domain::{ClassAnnouncement, ReaderCommand, TextFixed};
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::service::{
    AvailableAction, ObjectActions, RelatedNameState, RequestActions, ServiceMirror,
};
use messages::action_list::{
    ActionNotice, write_action_notice, write_actions, write_selected_action,
};
use messages::command_notice::CommandNotice;
use messages::screen_reader::text_cut;

use super::super::{ReaderLoop, relations::Destination};

#[derive(Clone, Copy)]
enum RequestStage {
    Idle,
    Listing(u32),
    /// The object is asked again right before its chosen action is performed.
    Checking(u32),
    Executing(u32),
}

struct ActionFocus {
    destination: Destination,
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
    pub(in super::super) fn new_item() -> Self {
        Self {
            request: RequestActions::new_item(),
            list: ObjectActions::new_item(),
            fresh: ObjectActions::new_item(),
            selected: 0,
            focus: None,
            stage: RequestStage::Idle,
            is_superseded: false,
        }
    }

    // Leave a list that has not come without an answer. An action that has begun goes on.
    pub(super) fn note_key(&mut self, service: &mut ServiceMirror) {
        self.is_superseded = true;
        if matches!(self.stage, RequestStage::Listing(_)) {
            self.forget(service);
        }
    }

    // Forgets the list and its request.
    fn forget(&mut self, service: &mut ServiceMirror) {
        if self.focus.take().is_some() {
            service.cancel_actions(&mut self.request);
            self.stage = RequestStage::Idle;
            self.list.clear();
        }
    }

    // Keeps the list only for the same object and the same focus instance.
    fn belongs_to(&self, source: ReferenceObject<'_>, generation: u32) -> bool {
        self.focus.as_ref().is_some_and(|focus| {
            focus.generation == generation && focus.destination.reference() == source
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

impl ReaderLoop {
    /// Opens, explores or runs the action list.
    pub(super) fn execute_action_command(
        &mut self,
        command: ReaderCommand,
    ) -> Result<(), Box<dyn Error>> {
        match command {
            ReaderCommand::ShowTheListOfActionsOfObject => self.say_actions(),
            ReaderCommand::SelectPreviousObjectAction => self.select_action(false),
            ReaderCommand::SelectNextObjectAction => self.select_action(true),
            ReaderCommand::ExecuteSelectedObjectAction => self.perform_selected_action(),
            _ => Ok(()),
        }
    }

    /// Opens the list for the current focus and selects the first action.
    fn say_actions(&mut self) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        let pending = &mut self.commands.actions;
        if !matches!(pending.stage, RequestStage::Idle) {
            return self.say_action_notice(cause, ActionNotice::Busy);
        }
        pending.selected = 0;
        pending.list.clear();
        let source = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        pending.focus = Destination::desde(source).map(|destination| ActionFocus {
            destination,
            generation: self.two_times.current_cause(),
        });
        if self
            .live
            .service()
            .start_actions(&mut pending.request, source)
            .is_ok()
        {
            pending.stage = RequestStage::Listing(cause);
            return Ok(());
        }
        self.refuse_action_list()
    }

    // A list that did not come is not an empty one.
    fn refuse_action_list(&mut self) -> Result<(), Box<dyn Error>> {
        self.discard_actions();
        self.say_command_notice(CommandNotice::Unavailable)
    }

    /// Announces the chosen action by its name and position.
    fn select_action(&mut self, forward: bool) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        if !self.actions_belong_to_focus() {
            return self.say_action_notice(cause, ActionNotice::OpenList);
        }
        let pending = &mut self.commands.actions;
        if !matches!(pending.stage, RequestStage::Idle) {
            return self.say_action_notice(cause, ActionNotice::Busy);
        }
        pending.move_selection(forward);
        let entries = pending.list.entries();
        let Some(action) = entries.get(pending.selected) else {
            return self.say_action_list(cause);
        };
        self.phrase.clear();
        let _ = write_selected_action(
            &mut self.phrase,
            action.name(),
            pending.selected + 1,
            entries.len(),
            self.voice.language(),
        );
        if action.is_cut() {
            let _ = write!(self.phrase, ". {}", text_cut(self.voice.language()));
        }
        self.say_response_command(cause)
    }

    /// Runs the selection only if it is still on the focus it was queried for.
    fn perform_selected_action(&mut self) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        if !self.actions_belong_to_focus() {
            return self.say_action_notice(cause, ActionNotice::OpenList);
        }
        let pending = &mut self.commands.actions;
        if !matches!(pending.stage, RequestStage::Idle) {
            return self.say_action_notice(cause, ActionNotice::Busy);
        }
        if pending.list.entries().get(pending.selected).is_none() {
            return self.say_action_list(cause);
        }
        let source = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        let service = self.live.service();
        pending.is_superseded = false;
        if service.start_actions(&mut pending.request, source).is_ok() {
            pending.stage = RequestStage::Checking(cause);
            return Ok(());
        }
        self.say_action_notice(cause, ActionNotice::Failed)
    }

    // Perform the chosen action, unless its place belongs to another one by now.
    fn perform_confirmed_action(&mut self, cause: u32) -> Result<(), Box<dyn Error>> {
        let pending = &mut self.commands.actions;
        let Some(action) = pending.confirm_selection() else {
            return self.say_action_outcome(cause, ActionNotice::Changed);
        };
        let source = ReferenceObject {
            sender: self.bus.as_str(),
            file_path: self.file_path.as_str(),
        };
        let service = self.live.service();
        let started = service.start_action_execution(&mut pending.request, source, action);
        if started.is_ok() {
            pending.stage = RequestStage::Executing(cause);
            return Ok(());
        }
        self.say_action_outcome(cause, ActionNotice::Failed)
    }

    /// Collects a reply and discards those that belong to another focus.
    pub(super) fn advance_actions(&mut self) -> Result<(), Box<dyn Error>> {
        if !self.actions_belong_to_focus() {
            self.discard_actions();
            return Ok(());
        }
        let pending = &mut self.commands.actions;
        let stage = pending.stage;
        let service = self.live.service();
        let outcome = match stage {
            RequestStage::Idle => return Ok(()),
            RequestStage::Listing(_) | RequestStage::Checking(_) => {
                let source = ReferenceObject {
                    sender: self.bus.as_str(),
                    file_path: self.file_path.as_str(),
                };
                let list = if matches!(stage, RequestStage::Listing(_)) {
                    &mut pending.list
                } else {
                    &mut pending.fresh
                };
                service.advance_actions(&mut pending.request, source, list)
            }
            RequestStage::Executing(_) => service.advance_action_execution(&mut pending.request),
        };
        if matches!(outcome, Ok(RelatedNameState::InProgress)) {
            return Ok(());
        }
        pending.stage = RequestStage::Idle;
        service.cancel_actions(&mut pending.request);
        self.finish_action_request(
            stage,
            outcome.is_ok_and(|status| status == RelatedNameState::Completed),
        )
    }

    /// Announces the result of the query or the execution.
    fn finish_action_request(
        &mut self,
        stage: RequestStage,
        succeeded: bool,
    ) -> Result<(), Box<dyn Error>> {
        match stage {
            RequestStage::Listing(cause) if succeeded => self.say_action_list(cause),
            RequestStage::Listing(_) => self.refuse_action_list(),
            RequestStage::Checking(cause) if succeeded => self.perform_confirmed_action(cause),
            RequestStage::Checking(cause) | RequestStage::Executing(cause) if !succeeded => {
                self.say_action_outcome(cause, ActionNotice::Failed)
            }
            RequestStage::Checking(_) | RequestStage::Executing(_) | RequestStage::Idle => Ok(()),
        }
    }

    /// Checks the object's identity and the focus generation.
    fn actions_belong_to_focus(&self) -> bool {
        self.commands.actions.belongs_to(
            ReferenceObject {
                sender: self.bus.as_str(),
                file_path: self.file_path.as_str(),
            },
            self.two_times.current_cause(),
        )
    }

    /// Forgets the list when the focus changes or the connection is lost.
    fn discard_actions(&mut self) {
        self.commands.actions.forget(self.live.service());
    }

    /// Keeps the full announcement of Insert+O.
    fn say_action_list(&mut self, cause: u32) -> Result<(), Box<dyn Error>> {
        let list = &self.commands.actions.list;
        // an object whose names did not come has actions
        if list.entries().is_empty() && !list.tells_all() {
            return self.refuse_action_list();
        }
        let mut names = TextFixed::<1024>::new_item();
        for action in list.entries() {
            if !names.is_empty() {
                let _ = names.write_str(", ");
            }
            let _ = names.write_str(action.name());
        }
        self.phrase.clear();
        let _ = write_actions(
            &mut self.phrase,
            Some(names.as_str()),
            !list.tells_all()
                || names.trimmed()
                || list.entries().iter().any(AvailableAction::is_cut),
            self.voice.language(),
        );
        self.say_response_command(cause)
    }

    /// Warns that the list still needs to be opened or that the provider rejected the action.
    pub(super) fn say_action_notice(
        &mut self,
        cause: u32,
        notice: ActionNotice,
    ) -> Result<(), Box<dyn Error>> {
        self.phrase.clear();
        let _ = write_action_notice(&mut self.phrase, notice, self.voice.language());
        self.say_response_command(cause)
    }

    // Say why an action was not performed, after the answer of a newer key if there is one.
    fn say_action_outcome(
        &mut self,
        cause: u32,
        notice: ActionNotice,
    ) -> Result<(), Box<dyn Error>> {
        if !self.commands.actions.is_superseded {
            return self.say_action_notice(cause, notice);
        }
        self.say_late_action_failure(notice)
    }

    // Say a failure after what another key asked.
    pub(super) fn say_late_action_failure(
        &mut self,
        notice: ActionNotice,
    ) -> Result<(), Box<dyn Error>> {
        let mut phrase = TextFixed::<256>::new_item();
        let _ = write_action_notice(&mut phrase, notice, self.voice.language());
        self.speak_announcement(phrase.as_str(), ClassAnnouncement::AnnouncementPolite)
    }
}
