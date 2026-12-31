//! Reads the visible labels inside a list row that has no name of its own.

use application_layer::queries::{AskedRowLabels, QueryRefusal, RowLabelQueries};
use std::fmt::Write as _;

use accessible_mirror::Question;
use domain::{ReferenceObject, Role, State, TextFixed, object_current};
use infrastructure_dbus::MessageText;

use crate::batch::Query;
use crate::service::ServiceMirror;
use crate::states::set_from_response;

use super::CAPACITY_REFERENCE;
use super::individual_query::{EndIndividual, RequestIndividual, read_role};
use super::notification_text::append_name;
use super::object_child::{children_method, copy_children, names_object};

const MAXIMUM_VISITED: usize = 24;
// All that can still be visited.
const MAXIMUM_PENDING: usize = MAXIMUM_VISITED;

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
    answers: u32,
    /// Some part of the row was not read.
    is_cut: bool,
    /// The labels and the containers that were read, with the question that gave their role.
    read: [(Question, Path); MAXIMUM_VISITED],
}

impl Default for RequestRowLabels {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestRowLabels {
    /// Reserve the storage of one walk.
    #[must_use]
    pub fn new() -> Self {
        Self {
            request: RequestIndividual::new(),
            sender: Path::new(),
            current: Path::new(),
            pending: [Path::new(); MAXIMUM_PENDING],
            length: 0,
            visited: 0,
            step: Step::Children,
            answers: 0,
            is_cut: false,
            read: [(Question::default(), Path::new()); MAXIMUM_VISITED],
        }
    }

    // Keep the node whose role lets its name or its children be read.
    fn note_role(&mut self) {
        if let Some(place) = self
            .visited
            .checked_sub(1)
            .and_then(|last| self.read.get_mut(last))
        {
            *place = (self.request.question, self.current);
        }
    }

    // Take the next node in document order.
    fn next_node(&mut self) -> bool {
        if self.visited == MAXIMUM_VISITED {
            self.is_cut |= self.length > 0;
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

    // Stack the children so that the first one is taken first. Without room, the last ones stay out.
    fn stack_children(&mut self, paths: &[Path]) {
        let count = paths.iter().take_while(|path| !path.is_empty()).count();
        let room = count.min(MAXIMUM_PENDING - self.length);
        self.is_cut |= room < count;
        for path in paths[..room].iter().rev() {
            self.pending[self.length] = *path;
            self.length += 1;
        }
    }
}

impl AskedRowLabels for RequestRowLabels {
    fn answers(&self) -> u32 {
        self.answers
    }
}

impl RowLabelQueries for ServiceMirror {
    type Question = RequestRowLabels;

    fn start_row_labels(
        &mut self,
        pending: &mut RequestRowLabels,
        row: ReferenceObject<'_>,
    ) -> Result<bool, QueryRefusal> {
        self.cancel_row_labels(pending);
        pending.sender.clear();
        pending.current.clear();
        let _ = pending.sender.write_str(row.sender);
        let _ = pending.current.write_str(row.path);
        pending.length = 0;
        pending.visited = 0;
        pending.is_cut = false;
        pending.read.fill((Question::default(), Path::new()));
        if pending.sender.trimmed() || pending.current.trimmed() || !names_object(row.path) {
            return Ok(false);
        }
        self.send_row_step(pending, Step::Children)?;
        Ok(true)
    }

    fn advance_row_labels<const N: usize>(
        &mut self,
        pending: &mut RequestRowLabels,
        text: &mut TextFixed<N>,
    ) -> Result<bool, QueryRefusal> {
        let Some(outcome) = self.collect_row_step(pending, text)? else {
            return Ok(false);
        };
        pending.answers = pending.answers.wrapping_add(1);
        // The words of a part that is now a password cannot be told apart from the others.
        if self.row_became_private(pending) {
            text.clear();
            return Ok(true);
        }
        let step = match outcome {
            Outcome::Continue(step) => step,
            Outcome::NextNode if pending.next_node() => Step::States,
            Outcome::NextNode => {
                if pending.is_cut {
                    text.note_missing();
                }
                return Ok(true);
            }
        };
        self.send_row_step(pending, step)?;
        Ok(false)
    }

    fn row_became_private(&self, pending: &RequestRowLabels) -> bool {
        let bus = pending.sender.as_str();
        pending.read[..pending.visited]
            .iter()
            .filter(|(_, path)| !path.is_empty())
            .any(|(question, path)| self.mirror.took_private_role(*question, bus, path.as_str()))
    }

    fn cancel_row_labels(&mut self, pending: &mut RequestRowLabels) {
        self.cancel_individual(&mut pending.request);
    }
}

impl ServiceMirror {
    // Send a single request per turn.
    fn send_row_step(
        &mut self,
        pending: &mut RequestRowLabels,
        step: Step,
    ) -> Result<(), QueryRefusal> {
        pending.step = step;
        let bus = pending.sender.as_str();
        let path = pending.current.as_str();
        let query = match step {
            Step::Children => {
                let node = ReferenceObject { sender: bus, path };
                return self.send_individual(&mut pending.request, node, children_method());
            }
            Step::States => Query::States,
            Step::Role => {
                let node = ReferenceObject { sender: bus, path };
                return self.start_kept_individual(&mut pending.request, node, Query::Role);
            }
            Step::Name => Query::TokenName,
        };
        self.start_individual(&mut pending.request, bus, path, query)
    }

    // Read the reply that belongs to the step in flight.
    fn collect_row_step<const N: usize>(
        &mut self,
        pending: &mut RequestRowLabels,
        text: &mut TextFixed<N>,
    ) -> Result<Option<Outcome>, QueryRefusal> {
        let step = pending.step;
        let mut children = [Path::new(); MAXIMUM_PENDING];
        let sender = pending.sender.as_str();
        let mut is_cut = false;
        let end = self.advance_individual(&mut pending.request, |message| match step {
            Step::States | Step::Role => {
                let next = if step == Step::Role {
                    after_role(message)
                } else {
                    after_states(message)
                };
                is_cut = next.is_none();
                next.unwrap_or(Outcome::NextNode)
            }
            Step::Name => {
                is_cut = !append_name(message, text);
                Outcome::NextNode
            }
            Step::Children => {
                is_cut = copy_children(message, sender, &mut children)
                    .is_none_or(|copied| !copied.is_whole());
                Outcome::NextNode
            }
        })?;
        pending.is_cut |= is_cut || matches!(end, EndIndividual::Unsuccessful);
        pending.stack_children(&children);
        // a control that was private from the start gave no text
        if matches!(end, EndIndividual::Response(Outcome::Continue(_))) && step == Step::Role {
            pending.note_role();
        }
        Ok(match end {
            EndIndividual::InProgress => None,
            EndIndividual::Response(outcome) => Some(outcome),
            EndIndividual::Unsuccessful => Some(Outcome::NextNode),
        })
    }
}

// Skip the parts of the row that the application hides. An answer that cannot be read says nothing, nor
// one of a part that the application itself says is out of date.
fn after_states(message: &MessageText<'_>) -> Option<Outcome> {
    let states = set_from_response(message).filter(|states| object_current(*states))?;
    Some(if states.includes(State::Visible) {
        Outcome::Continue(Step::Role)
    } else {
        Outcome::NextNode
    })
}

// Read labels, enter layout containers and leave the controls out.
fn after_role(message: &MessageText<'_>) -> Option<Outcome> {
    Some(match read_role(message)? {
        Role::Caption | Role::TextStatic => Outcome::Continue(Step::Name),
        Role::Panel | Role::Padding | Role::ObjectGroup | Role::Section => {
            Outcome::Continue(Step::Children)
        }
        _ => Outcome::NextNode,
    })
}

#[cfg(test)]
mod test_suite {
    use infrastructure_dbus::TypeUnique;

    use super::super::individual_query::test_suite::answer;
    use super::*;

    fn path(text: &str) -> Path {
        let mut path = Path::new();
        let _ = path.write_str(text);
        path
    }

    // An answer of another type does not say that a label is hidden, or that it is something else.
    #[test]
    fn a_part_that_cannot_be_read_is_not_a_hidden_one() {
        let text = answer("s", None, |body| body.write_string("29").unwrap());
        let message = MessageText::decode_message(&text).unwrap();
        assert!(after_role(&message).is_none() && after_states(&message).is_none());
        let button = Role::ControlButton.number();
        let button = answer("u", None, |body| body.write_u32(button).unwrap());
        let message = MessageText::decode_message(&button).unwrap();
        assert!(matches!(after_role(&message), Some(Outcome::NextNode)));
    }

    // A label that is out of date does not name the row, and the row tells that something is missing.
    #[test]
    fn a_label_out_of_date_is_not_read() {
        let states = |states: &[State]| {
            let bits = states
                .iter()
                .fold(0_u64, |all, state| all | 1 << *state as u8);
            answer("au", None, |body| {
                let list = body.open_list(TypeUnique::new(b"u").unwrap()).unwrap();
                for half in [bits & 0xFFFF_FFFF, bits >> 32] {
                    body.write_u32(u32::try_from(half).unwrap()).unwrap();
                }
                body.close_list(list).unwrap();
            })
        };
        let after = |bytes: &[u8]| after_states(&MessageText::decode_message(bytes).unwrap());
        let shown = after(&states(&[State::Visible]));
        assert!(matches!(shown, Some(Outcome::Continue(Step::Role))));
        for old in [State::Stale, State::Obsolete] {
            assert!(after(&states(&[State::Visible, old])).is_none());
        }
        assert!(matches!(after(&states(&[])), Some(Outcome::NextNode)));
    }

    // Nested labels are read before the following sibling.
    #[test]
    fn walks_in_document_order() {
        let mut row = RequestRowLabels::new();
        row.stack_children(&[path("/box"), path("/last"), Path::new()]);
        assert!(row.next_node());
        assert_eq!(row.current.as_str(), "/box");
        row.stack_children(&[path("/first"), path("/second")]);
        for expected in ["/first", "/second", "/last"] {
            assert!(row.next_node());
            assert_eq!(row.current.as_str(), expected);
        }
        assert!(!row.next_node());
    }

    // The first label says which row it is, and it is not the one left out.
    #[test]
    fn a_full_stack_keeps_the_first_labels() {
        let mut row = RequestRowLabels::new();
        let siblings: Vec<_> = (0..MAXIMUM_PENDING - 1).map(|_| path("/last")).collect();
        row.stack_children(&siblings);
        row.stack_children(&[path("/first"), path("/second")]);
        assert!(row.next_node());
        assert_eq!(row.current.as_str(), "/first");
    }

    // A row with endless children cannot hold the focus.
    #[test]
    fn stops_at_the_node_limit() {
        let mut row = RequestRowLabels::new();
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
