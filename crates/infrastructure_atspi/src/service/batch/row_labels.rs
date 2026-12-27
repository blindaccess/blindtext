//! Reads the visible labels inside a list row that has no name of its own.

use std::fmt::Write as _;

use domain::{Role, State, TextFixed};
use infrastructure_dbus::{Amount, MessageText};

use crate::batch::Query;
use crate::input_event::ReferenceObject;
use crate::service::{ErrorService, ServiceMirror};
use crate::states::set_from_response;

use super::CAPACITY_REFERENCE;
use super::individual_query::{EndIndividual, RequestIndividual};
use super::notification_text::append_name;
use super::object_child::{children_method, copy_children, names_object};

const MAXIMUM_PENDING: usize = 16;
const MAXIMUM_VISITED: usize = 24;

type Path = TextFixed<CAPACITY_REFERENCE>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Children,
    States,
    Role,
    Name,
}

// What the row walk does after one reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Continue(Step),
    NextNode,
}

/// Keeps the bounded walk of one row while the application answers.
pub struct RequestRowLabels {
    request: RequestIndividual,
    sender: Path,
    current: Path,
    pending: [Path; MAXIMUM_PENDING],
    length: usize,
    visited: usize,
    step: Step,
}

impl RequestRowLabels {
    /// Reserve the storage of one walk.
    #[must_use]
    pub fn new_item() -> Self {
        Self {
            request: RequestIndividual::new_item(),
            sender: Path::new_item(),
            current: Path::new_item(),
            pending: [Path::new_item(); MAXIMUM_PENDING],
            length: 0,
            visited: 0,
            step: Step::Children,
        }
    }

    // Take the next node in document order.
    fn next_node(&mut self) -> bool {
        if self.visited == MAXIMUM_VISITED {
            return false;
        }
        let Some(last) = self.length.checked_sub(1) else {
            return false;
        };
        self.current = self.pending[last];
        self.length = last;
        self.visited += 1;
        true
    }

    // Stack the children so that the first one is taken first.
    fn stack_children(&mut self, paths: &[Path]) {
        let count = paths.iter().take_while(|path| !path.is_empty()).count();
        for path in paths[..count].iter().rev() {
            if self.length < MAXIMUM_PENDING {
                self.pending[self.length] = *path;
                self.length += 1;
            }
        }
    }
}

impl ServiceMirror {
    /// Ask for the children of a row without a name.
    ///
    /// # Errors
    /// The application left or the bus rejected the request.
    pub fn start_row_labels(
        &mut self,
        pending: &mut RequestRowLabels,
        row: ReferenceObject<'_>,
    ) -> Result<bool, ErrorService> {
        self.cancel_row_labels(pending);
        pending.sender.clear();
        pending.current.clear();
        let _ = pending.sender.write_str(row.sender);
        let _ = pending.current.write_str(row.file_path);
        pending.length = 0;
        pending.visited = 0;
        if pending.sender.trimmed() || pending.current.trimmed() || !names_object(row.file_path) {
            return Ok(false);
        }
        self.send_row_step(pending, Step::Children)?;
        Ok(true)
    }

    /// Collect one reply and send the next request. Returns whether the walk ended.
    ///
    /// # Errors
    /// The bus closed or rejected the next request.
    pub fn advance_row_labels<const N: usize>(
        &mut self,
        pending: &mut RequestRowLabels,
        text: &mut TextFixed<N>,
    ) -> Result<bool, ErrorService> {
        let Some(outcome) = self.collect_row_step(pending, text)? else {
            return Ok(false);
        };
        let step = match outcome {
            Outcome::Continue(step) => step,
            Outcome::NextNode if pending.next_node() => Step::States,
            Outcome::NextNode => return Ok(true),
        };
        self.send_row_step(pending, step)?;
        Ok(false)
    }

    /// Drop the walk when another object takes the focus.
    pub fn cancel_row_labels(&mut self, pending: &mut RequestRowLabels) {
        self.cancel_individual(&mut pending.request);
    }

    // Send a single request per turn.
    fn send_row_step(
        &mut self,
        pending: &mut RequestRowLabels,
        step: Step,
    ) -> Result<(), ErrorService> {
        pending.step = step;
        let bus = pending.sender.as_str();
        let file_path = pending.current.as_str();
        let query = match step {
            Step::Children => {
                let node = ReferenceObject {
                    sender: bus,
                    file_path,
                };
                return self.send_individual(&mut pending.request, node, children_method());
            }
            Step::States => Query::States,
            Step::Role => Query::Role,
            Step::Name => Query::TokenName,
        };
        self.start_individual(&mut pending.request, bus, file_path, query)
    }

    // Read the reply that belongs to the step in flight.
    fn collect_row_step<const N: usize>(
        &mut self,
        pending: &mut RequestRowLabels,
        text: &mut TextFixed<N>,
    ) -> Result<Option<Outcome>, ErrorService> {
        let step = pending.step;
        let mut children = [Path::new_item(); MAXIMUM_PENDING];
        let sender = pending.sender.as_str();
        let end = self.advance_individual(&mut pending.request, |message| match step {
            Step::States => after_states(message),
            Step::Role => after_role(message),
            Step::Name => {
                append_name(message, text);
                Outcome::NextNode
            }
            Step::Children => {
                let _ = copy_children(message, sender, &mut children);
                Outcome::NextNode
            }
        })?;
        pending.stack_children(&children);
        Ok(match end {
            EndIndividual::InProgress => None,
            EndIndividual::Response(outcome) => Some(outcome),
            EndIndividual::Unsuccessful => Some(Outcome::NextNode),
        })
    }
}

// Skip the parts of the row that the application hides.
fn after_states(message: &MessageText<'_>) -> Outcome {
    if set_from_response(message).is_some_and(|states| states.includes(State::Visible)) {
        Outcome::Continue(Step::Role)
    } else {
        Outcome::NextNode
    }
}

// Read labels, enter layout containers and leave the controls out.
fn after_role(message: &MessageText<'_>) -> Outcome {
    let Some(Ok(Amount::U32(role))) = message.input_values().next() else {
        return Outcome::NextNode;
    };
    match Role::from_value(role) {
        Role::Caption | Role::TextStatic => Outcome::Continue(Step::Name),
        Role::Panel | Role::Padding | Role::ObjectGroup | Role::Section => {
            Outcome::Continue(Step::Children)
        }
        _ => Outcome::NextNode,
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn path(text: &str) -> Path {
        let mut path = Path::new_item();
        let _ = path.write_str(text);
        path
    }

    // Nested labels are read before the following sibling.
    #[test]
    fn walks_in_document_order() {
        let mut row = RequestRowLabels::new_item();
        row.stack_children(&[path("/box"), path("/last"), Path::new_item()]);
        assert!(row.next_node());
        assert_eq!(row.current.as_str(), "/box");
        row.stack_children(&[path("/first"), path("/second")]);
        for expected in ["/first", "/second", "/last"] {
            assert!(row.next_node());
            assert_eq!(row.current.as_str(), expected);
        }
        assert!(!row.next_node());
    }

    // A row with endless children cannot hold the focus.
    #[test]
    fn stops_at_the_node_limit() {
        let mut row = RequestRowLabels::new_item();
        let mut nodes = 0;
        loop {
            row.stack_children(&[path("/again")]);
            if !row.next_node() {
                break;
            }
            nodes += 1;
        }
        assert_eq!(nodes, MAXIMUM_VISITED);
    }
}
