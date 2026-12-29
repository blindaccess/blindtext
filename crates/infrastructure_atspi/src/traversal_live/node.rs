//! reads one node of the live tree (f08.002, decision 0067).
//!
//! first the card is queried: role and states; only afterwards are the children requested, if it is
//! safe. Qt and applications of unknown toolkit are not sent `GetAll`, because Qt 6.8 reads out of
//! range and the application crashes.

use std::time::{Duration, Instant};

use infrastructure_dbus::{Amount, EndRequest, ErrorCable, MessageText};

use super::{Reading, ReferenceLive, TokenLive};
use crate::access_path::read_children;
use crate::batch::{ArgumentsBatch, ModeToken, QUERIES_OF_PLAN, Query};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE, METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_CHILDREN,
};
use crate::session::{ErrorSession, RequestBatch, SessionBus};
use crate::states::set_from_response;
use crate::traversal_live::queries_of_node;

/// initial requests: up to four for the card, role and states.
const REQUESTS_OF_NODE: usize = 6;
/// card properties when requested one at a time.
const AMOUNT_PROPERTIES: usize = 4;

/// reads card, role and states; queries children only if the states allow it. a request that
/// expired gives [`Reading::WithoutResponse`]; one with a remote or unreadable error leaves the
/// datum at `None` and marks `with_error`.
///
/// # Errors
/// the bus loop closed or a request could not be built.
pub fn read_node(
    session: &mut SessionBus,
    node: &ReferenceLive,
    deadline: Duration,
    operation_mode: ModeToken,
) -> Result<Reading, ErrorSession> {
    let startup_state = Instant::now();
    let file_path = node.file_path.as_bytes();
    let mut requests = [request(node, file_path, Query::Role); REQUESTS_OF_NODE];
    let quantity = fill_requests(node, file_path, operation_mode, &mut requests);
    let mut index_card = TokenLive::default();
    let summary = session.call_batch(
        &requests[..quantity],
        deadline,
        |item_position, end_point, correspondence| {
            let fetched_value = match (end_point, correspondence) {
                (EndRequest::Response, Ok(correspondence)) => apply(
                    item_position,
                    correspondence,
                    &mut index_card,
                    operation_mode,
                ),
                _ => false,
            };
            index_card.with_error |= !fetched_value;
        },
    )?;
    if summary.expired_items > 0 {
        return Ok(Reading::WithoutResponse);
    }
    // a request that did not even answer (closed connection) also left no datum
    index_card.with_error |= summary.failed_items > 0;
    if crate::states::can_request_children(index_card.states) {
        let remaining = deadline.saturating_sub(startup_state.elapsed());
        if remaining.is_zero()
            || !query_children(session, node, file_path, remaining, &mut index_card)?
        {
            return Ok(Reading::WithoutResponse);
        }
    }
    Ok(Reading::EntryRecord(index_card))
}

fn query_children(
    session: &mut SessionBus,
    node: &ReferenceLive,
    file_path: &[u8],
    deadline: Duration,
    index_card: &mut TokenLive,
) -> Result<bool, ErrorSession> {
    let requests = [request_children(node, file_path)];
    let summary = session.call_batch(&requests, deadline, |_, end_point, correspondence| {
        let fetched_value = match (end_point, correspondence) {
            (EndRequest::Response, Ok(correspondence)) => {
                read_references(correspondence, index_card)
            }
            _ => false,
        };
        index_card.with_error |= !fetched_value;
    })?;
    index_card.with_error |= summary.failed_items > 0;
    index_card.children_failed = index_card.children.is_none();
    Ok(summary.expired_items == 0)
}

/// requests of the node in order: the card according to the mode, the role and the states. returns
/// how many there are.
fn fill_requests<'a>(
    node: &'a ReferenceLive,
    file_path: &'a [u8],
    operation_mode: ModeToken,
    destination: &mut [RequestBatch<'a>; REQUESTS_OF_NODE],
) -> usize {
    let mut queries = [Query::Role; QUERIES_OF_PLAN];
    let quantity = queries_of_node(operation_mode, &mut queries);
    let mut placed = 0;
    for search_query in &queries[..quantity] {
        if let Some(gap) = destination.get_mut(placed) {
            *gap = request(node, file_path, *search_query);
            placed += 1;
        }
    }
    placed
}

/// the children request, which is not a query of the plan.
fn request_children<'a>(node: &'a ReferenceLive, file_path: &'a [u8]) -> RequestBatch<'a> {
    RequestBatch {
        destination: Some(node.bus.as_str()),
        file_path,
        interface: INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE,
        member: METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_CHILDREN,
        call_arguments: ArgumentsBatch::NothingSelected,
    }
}

fn request<'a>(
    node: &'a ReferenceLive,
    file_path: &'a [u8],
    search_query: Query,
) -> RequestBatch<'a> {
    RequestBatch {
        destination: Some(node.bus.as_str()),
        file_path,
        interface: search_query.interface(),
        member: search_query.member(),
        call_arguments: search_query.call_arguments(),
    }
}

/// stores the `item_position` reply of the batch in the card. `false` if it could not be read.
fn apply(
    item_position: usize,
    correspondence: &MessageText<'_>,
    index_card: &mut TokenLive,
    operation_mode: ModeToken,
) -> bool {
    let after_the_token = match operation_mode {
        ModeToken::GetAll if item_position == 0 => {
            return read_token(correspondence, index_card).is_ok();
        }
        ModeToken::GetAll => item_position - 1,
        ModeToken::PerProperties if item_position < AMOUNT_PROPERTIES => {
            return read_property(item_position, correspondence, index_card).is_ok();
        }
        ModeToken::PerProperties => item_position - AMOUNT_PROPERTIES,
    };
    match after_the_token {
        0 => read_role(correspondence, index_card),
        1 => read_states(correspondence, index_card),
        _ => false,
    }
}

/// the role from `GetRole`.
fn read_role(correspondence: &MessageText<'_>, index_card: &mut TokenLive) -> bool {
    match correspondence.input_values().next() {
        Some(Ok(Amount::U32(role))) => {
            index_card.role = Some(role);
            true
        }
        _ => false,
    }
}

/// the states from `GetState`.
fn read_states(correspondence: &MessageText<'_>, index_card: &mut TokenLive) -> bool {
    let Some(states) = set_from_response(correspondence) else {
        return false;
    };
    index_card.states = Some(states);
    true
}

/// the children from `GetChildren`, as live-tree references.
fn read_references(correspondence: &MessageText<'_>, index_card: &mut TokenLive) -> bool {
    read_children(correspondence).is_ok_and(|children| {
        index_card.children = Some(
            children
                .into_iter()
                .map(|child| ReferenceLive {
                    bus: child.sender,
                    file_path: child.file_path,
                })
                .collect(),
        );
        true
    })
}

/// `GetAll` of `Accessible`: name and number of children.
fn read_token(
    correspondence: &MessageText<'_>,
    index_card: &mut TokenLive,
) -> Result<(), ErrorCable> {
    let Some(input_value) = correspondence.input_values().next() else {
        return Err(ErrorCable::TypeUnexpected {
            anticipated: b'a',
            source_code: b'?',
        });
    };
    let Amount::Dictionary(entries) = input_value? else {
        return Err(ErrorCable::TypeUnexpected {
            anticipated: b'a',
            source_code: b'?',
        });
    };
    for input_entry in entries {
        let (Amount::StringValue(keycode), Amount::Alternative(variant)) = input_entry? else {
            continue;
        };
        match (keycode.spoken_text()?, variant.input_value()?) {
            ("Name", Amount::StringValue(spoken_text)) => {
                index_card.object_name = Some(spoken_text.spoken_text()?.to_owned());
            }
            ("ChildCount", Amount::I32(quantity)) => index_card.children_declared = Some(quantity),
            _ => {}
        }
    }
    Ok(())
}

/// a reply from `Properties.Get`: `Name` or `ChildCount`. the traversal uses neither the
/// description nor the parent.
fn read_property(
    what: usize,
    correspondence: &MessageText<'_>,
    index_card: &mut TokenLive,
) -> Result<(), ErrorCable> {
    let Some(input_value) = correspondence.input_values().next() else {
        return Err(ErrorCable::TypeUnexpected {
            anticipated: b'v',
            source_code: b'?',
        });
    };
    let Amount::Alternative(variant) = input_value? else {
        return Err(ErrorCable::TypeUnexpected {
            anticipated: b'v',
            source_code: b'?',
        });
    };
    match (what, variant.input_value()?) {
        (0, Amount::StringValue(spoken_text)) => {
            index_card.object_name = Some(spoken_text.spoken_text()?.to_owned());
        }
        (3, Amount::I32(quantity)) => index_card.children_declared = Some(quantity),
        _ => {}
    }
    Ok(())
}
