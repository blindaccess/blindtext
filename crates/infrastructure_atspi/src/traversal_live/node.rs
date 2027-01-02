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
/// places of the name and the number of children among them.
const PROPERTY_NAME: usize = 0;
const PROPERTY_CHILD_COUNT: usize = 3;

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
    let path = node.path.as_bytes();
    let mut requests = [request(node, path, Query::Role); REQUESTS_OF_NODE];
    let quantity = fill_requests(node, path, operation_mode, &mut requests);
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
    if accessible_mirror::can_request_children(index_card.states) {
        let remaining = deadline.saturating_sub(startup_state.elapsed());
        if remaining.is_zero() || !query_children(session, node, path, remaining, &mut index_card)?
        {
            return Ok(Reading::WithoutResponse);
        }
    }
    Ok(Reading::EntryRecord(index_card))
}

fn query_children(
    session: &mut SessionBus,
    node: &ReferenceLive,
    path: &[u8],
    deadline: Duration,
    index_card: &mut TokenLive,
) -> Result<bool, ErrorSession> {
    let requests = [request_children(node, path)];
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
    path: &'a [u8],
    operation_mode: ModeToken,
    destination: &mut [RequestBatch<'a>; REQUESTS_OF_NODE],
) -> usize {
    let mut queries = [Query::Role; QUERIES_OF_PLAN];
    let quantity = queries_of_node(operation_mode, &mut queries);
    let mut placed = 0;
    for search_query in &queries[..quantity] {
        if let Some(gap) = destination.get_mut(placed) {
            *gap = request(node, path, *search_query);
            placed += 1;
        }
    }
    placed
}

/// the children request, which is not a query of the plan.
fn request_children<'a>(node: &'a ReferenceLive, path: &'a [u8]) -> RequestBatch<'a> {
    RequestBatch {
        destination: Some(node.bus.as_str()),
        path,
        interface: INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE,
        member: METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_CHILDREN,
        call_arguments: ArgumentsBatch::NothingSelected,
    }
}

fn request<'a>(node: &'a ReferenceLive, path: &'a [u8], search_query: Query) -> RequestBatch<'a> {
    RequestBatch {
        destination: Some(node.bus.as_str()),
        path,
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

/// the only value of a reply of this type. one with something after it is not the reply that was asked.
fn only_value<'a>(
    correspondence: &MessageText<'a>,
    signature: u8,
) -> Result<Amount<'a>, ErrorCable> {
    let declared = correspondence.masthead().data_fields.signature_body();
    let mut input_values = correspondence.input_values();
    match (input_values.next(), input_values.next()) {
        (Some(value), None) if declared.bytes() == [signature] => value,
        _ => Err(mistyped(signature)),
    }
}

/// the role from `GetRole`.
fn read_role(correspondence: &MessageText<'_>, index_card: &mut TokenLive) -> bool {
    match only_value(correspondence, b'u') {
        Ok(Amount::U32(role)) => {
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
                    path: child.path,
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
    let signature = correspondence.masthead().data_fields.signature_body();
    let mut input_values = correspondence.input_values();
    // a dictionary of other values, or with something after it, is not a card
    let (Some(value), None, b"a{sv}") =
        (input_values.next(), input_values.next(), signature.bytes())
    else {
        return Err(mistyped(b'a'));
    };
    let Amount::Dictionary(entries) = value? else {
        return Err(mistyped(b'a'));
    };
    let mut outcome = Ok(());
    for input_entry in entries {
        let (Amount::StringValue(keycode), Amount::Alternative(variant)) = input_entry? else {
            return Err(mistyped(b'v'));
        };
        let what = match keycode.text()? {
            "Name" => PROPERTY_NAME,
            "ChildCount" => PROPERTY_CHILD_COUNT,
            _ => continue,
        };
        // a mistyped property is an error, and the others are still read
        outcome = outcome.and(store_property(what, variant.value()?, index_card));
    }
    outcome
}

/// stores a property that the traversal shows; a value of another type is an error.
fn store_property(
    what: usize,
    value: Amount<'_>,
    index_card: &mut TokenLive,
) -> Result<(), ErrorCable> {
    match (what, value) {
        (PROPERTY_NAME, Amount::StringValue(name)) => {
            index_card.object_name = Some(name.text()?.to_owned());
        }
        (PROPERTY_CHILD_COUNT, Amount::I32(quantity)) => {
            index_card.children_declared = Some(quantity);
        }
        (PROPERTY_NAME, _) => return Err(mistyped(b's')),
        (PROPERTY_CHILD_COUNT, _) => return Err(mistyped(b'i')),
        _ => {}
    }
    Ok(())
}

const fn mistyped(anticipated: u8) -> ErrorCable {
    ErrorCable::TypeUnexpected {
        anticipated,
        source_code: b'?',
    }
}

/// a reply from `Properties.Get`: `Name` or `ChildCount`. the traversal uses neither the
/// description nor the parent.
fn read_property(
    what: usize,
    correspondence: &MessageText<'_>,
    index_card: &mut TokenLive,
) -> Result<(), ErrorCable> {
    let Amount::Alternative(variant) = only_value(correspondence, b'v')? else {
        return Err(mistyped(b'v'));
    };
    store_property(what, variant.value()?, index_card)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use infrastructure_dbus::{
        DataFields, Flags, MethodSignature, OrderBytes, TypeMessage, TypeUnique, Writer,
        WriterMessage,
    };

    use super::*;

    // A reply with this signature and this body.
    fn returned(signature: &[u8], write: impl FnOnce(&mut Writer<'_>)) -> Vec<u8> {
        let mut bytes = [0u8; 256];
        let data_fields = DataFields {
            serial_response: Some(1),
            signature: Some(MethodSignature::new(signature).unwrap()),
            ..DataFields::default()
        };
        let kind = (TypeMessage::ReturnMethod, Flags::default());
        let mut writer =
            WriterMessage::new(&mut bytes, OrderBytes::Small, kind, 1, &data_fields).unwrap();
        write(writer.message_body());
        writer.complete().unwrap().to_vec()
    }

    // The reply of `Get` of the name, or of `GetAll` with only the name.
    fn reply(all: bool, number: bool) -> Vec<u8> {
        let signature: &[u8] = if all { b"a{sv}" } else { b"v" };
        returned(signature, |body| {
            let listing = all.then(|| {
                let listing = body.open_list(TypeUnique::new(b"(sv)").unwrap()).unwrap();
                body.open_structure().unwrap();
                body.write_string("Name").unwrap();
                listing
            });
            let value_type: &[u8] = if number { b"i" } else { b"s" };
            body.open_variant(TypeUnique::new(value_type).unwrap())
                .unwrap();
            if number {
                body.write_i32(7).unwrap();
            } else {
                body.write_string("").unwrap();
            }
            body.close_variant();
            if let Some(listing) = listing {
                body.close_structure();
                body.close_list(listing).unwrap();
            }
        })
    }

    // A name that is a number is an error; an empty name is not.
    #[test]
    fn a_mistyped_name_marks_the_node() {
        for (operation_mode, all) in [(ModeToken::PerProperties, false), (ModeToken::GetAll, true)]
        {
            for number in [true, false] {
                let bytes = reply(all, number);
                let message = MessageText::decode_message(&bytes).unwrap();
                let mut index_card = TokenLive::default();
                let read = apply(0, &message, &mut index_card, operation_mode);
                assert_eq!(read, !number, "{operation_mode:?} {number}");
                assert_eq!(index_card.object_name.is_some(), !number);
            }
        }
    }

    // The role and the name are the only thing of their replies, declared or not.
    #[test]
    fn a_reply_with_something_else_marks_the_node() {
        for (is_role, is_followed, is_declared) in [
            (true, false, false),
            (true, true, true),
            (true, true, false),
            (false, false, false),
            (false, true, true),
            (false, true, false),
        ] {
            let more = if is_declared { "s" } else { "" };
            let signature = format!("{}{more}", if is_role { "u" } else { "v" });
            let bytes = returned(signature.as_bytes(), |body| {
                if is_role {
                    body.write_u32(43).unwrap();
                } else {
                    body.open_variant(TypeUnique::new(b"s").unwrap()).unwrap();
                    body.write_string("name").unwrap();
                    body.close_variant();
                }
                if is_followed {
                    body.write_string("more").unwrap();
                }
            });
            let mut index_card = TokenLive::default();
            let is_read = MessageText::decode_message(&bytes).is_ok_and(|message| {
                if is_role {
                    read_role(&message, &mut index_card)
                } else {
                    read_property(PROPERTY_NAME, &message, &mut index_card).is_ok()
                }
            });
            assert_eq!(is_read, !is_followed, "{signature} {is_followed}");
            let is_kept = index_card.role.is_some() || index_card.object_name.is_some();
            assert_eq!(is_kept, !is_followed);
        }
    }

    // A dictionary of texts has the same names, and its values are not the ones of a card.
    #[test]
    fn a_card_of_another_type_marks_the_node() {
        for (signature, entry) in [("a{ss}", "(ss)"), ("a{sv}", "(sv)")] {
            for is_followed in [false, true] {
                let bytes = returned(signature.as_bytes(), |body| {
                    let listing = body
                        .open_list(TypeUnique::new(entry.as_bytes()).unwrap())
                        .unwrap();
                    body.open_structure().unwrap();
                    body.write_string("Name").unwrap();
                    if entry == "(sv)" {
                        body.open_variant(TypeUnique::new(b"s").unwrap()).unwrap();
                        body.write_string("").unwrap();
                        body.close_variant();
                    } else {
                        body.write_string("Mail").unwrap();
                    }
                    body.close_structure();
                    body.close_list(listing).unwrap();
                    if is_followed {
                        body.write_byte(1).unwrap();
                    }
                });
                let message = MessageText::decode_message(&bytes).unwrap();
                let read = apply(0, &message, &mut TokenLive::default(), ModeToken::GetAll);
                assert_eq!(
                    read,
                    entry == "(sv)" && !is_followed,
                    "{signature} {is_followed}"
                );
            }
        }
    }
}
