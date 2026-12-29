//! How the reply to each query of the focus batch is stored in the mirror.
//!
//! This is where the replies that are not a simple write live: the record of `Properties.GetAll`,
//! the four properties of `Properties.Get` (decision 0067), the attributes and the relations.

use std::fmt::Write as _;

use accessible_mirror::attributes::{add_attribute, add_relation};
use accessible_mirror::{EditorObject, Property};
use domain::TextFixed;
use infrastructure_dbus::{Alternative, Amount, Dictionary, List};

use crate::batch::{ErrorBatch, Query, reference};

/// Stores the record that `Properties.GetAll` returns.
pub(crate) fn apply_token(
    entries: Dictionary<'_>,
    editor: &mut EditorObject<'_>,
) -> Result<(), ErrorBatch> {
    let mut index_card = TokenOfGetAll {
        children: -1,
        ..TokenOfGetAll::default()
    };
    for input_entry in entries {
        let (Amount::StringValue(keycode), Amount::Alternative(variant)) = input_entry? else {
            continue;
        };
        enter_in_the_token(
            keycode.spoken_text()?,
            variant.input_value()?,
            &mut index_card,
        )?;
    }
    editor.index_card(
        index_card.object_name.unwrap_or(""),
        index_card.details.unwrap_or(""),
        index_card.children,
        index_card.parent_node,
    );
    Ok(())
}

/// What `Properties.GetAll` returns, while the dictionary is walked.
#[derive(Default)]
struct TokenOfGetAll<'a> {
    object_name: Option<&'a str>,
    details: Option<&'a str>,
    parent_node: Option<(&'a str, &'a str)>,
    children: i32,
}

/// Stores one property of the dictionary in the record; the others are ignored. A known one with
/// another type is an error, because an empty name in its place would look like a good one.
fn enter_in_the_token<'a>(
    keycode: &str,
    input_value: Amount<'a>,
    index_card: &mut TokenOfGetAll<'a>,
) -> Result<(), ErrorBatch> {
    match (keycode, input_value) {
        ("Name", Amount::StringValue(spoken_text)) => {
            index_card.object_name = Some(spoken_text.spoken_text()?);
        }
        ("Description", Amount::StringValue(spoken_text)) => {
            index_card.details = Some(spoken_text.spoken_text()?);
        }
        ("Parent", input_value) => index_card.parent_node = reference(input_value),
        ("ChildCount", Amount::I32(quantity)) => index_card.children = quantity,
        ("Name" | "Description" | "ChildCount", _) => return Err(ErrorBatch::TypeUnexpected),
        _ => {}
    }
    Ok(())
}

/// Packs the attributes into the work buffer and stores them.
pub(crate) fn apply_attributes(
    entries: &Dictionary<'_>,
    editor: &mut EditorObject<'_>,
    draft: &mut Vec<u8>,
) -> Result<(), ErrorBatch> {
    pack_attributes(entries, draft)?;
    editor.attributes(draft);
    Ok(())
}

/// The attributes that say whether a change is said at all.
const LIVE_ATTRIBUTES: [&str; 2] = ["live", "container-live"];
/// The ones that say how. The rest only describe the object.
const DECISIVE_ATTRIBUTES: [&str; 6] = [
    "atomic",
    "container-atomic",
    "relevant",
    "container-relevant",
    "tag",
    "display",
];

/// No value that decides something is longer than this. A longer one says nothing.
const LONGEST_DECISIVE: usize = 256;

/// The ones that name kinds of change, whose spaces do not count.
const RELEVANCE_ATTRIBUTES: [&str; 2] = ["relevant", "container-relevant"];

// Write only the kinds of change that exist, once each.
fn known_relevance(value: &str) -> TextFixed<32> {
    let mut known = TextFixed::new();
    for kind in ["all", "additions", "removals", "text"] {
        if value.split_ascii_whitespace().any(|token| token == kind) {
            let link = if known.is_empty() { "" } else { " " };
            let _ = write!(known, "{link}{kind}");
        }
    }
    known
}

// The turn of an attribute in the package, from the first that decides something.
fn turn_of(name: &str) -> u8 {
    if LIVE_ATTRIBUTES.contains(&name) {
        0
    } else {
        u8::from(!DECISIVE_ATTRIBUTES.contains(&name)) + 1
    }
}

/// Packs the attributes before they go into the mirror. The ones that decide something go
/// first, because the others may not leave room.
pub(crate) fn pack_attributes(
    entries: &Dictionary<'_>,
    draft: &mut Vec<u8>,
) -> Result<(), ErrorBatch> {
    draft.clear();
    for turn in 0..3 {
        for input_entry in entries.clone() {
            let (Amount::StringValue(keycode), Amount::StringValue(input_value)) = input_entry?
            else {
                continue;
            };
            let keycode = keycode.spoken_text()?;
            // Spaces around a value mean nothing, and could take the place of the others.
            let value = input_value.spoken_text()?.trim();
            let relevance;
            let value = if RELEVANCE_ATTRIBUTES.contains(&keycode) {
                relevance = known_relevance(value);
                relevance.as_str()
            } else {
                value
            };
            if turn_of(keycode) != turn || turn < 2 && value.len() > LONGEST_DECISIVE {
                continue;
            }
            // Whatever does not fit in the packet is discarded whole, leaving no remains.
            add_attribute(draft, keycode, value);
        }
    }
    Ok(())
}

/// Packs the relations into the work buffer and stores them.
pub(crate) fn apply_relations(
    relations: List<'_>,
    editor: &mut EditorObject<'_>,
    draft: &mut Vec<u8>,
) -> Result<(), ErrorBatch> {
    draft.clear();
    let mut group_seen = false;
    for relation in relations {
        let Amount::Structure(mut data_fields) = relation? else {
            return Err(ErrorBatch::TypeUnexpected);
        };
        let Some(Ok(Amount::U32(value_type))) = data_fields.next() else {
            return Err(ErrorBatch::TypeUnexpected);
        };
        let Some(Ok(Amount::List(destinations))) = data_fields.next() else {
            return Err(ErrorBatch::TypeUnexpected);
        };
        // `ATSPI_RELATION_NULL` is the zero value: the provider uses it as a marker with no
        // meaning, even though it includes a target. It is kept on the wire, not in the mirror.
        if value_type == domain::Relation::WithoutRelation.input_value() {
            continue;
        }
        let is_group = domain::Relation::from_value(value_type) == Some(domain::Relation::MemberOf);
        if is_group && std::mem::replace(&mut group_seen, true) {
            return Err(ErrorBatch::TypeUnexpected);
        }
        add_destinations_of_relation(draft, value_type, destinations)?;
    }
    editor.relations(draft);
    Ok(())
}

fn add_destinations_of_relation(
    draft: &mut Vec<u8>,
    value_type: u32,
    destinations: List<'_>,
) -> Result<(), ErrorBatch> {
    let validates_destination = matches!(
        domain::Relation::from_value(value_type),
        Some(domain::Relation::MemberOf | domain::Relation::ChildLogicalOf)
    );
    let mut there_is_destination = false;
    for destination in destinations {
        there_is_destination = true;
        if let Some((bus, file_path)) = reference(destination?) {
            if !add_relation(draft, value_type, bus, file_path) {
                return Err(ErrorBatch::TypeUnexpected);
            }
        } else if validates_destination {
            return Err(ErrorBatch::TypeUnexpected);
        }
    }
    if !there_is_destination
        && domain::Relation::from_value(value_type) == Some(domain::Relation::ChildLogicalOf)
    {
        return Err(ErrorBatch::TypeUnexpected);
    }
    Ok(())
}

/// Applies a `Properties.Get` reply: each property writes one field of the record and returns
/// whether the query was one of them.
///
/// # Errors
/// The reply does not carry a variant of the expected type.
pub(crate) fn apply_property(
    search_query: Query,
    input_value: &Amount<'_>,
    editor: &mut EditorObject<'_>,
) -> Result<bool, ErrorBatch> {
    let Amount::Alternative(variant) = input_value else {
        return Ok(false);
    };
    let property = match search_query {
        Query::TokenName => Property::Name(text_of_the_variant(*variant)?),
        Query::TokenDescription => Property::Description(text_of_the_variant(*variant)?),
        Query::TokenParent => Property::Parent(reference(variant.input_value()?)),
        Query::TokenChildren => Property::Children(integer_of_the_variant(*variant)?),
        _ => return Ok(false),
    };
    editor.property(property);
    Ok(true)
}

/// The text of a property that arrives inside a variant.
pub(crate) fn text_of_the_variant(variant: Alternative<'_>) -> Result<&str, ErrorBatch> {
    let Amount::StringValue(spoken_text) = variant.input_value()? else {
        return Err(ErrorBatch::TypeUnexpected);
    };
    Ok(spoken_text.spoken_text()?)
}

/// The integer of a property that arrives inside a variant.
pub(crate) fn integer_of_the_variant(variant: Alternative<'_>) -> Result<i32, ErrorBatch> {
    let Amount::I32(input_value) = variant.input_value()? else {
        return Err(ErrorBatch::TypeUnexpected);
    };
    Ok(input_value)
}

#[cfg(test)]
mod tests {
    use accessible_mirror::attributes::Attributes;
    use infrastructure_dbus::{
        DataFields, Flags, MessageText, MethodSignature, OrderBytes, TypeMessage, TypeUnique,
        WriterMessage,
    };

    use super::*;

    // Build an answer with these attributes and give what the mirror would keep.
    fn packed(pairs: &[(&str, &str)]) -> Vec<u8> {
        let mut bytes = vec![0; 64 * 1024];
        let fields = DataFields {
            serial_response: Some(1),
            signature: Some(MethodSignature::new(b"a{ss}").unwrap()),
            ..DataFields::default()
        };
        let (order, flags) = (OrderBytes::Small, Flags::default());
        let kind = TypeMessage::ReturnMethod;
        let mut message = WriterMessage::new(&mut bytes, order, (kind, flags), 1, &fields).unwrap();
        let body = message.message_body();
        let dictionary = TypeUnique::new(b"a{ss}").unwrap();
        let list = body.open_list(dictionary.element().unwrap()).unwrap();
        for (key, value) in pairs {
            body.open_structure().unwrap();
            body.write_string(key).unwrap();
            body.write_string(value).unwrap();
            body.close_structure();
        }
        body.close_list(list).unwrap();
        let answer = message.complete().unwrap().to_vec();
        let answer = MessageText::decode_message(&answer).unwrap();
        let Some(Ok(Amount::Dictionary(entries))) = answer.input_values().next() else {
            panic!("the answer has no dictionary");
        };
        let mut draft = Vec::new();
        pack_attributes(&entries, &mut draft).unwrap();
        draft
    }

    // A class that fills the whole package does not leave the live region out.
    #[test]
    fn what_makes_a_live_region_always_has_room() {
        let class = "a".repeat(16_359);
        let mut pairs = [
            ("display", "block"),
            ("class", class.as_str()),
            ("live", "polite"),
            ("id", "status"),
        ];
        for _ in 0..2 {
            let bundle = packed(&pairs);
            let attributes = Attributes::new(&bundle);
            assert_eq!(attributes.retrieve_value("live"), Some("polite"));
            assert_eq!(attributes.retrieve_value("display"), Some("block"));
            assert_eq!(attributes.retrieve_value("id"), Some("status"));
            pairs.reverse();
        }
        // nor does another one that decides something, however long it is
        let (padded, endless) = (
            "text".to_owned() + &" ".repeat(16_352),
            "text ".repeat(3_200),
        );
        for relevant in [&padded, &endless] {
            let mut pairs = [
                ("display", "block"),
                ("relevant", relevant),
                ("live", "polite"),
            ];
            for _ in 0..2 {
                let bundle = packed(&pairs);
                let attributes = Attributes::new(&bundle);
                assert_eq!(attributes.retrieve_value("live"), Some("polite"));
                assert_eq!(attributes.retrieve_value("relevant"), Some("text"));
                pairs.reverse();
            }
        }
    }

    // The spaces between the kinds of change do not take their place.
    #[test]
    fn many_spaces_do_not_hide_a_kind_of_change() {
        let spaced = format!("removals{}text other", " ".repeat(300));
        assert_eq!(known_relevance(&spaced).as_str(), "removals text");
        assert_eq!(known_relevance("text text").as_str(), "text");
        assert_eq!(known_relevance("none").as_str(), "");
    }
}
