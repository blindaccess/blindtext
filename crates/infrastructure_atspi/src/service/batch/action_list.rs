//! Queries and runs actions of an AT-SPI object without blocking the reader.

use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};

use domain::TextFixed;
use infrastructure_dbus::{Amount, MessageText};

use crate::batch::{ArgumentsBatch, Query};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_ACTION, METHOD_ORG_A11Y_ATSPI_ACTION_DO_ACTION,
    METHOD_ORG_A11Y_ATSPI_ACTION_GET_NAME,
};
use crate::input_event::ReferenceObject;
use crate::service::{ErrorService, ServiceMirror};

use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual, only_value};
use super::related_name::RelatedNameState;

const MAXIMUM_ACTIONS: usize = 32;
const NAME_CAPACITY: usize = 128;

/// Keeps the original position even if some action has no name.
#[derive(Clone, Copy)]
pub struct AvailableAction {
    index: i32,
    name: TextFixed<NAME_CAPACITY>,
    /// The mark of the whole name, which may not fit.
    mark: u64,
}

impl AvailableAction {
    /// The name announced by the provider.
    #[must_use]
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// Whether the name is longer than what was kept of it.
    #[must_use]
    pub const fn is_cut(&self) -> bool {
        self.name.trimmed()
    }

    /// The name, or nothing when it is too long to be whole. Only a whole one says what it does.
    #[must_use]
    pub fn whole_name(&self) -> &str {
        if self.name.trimmed() { "" } else { self.name() }
    }
}

impl PartialEq for AvailableAction {
    /// The same action keeps its place and its name.
    fn eq(&self, other: &Self) -> bool {
        (self.index, self.mark, self.name()) == (other.index, other.mark, other.name())
    }
}

/// Bounded list of actions that the object identifies by name.
pub struct ObjectActions {
    items: [AvailableAction; MAXIMUM_ACTIONS],
    length: usize,
    /// Some action or some name did not come.
    incomplete: bool,
    /// Some action has no name in any language, so it cannot be told nor chosen.
    unnamed: bool,
}

impl Default for ObjectActions {
    fn default() -> Self {
        Self::new()
    }
}

impl ObjectActions {
    /// Reserves space to reuse across successive queries.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            items: [AvailableAction {
                index: 0,
                name: TextFixed::new(),
                mark: 0,
            }; MAXIMUM_ACTIONS],
            length: 0,
            incomplete: false,
            unnamed: false,
        }
    }

    /// Whether every action of the object is here, so that one of them can be chosen by itself.
    #[must_use]
    pub const fn is_whole(&self) -> bool {
        !self.incomplete
    }

    /// Whether every action of the object can be told.
    #[must_use]
    pub const fn tells_all(&self) -> bool {
        !self.incomplete && !self.unnamed
    }

    /// Returns the actions in the order the object published them.
    #[must_use]
    pub fn entries(&self) -> &[AvailableAction] {
        &self.items[..self.length]
    }

    /// Discards the previous list.
    pub const fn clear(&mut self) {
        self.length = 0;
        (self.incomplete, self.unnamed) = (false, false);
    }

    // Remove entries that still lack a label.
    fn retain_named(&mut self) {
        let mut length = 0;
        for index in 0..self.length {
            let action = self.items[index];
            if !action.name.is_empty() {
                self.items[length] = action;
                length += 1;
            }
        }
        // one that nobody can name is still there
        self.unnamed |= length < self.length;
        self.length = length;
    }
}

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

    /// Indicates whether a request is in flight.
    #[must_use]
    pub const fn active_state(&self) -> bool {
        self.request.active_state()
    }
}

impl ServiceMirror {
    /// Requests `Action.GetActions` from the object.
    ///
    /// # Errors
    /// The application is not registered or the bus rejected the request.
    pub fn start_actions(
        &mut self,
        request: &mut RequestActions,
        source: ReferenceObject<'_>,
    ) -> Result<(), ErrorService> {
        request.fallback_index = None;
        self.start_individual(
            &mut request.request,
            source.sender,
            source.file_path,
            Query::Actions,
        )
    }

    /// Collects the list, keeping the provider's exact indices.
    ///
    /// # Errors
    /// The connection loop was closed.
    pub fn advance_actions(
        &mut self,
        request: &mut RequestActions,
        source: ReferenceObject<'_>,
        destination: &mut ObjectActions,
    ) -> Result<RelatedNameState, ErrorService> {
        let next = if let Some(index) = request.fallback_index {
            let reply = self.advance_individual(&mut request.request, |message| {
                read_action_name(message)
                    .map(|name| copy_action_name(&mut destination.items[index], name))
            })?;
            match reply {
                EndIndividual::InProgress => return Ok(RelatedNameState::InProgress),
                EndIndividual::Response(Some(())) => {}
                _ => destination.incomplete = true,
            }
            index + 1
        } else {
            let reply = self.advance_individual(&mut request.request, |message| {
                copy_actions(message, destination)
            })?;
            let status = action_state(&reply);
            if status != RelatedNameState::Completed {
                return Ok(status);
            }
            0
        };
        Ok(self.resolve_action_names(request, source, destination, next))
    }

    // Query raw names for unnamed entries before filtering them out.
    fn resolve_action_names(
        &mut self,
        request: &mut RequestActions,
        source: ReferenceObject<'_>,
        destination: &mut ObjectActions,
        start: usize,
    ) -> RelatedNameState {
        for index in start..destination.length {
            let action = destination.items[index];
            if !action.name.is_empty() {
                continue;
            }
            let result = self.send_individual(
                &mut request.request,
                source,
                MethodIndividual {
                    interface: INTERFACE_ORG_A11Y_ATSPI_ACTION,
                    member: METHOD_ORG_A11Y_ATSPI_ACTION_GET_NAME,
                    call_arguments: ArgumentsBatch::Integer(action.index),
                },
            );
            if result.is_ok() {
                request.fallback_index = Some(index);
                return RelatedNameState::InProgress;
            }
            destination.incomplete = true;
        }
        request.fallback_index = None;
        destination.retain_named();
        RelatedNameState::Completed
    }

    /// Sends `Action.DoAction` for an action returned by the object.
    ///
    /// # Errors
    /// The application is not registered or the bus rejected the request.
    pub fn start_action_execution(
        &mut self,
        request: &mut RequestActions,
        source: ReferenceObject<'_>,
        action: AvailableAction,
    ) -> Result<(), ErrorService> {
        self.send_individual(
            &mut request.request,
            source,
            MethodIndividual {
                interface: INTERFACE_ORG_A11Y_ATSPI_ACTION,
                member: METHOD_ORG_A11Y_ATSPI_ACTION_DO_ACTION,
                call_arguments: ArgumentsBatch::Integer(action.index),
            },
        )
    }

    /// Collects the result of the execution.
    ///
    /// # Errors
    /// The connection loop was closed.
    pub fn advance_action_execution(
        &mut self,
        request: &mut RequestActions,
    ) -> Result<RelatedNameState, ErrorService> {
        let reply = self.advance_individual(&mut request.request, was_carried_out)?;
        Ok(action_state(&reply))
    }

    /// Cancels the request and discards its later replies.
    pub fn cancel_actions(&mut self, request: &mut RequestActions) {
        self.cancel_individual(&mut request.request);
        request.fallback_index = None;
    }
}

// Tell whether the application says that it did what was asked.
fn was_carried_out(message: &MessageText<'_>) -> bool {
    matches!(only_value(message), Some(Amount::Boolean(true)))
}

/// Distinguishes an accepted reply from a rejected execution.
fn action_state(reply: &EndIndividual<bool>) -> RelatedNameState {
    match reply {
        EndIndividual::InProgress => RelatedNameState::InProgress,
        EndIndividual::Response(true) => RelatedNameState::Completed,
        EndIndividual::Response(false) | EndIndividual::Unsuccessful => {
            RelatedNameState::Unsuccessful
        }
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
        if destination.length == MAXIMUM_ACTIONS {
            destination.incomplete = true;
            break;
        }
        let Some(name) = action_name(entry.ok()) else {
            destination.clear();
            return false;
        };
        let slot = &mut destination.items[destination.length];
        slot.index = index;
        copy_action_name(slot, name);
        destination.length += 1;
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

// Treat an empty key binding in the name field as missing.
fn copy_action_name(action: &mut AvailableAction, name: &str) {
    let name = name.trim();
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    action.mark = hasher.finish();
    action.name.clear();
    if name != ";;" {
        let _ = action.name.write_str(name);
    }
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
        copy_action_name(&mut choices.items[1], "click");
        choices.retain_named();
        let names: Vec<_> = choices
            .entries()
            .iter()
            .map(|entry| (entry.index, entry.name()))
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

    // What does not fit may be another "click", or may change what a name says.
    #[test]
    fn an_incomplete_list_says_so() {
        let read = |names: &[&str]| {
            let bytes = response(names);
            let message = MessageText::decode_message(&bytes).unwrap();
            let mut choices = ObjectActions::new();
            assert!(copy_actions(&message, &mut choices));
            choices
        };
        let mut names = vec!["Close"; MAXIMUM_ACTIONS];
        assert!(read(&names).is_whole());
        names.push("click");
        let choices = read(&names);
        assert!(!choices.is_whole());
        assert_eq!(choices.entries().len(), MAXIMUM_ACTIONS);
        let long = format!("click{}secondary", " ".repeat(NAME_CAPACITY - 5));
        let choices = read(&[&long, "Close"]);
        assert_eq!(choices.entries()[0].whole_name(), "");
        assert_eq!(choices.entries()[1].whole_name(), "Close");
    }

    // Two actions may only differ in what does not fit, and one is not carried out for the other.
    #[test]
    fn a_long_name_is_not_taken_for_another_one() {
        let long = "ñ".repeat(NAME_CAPACITY);
        let (keep, delete) = (format!("{long} keep"), format!("{long} delete"));
        let action = |name: &str| {
            let bytes = response(&[name]);
            let message = MessageText::decode_message(&bytes).unwrap();
            let mut choices = ObjectActions::new();
            assert!(copy_actions(&message, &mut choices));
            choices.entries()[0]
        };
        assert_eq!(action(&keep).name(), action(&delete).name());
        assert!(action(&keep) != action(&delete));
        assert!(action(&keep) == action(&keep) && action("Close") == action("Close"));
    }
}
