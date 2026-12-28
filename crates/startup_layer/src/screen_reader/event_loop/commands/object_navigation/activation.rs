//! Runs the primary action only on the navigated object.

use std::error::Error;
use std::fmt::Write as _;

use domain::{ObjectId, default_activation_index};
use infrastructure_atspi::generated::constants::INTERFACE_ORG_A11Y_ATSPI_ACTION;
use infrastructure_atspi::input_event::ReferenceObject;
use infrastructure_atspi::service::{
    AvailableAction, ObjectActions, RelatedNameState, RequestActions,
};
use messages::action_list::{ActionNotice, write_action_notice};
use messages::screen_reader::object_activated;

use super::super::super::{ReaderLoop, relations::Destination};
use super::safe_view;

pub(in super::super) struct ObjectActivation {
    target: ObjectId,
    destination: Destination,
    cause: u32,
    request: RequestActions,
    actions: ObjectActions,
    stage: ActivationStage,
    /// Another key came later, and has its own answer.
    is_superseded: bool,
}

#[derive(Clone, Copy)]
enum ActivationStage {
    Lookup,
    Executing,
}

impl ReaderLoop {
    // Starts an action search for the browser's current point.
    pub(in super::super) fn activate_navigated_object(&mut self) -> Result<(), Box<dyn Error>> {
        let cause = self.origin_state.of_source(self.indicator.now_ns());
        if self.commands.navigation.activation.is_some() {
            return self.say_action_notice(cause, ActionNotice::Busy);
        }
        let Some(id) = self.commands.navigation.cursor else {
            return self.finish_object_activation(cause, false);
        };
        let Some(destination) = self.available_activation_target(id) else {
            return self.finish_object_activation(cause, false);
        };
        let mut request = RequestActions::new_item();
        if self
            .live
            .service()
            .start_actions(&mut request, destination.reference())
            .is_err()
        {
            return self.finish_object_activation(cause, false);
        }
        self.commands.navigation.activation = Some(Box::new(ObjectActivation {
            target: id,
            destination,
            cause,
            request,
            actions: ObjectActions::new_item(),
            stage: ActivationStage::Lookup,
            is_superseded: false,
        }));
        Ok(())
    }

    // Avoids starting actions on a deleted entry or one with an obsolete interface.
    fn available_activation_target(&self, id: ObjectId) -> Option<Destination> {
        let mirror = self.live.service_ref().mirror();
        let object = mirror.accessible_object(id).filter(safe_view)?;
        if object.obsolete(infrastructure_atspi::mirror::table::option_flags::OBSOLETE_INTERFACES)
            || !object.interfaces.has(INTERFACE_ORG_A11Y_ATSPI_ACTION)
        {
            return None;
        }
        let (sender, file_path) = mirror.reference(id)?;
        Destination::desde(ReferenceObject { sender, file_path })
    }

    // Collects the query and runs only if it still points to the same object.
    pub(in super::super) fn advance_object_activation(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(mut operation) = self.commands.navigation.activation.take() else {
            return Ok(());
        };
        let service = self.live.service();
        let outcome = match operation.stage {
            ActivationStage::Lookup => service.advance_actions(
                &mut operation.request,
                operation.destination.reference(),
                &mut operation.actions,
            ),
            ActivationStage::Executing => service.advance_action_execution(&mut operation.request),
        };
        match (operation.stage, outcome) {
            (_, Ok(RelatedNameState::InProgress)) => {
                self.commands.navigation.activation = Some(operation);
                Ok(())
            }
            (ActivationStage::Lookup, Ok(RelatedNameState::Completed)) => {
                self.execute_resolved_action(operation)
            }
            (ActivationStage::Executing, outcome) if operation.is_superseded => {
                let is_done = matches!(outcome, Ok(RelatedNameState::Completed));
                self.finish_superseded_activation(is_done)
            }
            (ActivationStage::Executing, Ok(RelatedNameState::Completed)) => {
                self.finish_object_activation(operation.cause, true)
            }
            _ => self.finish_object_activation(operation.cause, false),
        }
    }

    // Recognizes a default activation and discards ambiguous lists.
    fn execute_resolved_action(
        &mut self,
        mut operation: Box<ObjectActivation>,
    ) -> Result<(), Box<dyn Error>> {
        let Some(current) = self.available_activation_target(operation.target) else {
            return self.finish_object_activation(operation.cause, false);
        };
        if self.commands.navigation.cursor != Some(operation.target)
            || current.reference() != operation.destination.reference()
        {
            return self.finish_object_activation(operation.cause, false);
        }
        let entries = operation.actions.entries();
        // one that is missing could be another one with the same right
        let names = entries.iter().map(AvailableAction::whole_name);
        let Some(action) = default_activation_index(names)
            .filter(|_| operation.actions.is_whole())
            .and_then(|index| entries.get(index).copied())
        else {
            return self.finish_object_activation(operation.cause, false);
        };
        if self
            .live
            .service()
            .start_action_execution(&mut operation.request, current.reference(), action)
            .is_err()
        {
            return self.finish_object_activation(operation.cause, false);
        }
        operation.stage = ActivationStage::Executing;
        self.commands.navigation.activation = Some(operation);
        Ok(())
    }

    // A new key cancels the query. An execution already sent is collected, but does not cut the
    // answer of that key.
    pub(in super::super::super) fn cancel_activation_lookup(&mut self) {
        let Some(operation) = self.commands.navigation.activation.as_mut() else {
            return;
        };
        match operation.stage {
            ActivationStage::Lookup => self.discard_object_activation(),
            ActivationStage::Executing => operation.is_superseded = true,
        }
    }

    // Releases the request when the connection to the application is lost.
    pub(super) fn discard_object_activation(&mut self) {
        if let Some(mut operation) = self.commands.navigation.activation.take() {
            self.live.service().cancel_actions(&mut operation.request);
        }
    }

    // Tell only a failure, after the answer of the newer key.
    fn finish_superseded_activation(&mut self, is_done: bool) -> Result<(), Box<dyn Error>> {
        if is_done {
            return Ok(());
        }
        self.say_late_action_failure(ActionNotice::Failed)
    }

    // Announces the result without assuming that a submission was accepted.
    fn finish_object_activation(&mut self, cause: u32, done: bool) -> Result<(), Box<dyn Error>> {
        self.phrase.clear();
        let language = self.voice.language();
        if done {
            let _ = self.phrase.write_str(object_activated(language));
        } else {
            let _ = write_action_notice(&mut self.phrase, ActionNotice::Failed, language);
        }
        self.say_response_command(cause)
    }
}
