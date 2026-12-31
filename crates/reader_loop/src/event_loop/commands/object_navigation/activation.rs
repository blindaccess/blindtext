//! Runs the primary action only on the navigated object.

use std::fmt::Write as _;

use crate::applications::RequestActions;
use accessible_mirror::interfaces::Interface;
use domain::{ObjectAddress, ObjectId, ReferenceObject, default_activation_index, object_current};
use messages::action_list::{ActionNotice, write_action_notice};
use messages::screen_reader::object_activated;

use super::super::super::desk::{Answer, Desk};
use super::super::action_list::{action_notice, late_action_failure};
use super::Navigator;
use application_layer::{
    known_objects::ancestry::safe_view,
    queries::{ActionQueries, AvailableAction, ObjectActions, Reply},
};

pub(in super::super) struct ObjectActivation {
    target: ObjectId,
    destination: ObjectAddress,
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

impl Navigator {
    // Starts an action search for the browser's current point.
    pub(in super::super) fn activate_navigated_object(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
    ) -> Answer {
        let cause = desk.new_cause();
        if self.activation.is_some() {
            return action_notice(desk, cause, ActionNotice::Busy);
        }
        let Some(id) = self.activation_point(desk, focus) else {
            return finish_object_activation(desk, cause, false);
        };
        let Some(destination) = available_activation_target(desk, id) else {
            return finish_object_activation(desk, cause, false);
        };
        let mut request = RequestActions::default();
        if desk
            .live
            .service()
            .start_actions(&mut request, destination.as_reference())
            .is_err()
        {
            return finish_object_activation(desk, cause, false);
        }
        self.activation = Some(Box::new(ObjectActivation {
            target: id,
            destination,
            cause,
            request,
            actions: ObjectActions::new(),
            stage: ActivationStage::Lookup,
            is_superseded: false,
        }));
        Answer::Nothing
    }

    // Collects the query and runs only if it still points to the same object.
    pub(in super::super) fn advance_object_activation(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
    ) -> Answer {
        let Some(mut operation) = self.activation.take() else {
            return Answer::Nothing;
        };
        let service = desk.live.service();
        let outcome = match operation.stage {
            ActivationStage::Lookup => service.advance_actions(
                &mut operation.request,
                operation.destination.as_reference(),
                &mut operation.actions,
            ),
            ActivationStage::Executing => service.advance_action_execution(&mut operation.request),
        };
        match (operation.stage, outcome) {
            (_, Ok(Reply::Pending)) => {
                self.activation = Some(operation);
                Answer::Nothing
            }
            (ActivationStage::Lookup, Ok(Reply::Ready(()))) => {
                self.execute_resolved_action(desk, focus, operation)
            }
            (ActivationStage::Executing, outcome) if operation.is_superseded => {
                let is_done = matches!(outcome, Ok(Reply::Ready(())));
                Self::finish_superseded_activation(desk, is_done)
            }
            (ActivationStage::Executing, Ok(Reply::Ready(()))) => {
                finish_object_activation(desk, operation.cause, true)
            }
            _ => finish_object_activation(desk, operation.cause, false),
        }
    }

    // Recognizes a default activation and discards ambiguous lists.
    fn execute_resolved_action(
        &mut self,
        desk: &mut Desk,
        focus: Option<ObjectId>,
        mut operation: Box<ObjectActivation>,
    ) -> Answer {
        let Some(current) = available_activation_target(desk, operation.target) else {
            return finish_object_activation(desk, operation.cause, false);
        };
        if self.activation_point(desk, focus) != Some(operation.target)
            || current.as_reference() != operation.destination.as_reference()
        {
            return finish_object_activation(desk, operation.cause, false);
        }
        let entries = operation.actions.entries();
        // one that is missing could be another one with the same right
        let names = entries.iter().map(AvailableAction::whole_name);
        let Some(action) = default_activation_index(names)
            .filter(|_| operation.actions.is_whole())
            .and_then(|index| entries.get(index).copied())
        else {
            return finish_object_activation(desk, operation.cause, false);
        };
        if desk
            .live
            .service()
            .start_action_execution(&mut operation.request, current.as_reference(), action)
            .is_err()
        {
            return finish_object_activation(desk, operation.cause, false);
        }
        operation.stage = ActivationStage::Executing;
        self.activation = Some(operation);
        Answer::Nothing
    }

    // A new key cancels the query. An execution already sent is collected, but does not cut the
    // answer of that key.
    pub(in super::super::super) fn cancel_activation_lookup(&mut self, desk: &mut Desk) {
        let Some(operation) = self.activation.as_mut() else {
            return;
        };
        match operation.stage {
            ActivationStage::Lookup => self.discard_object_activation(desk),
            ActivationStage::Executing => operation.is_superseded = true,
        }
    }

    // Releases the request when the connection to the application is lost.
    pub(super) fn discard_object_activation(&mut self, desk: &mut Desk) {
        if let Some(mut operation) = self.activation.take() {
            desk.live.service().cancel_actions(&mut operation.request);
        }
    }

    // Tell only a failure, after the answer of the newer key.
    fn finish_superseded_activation(desk: &mut Desk, is_done: bool) -> Answer {
        if is_done {
            return Answer::Nothing;
        }
        late_action_failure(desk, ActionNotice::Failed)
    }
}

// Avoids starting actions on a deleted entry or one with an obsolete interface.
fn available_activation_target(desk: &Desk, id: ObjectId) -> Option<ObjectAddress> {
    let mirror = desk.live.service_ref().mirror();
    let object = mirror.accessible_object(id).filter(safe_view)?;
    if !object_current(object.states)
        || object.obsolete(accessible_mirror::option_flags::OBSOLETE_INTERFACES)
        || !object.interfaces.has(Interface::Action)
    {
        return None;
    }
    let (sender, path) = mirror.reference(id)?;
    ObjectAddress::from_reference(ReferenceObject { sender, path })
}

// Announces the result without assuming that a submission was accepted.
fn finish_object_activation(desk: &mut Desk, cause: u32, done: bool) -> Answer {
    desk.phrase.clear();
    let language = desk.language;
    if done {
        let _ = desk.phrase.write_str(object_activated(language));
    } else {
        let _ = write_action_notice(&mut desk.phrase, ActionNotice::Failed, language);
    }
    Answer::Phrase(cause)
}
