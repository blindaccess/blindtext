//! Asynchronous query of a reading flow link.

use application_layer::queries::{FlowQueries, QueryRefusal, Search};
use domain::{DirectionStream, ReferenceObject, TextFixed};
use infrastructure_dbus::{Amount, List, MessageText};

use crate::batch::{Query, reference};
use crate::service::ServiceMirror;

use super::individual_query::{EndIndividual, RequestIndividual, only_value};
use super::logical_parent::group_relation;

/// Reusable storage for a flow query.
pub struct RequestStream {
    individual: RequestIndividual,
    bearing: DirectionStream,
}

impl Default for RequestStream {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestStream {
    /// Creates an empty request.
    #[must_use]
    pub fn new() -> Self {
        Self {
            individual: RequestIndividual::new(),
            bearing: DirectionStream::Forward,
        }
    }
}

impl FlowQueries for ServiceMirror {
    type Question = RequestStream;

    fn start_stream(
        &mut self,
        request: &mut RequestStream,
        accessible_object: ReferenceObject<'_>,
        bearing: DirectionStream,
    ) -> Result<(), QueryRefusal> {
        request.bearing = bearing;
        self.start_individual(
            &mut request.individual,
            accessible_object.sender,
            accessible_object.file_path,
            Query::Relations,
        )
    }

    fn advance_stream<const B: usize, const R: usize>(
        &mut self,
        request: &mut RequestStream,
        bus: &mut TextFixed<B>,
        file_path: &mut TextFixed<R>,
    ) -> Result<Search, QueryRefusal> {
        let bearing = request.bearing;
        self.advance_stream_with(request, |correspondence| {
            copy_stream(correspondence, bearing, bus, file_path)
        })
    }

    fn confirm_stream_from(
        &mut self,
        request: &mut RequestStream,
        origin_state: ReferenceObject<'_>,
    ) -> Result<Search, QueryRefusal> {
        self.advance_stream_with(request, |correspondence| {
            match read_stream_with(correspondence, DirectionStream::Back, |destination| {
                destination == origin_state
            }) {
                Some(DestinationOfStream::Link(_)) => Search::Found,
                Some(DestinationOfStream::WithoutLink) => Search::Nothing,
                None => Search::Unavailable,
            }
        })
    }

    fn confirm_label_of(
        &mut self,
        request: &mut RequestStream,
        destination: ReferenceObject<'_>,
    ) -> Result<Search, QueryRefusal> {
        self.advance_stream_with(request, |correspondence| {
            match read_relation_with(correspondence, domain::Relation::LabelOf, |r| {
                r == destination
            }) {
                Some(DestinationOfStream::Link(_)) => Search::Found,
                Some(DestinationOfStream::WithoutLink) => Search::Nothing,
                None => Search::Unavailable,
            }
        })
    }

    fn cancel_stream(&mut self, request: &mut RequestStream) {
        self.cancel_individual(&mut request.individual);
    }
}

impl ServiceMirror {
    fn advance_stream_with(
        &mut self,
        request: &mut RequestStream,
        read_from: impl FnMut(&MessageText<'_>) -> Search,
    ) -> Result<Search, QueryRefusal> {
        let end_point = self.advance_individual(&mut request.individual, read_from)?;
        Ok(match end_point {
            EndIndividual::InProgress => Search::Pending,
            EndIndividual::Response(current_status) => current_status,
            EndIndividual::Unsuccessful => Search::Unavailable,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DestinationOfStream<'a> {
    WithoutLink,
    Link(ReferenceObject<'a>),
}

fn copy_stream<const B: usize, const R: usize>(
    correspondence: &MessageText<'_>,
    bearing: DirectionStream,
    bus: &mut TextFixed<B>,
    file_path: &mut TextFixed<R>,
) -> Search {
    match read_stream(correspondence, bearing) {
        None => Search::Unavailable,
        Some(DestinationOfStream::WithoutLink) => Search::Nothing,
        Some(DestinationOfStream::Link(ReferenceObject {
            sender: object_name,
            file_path: pathway,
        })) => {
            if object_name.len() > B || pathway.len() > R {
                return Search::Unavailable;
            }
            bus.clear();
            file_path.clear();
            let _ = std::fmt::Write::write_str(bus, object_name);
            let _ = std::fmt::Write::write_str(file_path, pathway);
            Search::Found
        }
    }
}

// The provider's order breaks ties among multiple targets; skipping empty or null references allows
// using a valid alternative without inventing an order between them.
fn read_stream<'a>(
    correspondence: &'a MessageText<'_>,
    bearing: DirectionStream,
) -> Option<DestinationOfStream<'a>> {
    read_stream_with(correspondence, bearing, |_| true)
}

fn read_stream_with<'a>(
    correspondence: &'a MessageText<'_>,
    bearing: DirectionStream,
    coincides: impl FnMut(ReferenceObject<'a>) -> bool,
) -> Option<DestinationOfStream<'a>> {
    read_relation_with(correspondence, bearing.relation(), coincides)
}

fn read_relation_with<'a>(
    correspondence: &'a MessageText<'_>,
    relation_sought: domain::Relation,
    mut coincides: impl FnMut(ReferenceObject<'a>) -> bool,
) -> Option<DestinationOfStream<'a>> {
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
    for relation in relations {
        let (value_type, destinations) = group_relation(relation.ok()?)?;
        if value_type != relation_sought.input_value() {
            continue;
        }
        if let DestinationOfStream::Link(destination) =
            first_destination(destinations, &mut coincides)?
        {
            return Some(DestinationOfStream::Link(destination));
        }
    }
    Some(DestinationOfStream::WithoutLink)
}

fn first_destination<'a>(
    destinations: List<'a>,
    coincides: &mut impl FnMut(ReferenceObject<'a>) -> bool,
) -> Option<DestinationOfStream<'a>> {
    for destination in destinations {
        let (bus, file_path) = reference(destination.ok()?)?;
        let reference = ReferenceObject {
            sender: bus,
            file_path,
        };
        if !bus.is_empty() && file_path != "/org/a11y/atspi/null" && coincides(reference) {
            return Some(DestinationOfStream::Link(reference));
        }
    }
    Some(DestinationOfStream::WithoutLink)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use std::fmt::Write as _;

    use super::super::individual_query::test_suite::response_relations;
    use super::*;

    #[test]
    fn selects_first_valid_reference_by_direction() {
        let bytes = response_relations(&[
            (
                10,
                &[
                    ("", "/a"),
                    (":1.2", "/org/a11y/atspi/null"),
                    (":1.3", "/b"),
                    (":1.4", "/c"),
                ],
            ),
            (11, &[(":1.5", "/d")]),
        ]);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(
            read_stream(&correspondence, DirectionStream::Forward),
            Some(DestinationOfStream::Link(ReferenceObject {
                sender: ":1.3",
                file_path: "/b",
            }))
        );
        assert_eq!(
            read_stream(&correspondence, DirectionStream::Back),
            Some(DestinationOfStream::Link(ReferenceObject {
                sender: ":1.5",
                file_path: "/d",
            }))
        );
        let bytes = response_relations(&[(10, &[("", "/a")])]);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        assert_eq!(
            read_stream(&correspondence, DirectionStream::Forward),
            Some(DestinationOfStream::WithoutLink)
        );
    }

    #[test]
    fn confirms_complete_source_even_when_it_arrives_later() {
        let bytes = response_relations(&[(11, &[(":1.3", "/a"), (":1.2", "/a")])]);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let origin_state = ReferenceObject {
            sender: ":1.2",
            file_path: "/a",
        };
        let other_item = ReferenceObject {
            sender: ":1.2",
            file_path: "/b",
        };
        assert_eq!(
            read_stream_with(
                &correspondence,
                DirectionStream::Back,
                |destination| destination == origin_state
            ),
            Some(DestinationOfStream::Link(origin_state))
        );
        assert_eq!(
            read_stream_with(
                &correspondence,
                DirectionStream::Back,
                |destination| destination == other_item
            ),
            Some(DestinationOfStream::WithoutLink)
        );
    }

    // Copies the destination over outputs that already hold something.
    fn copy_over<const B: usize, const R: usize>(path: &str) -> (Search, String, String) {
        let bytes = response_relations(&[(10, &[(":1.123", path)])]);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let mut bus = TextFixed::<B>::new();
        let mut file_path = TextFixed::<R>::new();
        bus.write_str("b").unwrap();
        file_path.write_str("p").unwrap();
        let bearing = DirectionStream::Forward;
        let found = copy_stream(&correspondence, bearing, &mut bus, &mut file_path);
        (
            found,
            bus.as_str().to_owned(),
            file_path.as_str().to_owned(),
        )
    }

    #[test]
    fn does_not_truncate_or_modify_output_when_too_small() {
        let kept = (Search::Unavailable, "b".to_owned(), "p".to_owned());
        // only the bus is too long, then only the path
        assert_eq!(copy_over::<3, 64>("/a"), kept);
        assert_eq!(copy_over::<16, 3>("/abc"), kept);
        let copied = (Search::Found, ":1.123".to_owned(), "/abc".to_owned());
        assert_eq!(copy_over::<6, 4>("/abc"), copied);
    }
}
