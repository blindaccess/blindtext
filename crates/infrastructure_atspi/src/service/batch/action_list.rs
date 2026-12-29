//! Queries and runs actions of an AT-SPI object without blocking the reader.

use application_layer::queries::{
    ActionQueries, AskedActions, AvailableAction, ObjectActions, QueryRefusal, Reply,
};
use domain::ReferenceObject;
use infrastructure_dbus::{Amount, MessageText};

use crate::batch::{ArgumentsBatch, Query};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_ACTION, METHOD_ORG_A11Y_ATSPI_ACTION_DO_ACTION,
    METHOD_ORG_A11Y_ATSPI_ACTION_GET_NAME,
};
use crate::service::ServiceMirror;

use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual, only_value};

/// Tracks the list and any missing name being resolved.
pub struct RequestActions {
    request: RequestIndividual,
    fallback_index: Option<usize>,
}

impl Default for RequestActions {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestActions {
    /// Creates an empty request.
    #[must_use]
    pub fn new() -> Self {
        Self {
            request: RequestIndividual::new(),
            fallback_index: None,
        }
    }
}

impl AskedActions for RequestActions {
    fn active_state(&self) -> bool {
        self.request.active_state()
    }
}

impl ActionQueries for ServiceMirror {
    type Question = RequestActions;

    fn start_actions(
        &mut self,
        request: &mut RequestActions,
        source: ReferenceObject<'_>,
    ) -> Result<(), QueryRefusal> {
        request.fallback_index = None;
        self.start_individual(
            &mut request.request,
            source.sender,
            source.file_path,
            Query::Actions,
        )
    }

    fn advance_actions(
        &mut self,
        request: &mut RequestActions,
        source: ReferenceObject<'_>,
        destination: &mut ObjectActions,
    ) -> Result<Reply, QueryRefusal> {
        let next = if let Some(index) = request.fallback_index {
            let reply = self.advance_individual(&mut request.request, |message| {
                read_action_name(message).map(|name| destination.name(index, Some(name)))
            })?;
            match reply {
                EndIndividual::InProgress => return Ok(Reply::Pending),
                EndIndividual::Response(Some(())) => {}
                _ => destination.name(index, None),
            }
            index + 1
        } else {
            let reply = self.advance_individual(&mut request.request, |message| {
                copy_actions(message, destination)
            })?;
            let status = action_state(&reply);
            if status != Reply::Ready(()) {
                return Ok(status);
            }
            0
        };
        Ok(self.resolve_action_names(request, source, destination, next))
    }

    fn start_action_execution(
        &mut self,
        request: &mut RequestActions,
        source: ReferenceObject<'_>,
        action: AvailableAction,
    ) -> Result<(), QueryRefusal> {
        self.send_individual(
            &mut request.request,
            source,
            MethodIndividual {
                interface: INTERFACE_ORG_A11Y_ATSPI_ACTION,
                member: METHOD_ORG_A11Y_ATSPI_ACTION_DO_ACTION,
                call_arguments: ArgumentsBatch::Integer(action.index()),
            },
        )
    }

    fn advance_action_execution(
        &mut self,
        request: &mut RequestActions,
    ) -> Result<Reply, QueryRefusal> {
        let reply = self.advance_individual(&mut request.request, was_carried_out)?;
        Ok(action_state(&reply))
    }

    fn cancel_actions(&mut self, request: &mut RequestActions) {
        self.cancel_individual(&mut request.request);
        request.fallback_index = None;
    }
}

impl ServiceMirror {
    // Query raw names for unnamed entries before filtering them out.
    fn resolve_action_names(
        &mut self,
        request: &mut RequestActions,
        source: ReferenceObject<'_>,
        destination: &mut ObjectActions,
        start: usize,
    ) -> Reply {
        let mut start = start;
        while let Some(index) = destination.next_unnamed(start) {
            let result = self.send_individual(
                &mut request.request,
                source,
                MethodIndividual {
                    interface: INTERFACE_ORG_A11Y_ATSPI_ACTION,
                    member: METHOD_ORG_A11Y_ATSPI_ACTION_GET_NAME,
                    call_arguments: ArgumentsBatch::Integer(destination.entries()[index].index()),
                },
            );
            if result.is_ok() {
                request.fallback_index = Some(index);
                return Reply::Pending;
            }
            destination.name(index, None);
            start = index + 1;
        }
        request.fallback_index = None;
        destination.retain_named();
        Reply::Ready(())
    }
}

// Tell whether the application says that it did what was asked.
fn was_carried_out(message: &MessageText<'_>) -> bool {
    matches!(only_value(message), Some(Amount::Boolean(true)))
}

/// Distinguishes an accepted reply from a rejected execution.
fn action_state(reply: &EndIndividual<bool>) -> Reply {
    match reply {
        EndIndividual::InProgress => Reply::Pending,
        EndIndividual::Response(true) => Reply::Ready(()),
        EndIndividual::Response(false) | EndIndividual::Unsuccessful => Reply::Unavailable,
    }
}

// Read localized labels while retaining every original index.
fn copy_actions(message: &MessageText<'_>, destination: &mut ObjectActions) -> bool {
    destination.clear();
    if message.masthead().data_fields.signature_body().bytes() != b"a(sss)" {
        return false;
    }
    let Some(Amount::List(actions)) = only_value(message) else {
        return false;
    };
    for (index, entry) in (0..).zip(actions) {
        let Some(name) = action_name(entry.ok()) else {
            destination.clear();
            return false;
        };
        if !destination.add(index, name) {
            break;
        }
    }
    true
}

// Read the reply of a name that was asked alone.
fn read_action_name<'a>(message: &MessageText<'a>) -> Option<&'a str> {
    let Amount::StringValue(name) = only_value(message)? else {
        return None;
    };
    name.spoken_text().ok()
}

/// Extracts the name, which occupies the first field of the `(sss)` tuple.
fn action_name(entry: Option<Amount<'_>>) -> Option<&str> {
    let Some(Amount::Structure(mut fields)) = entry else {
        return None;
    };
    let Amount::StringValue(name) = fields.next()?.ok()? else {
        return None;
    };
    name.spoken_text().ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::super::individual_query::test_suite::answer;
    use super::*;
    use infrastructure_dbus::{
        DataFields, Flags, MethodSignature, OrderBytes, TypeMessage, TypeUnique, WriterMessage,
    };

    // Builds a valid reply with the tuples that GetActions returns.
    fn response(names: &[&str]) -> Vec<u8> {
        response_of(b"a(sss)", names)
    }

    // The same with tuples of any number of texts.
    fn response_of(signature: &'static [u8], names: &[&str]) -> Vec<u8> {
        let mut bytes = vec![0; 4096];
        let fields = DataFields {
            serial_response: Some(1),
            signature: Some(MethodSignature::new(signature).unwrap()),
            ..DataFields::default()
        };
        let mut message = WriterMessage::new(
            &mut bytes,
            OrderBytes::Small,
            (TypeMessage::ReturnMethod, Flags::default()),
            1,
            &fields,
        )
        .unwrap();
        let body = message.message_body();
        let mark = body
            .open_list(TypeUnique::new(&signature[1..]).unwrap())
            .unwrap();
        for name in names {
            body.open_structure().unwrap();
            body.write_string(name).unwrap();
            for _ in 4..signature.len() {
                body.write_string("").unwrap();
            }
            body.close_structure();
        }
        body.close_list(mark).unwrap();
        message.complete().unwrap().to_vec()
    }

    // Resolve a fallback without shifting the remaining action indices.
    #[test]
    fn retains_provider_indices_when_an_action_has_no_name() {
        let bytes = response(&["", ";;", "Close"]);
        let message = MessageText::decode_message(&bytes).unwrap();
        let mut choices = ObjectActions::new();
        assert!(copy_actions(&message, &mut choices));
        choices.name(1, Some("click"));
        choices.retain_named();
        let names: Vec<_> = choices
            .entries()
            .iter()
            .map(|entry| (entry.index(), entry.name()))
            .collect();
        assert_eq!(names, [(1, "click"), (2, "Close")]);
        // the one without a name is not another "click", and the user hears that it is there
        assert!(choices.is_whole() && !choices.tells_all());
    }

    // An answer of another type is neither a list nor an object without actions.
    #[test]
    fn another_type_is_not_a_list_of_actions() {
        for (kind, names) in [(b"a(s)" as &[u8], &["click"][..]), (b"ai", &[])] {
            let bytes = response_of(kind, names);
            let message = MessageText::decode_message(&bytes).unwrap();
            assert!(!copy_actions(&message, &mut ObjectActions::new()));
        }
    }

    // Only the answer of its own method names an action, or says that it was carried out.
    #[test]
    fn an_answer_of_another_method_is_not_believed() {
        for (signature, is_own) in [("s", true), ("ss", false)] {
            let bytes = answer(signature, None, |body| {
                for _ in signature.chars() {
                    body.write_string("click").unwrap();
                }
            });
            let message = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(read_action_name(&message).is_some(), is_own);
        }
        for (signature, value, is_done) in
            [("b", true, true), ("b", false, false), ("bb", true, false)]
        {
            let bytes = answer(signature, None, |body| {
                for _ in signature.chars() {
                    body.write_boolean(value).unwrap();
                }
            });
            let message = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(was_carried_out(&message), is_done, "{signature} {value}");
        }
    }
}
