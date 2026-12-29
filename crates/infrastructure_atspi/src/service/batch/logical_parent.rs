//! Asynchronous and bounded query of the logical parent.

use domain::TextFixed;
use infrastructure_dbus::{Amount, List, MessageText};

use crate::batch::Query;
use crate::batch::reference;
use crate::input_event::ReferenceObject;
use crate::service::{ErrorService, ServiceMirror};

use super::individual_query::{EndIndividual, RequestIndividual, only_value};

/// State of a logical parent request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StateParentLogical {
    InProgress,
    WithoutParent,
    Found,
    Unsuccessful,
}

/// Reusable storage for an individual logical parent request.
pub struct RequestParentLogical(RequestIndividual);

impl Default for RequestParentLogical {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestParentLogical {
    /// Creates an empty request.
    #[must_use]
    pub fn new() -> Self {
        Self(RequestIndividual::new())
    }
}

impl ServiceMirror {
    /// Requests Accessible.GetRelationSet, without waiting for the reply. A previous request in the
    /// same storage is cancelled first.
    ///
    /// # Errors
    /// The application is not registered or the request could not be sent.
    pub fn start_parent_logical(
        &mut self,
        request: &mut RequestParentLogical,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<(), ErrorService> {
        self.start_individual(
            &mut request.0,
            accessible_object.sender,
            accessible_object.file_path,
            Query::Relations,
        )
    }

    /// Collects the parent without blocking; rejects references that do not fit completely.
    ///
    /// # Errors
    /// The connection loop was closed.
    pub fn advance_parent_logical<const B: usize, const R: usize>(
        &mut self,
        request: &mut RequestParentLogical,
        bus: &mut TextFixed<B>,
        file_path: &mut TextFixed<R>,
    ) -> Result<StateParentLogical, ErrorService> {
        let end_point = self.advance_individual(&mut request.0, |correspondence| {
            copy_parent(correspondence, bus, file_path)
        })?;
        Ok(match end_point {
            EndIndividual::InProgress => StateParentLogical::InProgress,
            EndIndividual::Response(current_status) => current_status,
            EndIndividual::Unsuccessful => StateParentLogical::Unsuccessful,
        })
    }

    /// Cancels the request and discards its later replies.
    pub fn cancel_parent_logical(&mut self, request: &mut RequestParentLogical) {
        self.cancel_individual(&mut request.0);
    }
}

enum ParentRead<'a> {
    Root,
    Destination(ReferenceObject<'a>),
}

fn copy_parent<const B: usize, const R: usize>(
    correspondence: &MessageText<'_>,
    bus: &mut TextFixed<B>,
    file_path: &mut TextFixed<R>,
) -> StateParentLogical {
    let (object_name, pathway) = match read_parent(correspondence) {
        Some(ParentRead::Root) => return StateParentLogical::WithoutParent,
        Some(ParentRead::Destination(reference)) => (reference.sender, reference.file_path),
        None => return StateParentLogical::Unsuccessful,
    };
    if object_name.len() > B || pathway.len() > R {
        return StateParentLogical::Unsuccessful;
    }
    bus.clear();
    file_path.clear();
    let _ = std::fmt::Write::write_str(bus, object_name);
    let _ = std::fmt::Write::write_str(file_path, pathway);
    StateParentLogical::Found
}

fn read_parent<'a>(correspondence: &'a MessageText<'_>) -> Option<ParentRead<'a>> {
    if correspondence
        .masthead()
        .data_fields
        .signature_body()
        .bytes()
        != b"a(ua(so))"
    {
        return None;
    }
    let Amount::List(relations) = only_value(correspondence)? else {
        return None;
    };
    let mut parent_node = None;
    for relation in relations {
        let (value_type, destinations) = group_relation(relation.ok()?)?;
        if value_type != domain::Relation::ChildLogicalOf.input_value() {
            continue;
        }
        if parent_node.is_some() {
            return None;
        }
        parent_node = Some(destination_unique(destinations)?);
    }
    Some(parent_node.map_or(ParentRead::Root, ParentRead::Destination))
}

pub(super) fn group_relation(input_value: Amount<'_>) -> Option<(u32, List<'_>)> {
    let Amount::Structure(mut data_fields) = input_value else {
        return None;
    };
    let (Amount::U32(value_type), Amount::List(destinations)) =
        (data_fields.next()?.ok()?, data_fields.next()?.ok()?)
    else {
        return None;
    };
    Some((value_type, destinations))
}

fn destination_unique(mut destinations: List<'_>) -> Option<ReferenceObject<'_>> {
    let (bus, file_path) = reference(destinations.next()?.ok()?)?;
    (!bus.is_empty() && file_path != "/org/a11y/atspi/null" && destinations.next().is_none())
        .then_some(ReferenceObject {
            sender: bus,
            file_path,
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::super::individual_query::test_suite::response_relations;
    use super::*;

    fn read_from(
        groups: &[(u32, &[(&str, &str)])],
    ) -> (StateParentLogical, TextFixed<16>, TextFixed<64>) {
        let bytes = response_relations(groups);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let mut bus = TextFixed::new();
        let mut file_path = TextFixed::new();
        (
            copy_parent(&correspondence, &mut bus, &mut file_path),
            bus,
            file_path,
        )
    }

    #[test]
    fn distinguishes_absence_from_single_parent() {
        assert_eq!(read_from(&[]).0, StateParentLogical::WithoutParent);
        assert_eq!(
            read_from(&[(8, &[(":1.2", "/otro")])]).0,
            StateParentLogical::WithoutParent
        );
        let (current_status, bus, file_path) = read_from(&[(7, &[(":1.2", "/padre")])]);
        assert_eq!(current_status, StateParentLogical::Found);
        assert_eq!((bus.as_str(), file_path.as_str()), (":1.2", "/padre"));
    }

    #[test]
    fn rejects_null_ambiguous_and_duplicate_parent() {
        assert_eq!(
            read_from(&[(7, &[("", "/padre")])]).0,
            StateParentLogical::Unsuccessful
        );
        assert_eq!(
            read_from(&[(7, &[(":1.2", "/org/a11y/atspi/null")])]).0,
            StateParentLogical::Unsuccessful
        );
        assert_eq!(
            read_from(&[(7, &[(":1.2", "/a"), (":1.2", "/b")])]).0,
            StateParentLogical::Unsuccessful
        );
        assert_eq!(
            read_from(&[(7, &[]), (7, &[])]).0,
            StateParentLogical::Unsuccessful
        );
    }

    #[test]
    fn rejects_reference_that_does_not_fit() {
        let bytes = response_relations(&[(7, &[(":1.123", "/padre")])]);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let mut bus = TextFixed::<3>::new();
        let mut file_path = TextFixed::<64>::new();
        assert_eq!(
            copy_parent(&correspondence, &mut bus, &mut file_path),
            StateParentLogical::Unsuccessful
        );
        assert!(bus.is_empty());
    }
}
