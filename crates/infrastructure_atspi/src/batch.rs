//! The focus batch: what is asked of an object and how each reply is saved in the mirror.
//!
//! Everything that arrives is untrusted: an unexpected type or a truncated body gives an error and
//! the datum stays as it was, stale.

use accessible_mirror::{EditorObject, PlanQuery, interfaces::Interfaces};
use application_layer::queries::{IndexLink, Toolkit};
use infrastructure_dbus::{Amount, ErrorCable, List, MessageText, Reader};
use thiserror::Error;

use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE, INTERFACE_ORG_A11Y_ATSPI_ACTION,
    INTERFACE_ORG_A11Y_ATSPI_HYPERLINK, INTERFACE_ORG_A11Y_ATSPI_HYPERTEXT,
    INTERFACE_ORG_A11Y_ATSPI_VALUE, METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_ATTRIBUTES,
    METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_INDEX_IN_PARENT,
    METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_INTERFACES,
    METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_RELATION_SET, METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_ROLE,
    METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_STATE, METHOD_ORG_A11Y_ATSPI_ACTION_GET_ACTIONS,
    METHOD_ORG_A11Y_ATSPI_HYPERLINK_GET_OBJECT, METHOD_ORG_A11Y_ATSPI_HYPERLINK_GET_URI,
    METHOD_ORG_A11Y_ATSPI_HYPERTEXT_GET_LINK, PROPERTY_ORG_A11Y_ATSPI_VALUE_CURRENT_VALUE,
};
use crate::interface_names::interface_named;
use crate::responses::{apply_attributes, apply_property, apply_relations, apply_token};
use crate::states::set_from_list;

mod arguments;
mod collection;
mod geometry;
pub use arguments::ArgumentsBatch;
pub use collection::{ArgumentsCollection, CollectionSearch};
pub use geometry::ArgumentsGeometry;

/// D-Bus properties interface.
pub const INTERFACE_PROPERTIES: &str = "org.freedesktop.DBus.Properties";

/// Method of that interface that fetches a property by name.
pub const METHOD_PROPERTIES_GET: &str = "Get";

/// The `Accessible` properties that made up the `GetAll` record.
pub const PROPERTY_NAME: &str = "Name";
pub const PROPERTY_DESCRIPTION: &str = "Description";
pub const PROPERTY_PARENT: &str = "Parent";
pub const PROPERTY_CHILDREN: &str = "ChildCount";

/// How the record of an object in the batch is requested (decision 0067).
///
/// `GetAll` brings name, description, parent and child count in a single request and is what is
/// used with GTK, Gecko and Chromium. Debian's Qt 6.8 reads out of range in `GetAll` and the
/// application crashes, so Qt and applications of unknown toolkit have each property requested with
/// `Properties.Get`, in the same round and in parallel, as Orca does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeToken {
    /// A single `Properties.GetAll`.
    GetAll,
    /// Four `Properties.Get`, one per property.
    PerProperties,
}

impl ModeToken {
    /// Select the property mode for the declared toolkit.
    #[must_use]
    pub fn of_toolkit(toolkit: Option<&str>) -> Self {
        match Toolkit::of_name(toolkit) {
            Toolkit::Gtk | Toolkit::Other => Self::GetAll,
            // Qt is asked for each property, and so is the one that does not say what it is.
            Toolkit::Qt | Toolkit::Unknown => Self::PerProperties,
        }
    }
}

/// One of the batch's questions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    /// `Properties.GetAll` of `Accessible`: name, description, parent and child count.
    EntryRecord,
    /// `Properties.Get` of `Accessible.Name`, for applications that are not sent `GetAll` (decision
    /// 0067).
    TokenName,
    /// `Properties.Get` de `Accessible.Description`.
    TokenDescription,
    /// `Properties.Get` de `Accessible.Parent`.
    TokenParent,
    /// `Properties.Get` de `Accessible.ChildCount`.
    TokenChildren,
    /// `Properties.Get` de `Value.CurrentValue`.
    ValueCurrent,
    Link(IndexLink),
    FirstAnchor,
    /// `Hyperlink.GetURI(0)`: the target of the link object.
    Uri,
    /// `Action.GetActions`: the name, description and shortcut of each action (f20.026).
    Actions,
    TableIndex,
    Role,
    States,
    Interfaces,
    Attributes,
    Relations,
}

impl Query {
    /// Signature of the body that answers it. Another one says nothing of what was asked.
    #[must_use]
    pub const fn answer_signature(self) -> &'static [u8] {
        match self {
            Self::EntryRecord => b"a{sv}",
            Self::TableIndex => b"i",
            Self::Role => b"u",
            Self::States => b"au",
            Self::Interfaces => b"as",
            Self::Attributes => b"a{ss}",
            Self::Relations => b"a(ua(so))",
            _ => self.signature_of_part(),
        }
    }

    // Signature of the answer about one part of an object. Each property comes in a variant.
    const fn signature_of_part(self) -> &'static [u8] {
        match self {
            Self::Link(_) | Self::FirstAnchor => b"(so)",
            Self::Uri => b"s",
            Self::Actions => b"a(sss)",
            _ => b"v",
        }
    }

    /// Interface of the method.
    #[must_use]
    pub const fn interface(self) -> &'static str {
        match self {
            Self::EntryRecord
            | Self::TokenName
            | Self::TokenDescription
            | Self::TokenParent
            | Self::TokenChildren
            | Self::ValueCurrent => INTERFACE_PROPERTIES,
            Self::Link(_) => INTERFACE_ORG_A11Y_ATSPI_HYPERTEXT,
            Self::FirstAnchor | Self::Uri => INTERFACE_ORG_A11Y_ATSPI_HYPERLINK,
            Self::Actions => INTERFACE_ORG_A11Y_ATSPI_ACTION,
            _ => INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE,
        }
    }

    /// Name of the method.
    #[must_use]
    pub const fn member(self) -> &'static str {
        match self {
            Self::EntryRecord => "GetAll",
            Self::TokenName
            | Self::TokenDescription
            | Self::TokenParent
            | Self::TokenChildren
            | Self::ValueCurrent => METHOD_PROPERTIES_GET,
            Self::Link(_) => METHOD_ORG_A11Y_ATSPI_HYPERTEXT_GET_LINK,
            Self::FirstAnchor | Self::Uri | Self::Actions => self.hyperlink_member(),
            Self::TableIndex => METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_INDEX_IN_PARENT,
            Self::Role => METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_ROLE,
            Self::States => METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_STATE,
            Self::Interfaces => METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_INTERFACES,
            Self::Attributes => METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_ATTRIBUTES,
            Self::Relations => METHOD_ORG_A11Y_ATSPI_ACCESSIBLE_GET_RELATION_SET,
        }
    }

    /// The method of `Hyperlink` (the object of the first anchor or the target) or of `Action`.
    const fn hyperlink_member(self) -> &'static str {
        match self {
            Self::Uri => METHOD_ORG_A11Y_ATSPI_HYPERLINK_GET_URI,
            Self::Actions => METHOD_ORG_A11Y_ATSPI_ACTION_GET_ACTIONS,
            _ => METHOD_ORG_A11Y_ATSPI_HYPERLINK_GET_OBJECT,
        }
    }

    /// Arguments of the method.
    #[must_use]
    pub const fn call_arguments(self) -> ArgumentsBatch<'static> {
        match self {
            Self::EntryRecord => ArgumentsBatch::AText(INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE),
            Self::TokenName => {
                ArgumentsBatch::TwoTexts(INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE, PROPERTY_NAME)
            }
            Self::TokenDescription => {
                ArgumentsBatch::TwoTexts(INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE, PROPERTY_DESCRIPTION)
            }
            Self::TokenParent => {
                ArgumentsBatch::TwoTexts(INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE, PROPERTY_PARENT)
            }
            Self::TokenChildren => {
                ArgumentsBatch::TwoTexts(INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE, PROPERTY_CHILDREN)
            }
            Self::ValueCurrent => ArgumentsBatch::TwoTexts(
                INTERFACE_ORG_A11Y_ATSPI_VALUE,
                PROPERTY_ORG_A11Y_ATSPI_VALUE_CURRENT_VALUE,
            ),
            Self::Link(item_index) => ArgumentsBatch::Integer(item_index.place()),
            Self::FirstAnchor | Self::Uri => ArgumentsBatch::Integer(0),
            _ => ArgumentsBatch::NothingSelected,
        }
    }
}

/// Why a reply could not be saved.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ErrorBatch {
    #[error("respuesta mal formada: {0}")]
    Cable(#[from] ErrorCable),
    #[error("la respuesta no trae el tipo esperado")]
    TypeUnexpected,
}

fn first_value<'a>(correspondence: &MessageText<'a>) -> Result<Amount<'a>, ErrorBatch> {
    correspondence
        .input_values()
        .next()
        .ok_or(ErrorBatch::TypeUnexpected)?
        .map_err(ErrorBatch::from)
}

// The value that answers a query, only if the whole answer is of its type.
fn expected_value<'a>(
    search_query: Query,
    correspondence: &MessageText<'a>,
) -> Result<Amount<'a>, ErrorBatch> {
    let signature = correspondence.masthead().data_fields.signature_body();
    if signature.bytes() != search_query.answer_signature() {
        return Err(ErrorBatch::TypeUnexpected);
    }
    first_value(correspondence)
}

/// Reads the answer of `Properties.Get`, which is one variant and nothing else. Any other answer says
/// nothing of the property.
pub(crate) fn read_whole_property<'a, T>(
    message: &MessageText<'a>,
    read: impl FnOnce(&mut Reader<'a>) -> Result<Option<T>, ErrorCable>,
) -> Result<Option<T>, ErrorCable> {
    if message.masthead().data_fields.signature_body().bytes() != b"v" {
        return Ok(None);
    }
    let mut body = message.message_body();
    let value = read(&mut body)?;
    Ok(value.filter(|_| body.remaining() == 0))
}

pub(crate) fn reference(value: Amount<'_>) -> Option<(&str, &str)> {
    let Amount::Structure(mut data_fields) = value else {
        return None;
    };
    let Some(Ok(Amount::StringValue(bus))) = data_fields.next() else {
        return None;
    };
    let Some(Ok(Amount::DirectoryPath(path))) = data_fields.next() else {
        return None;
    };
    // with more fields it is something else
    if data_fields.next().is_some() {
        return None;
    }
    Some((bus.text().ok()?, path.text()))
}

// Read the names of the interfaces of an object, and keep the ones that the reader uses.
fn read_interfaces(names: List<'_>) -> Result<Interfaces, ErrorBatch> {
    let mut interfaces = Interfaces::default();
    for name in names {
        let Amount::StringValue(name) = name? else {
            return Err(ErrorBatch::TypeUnexpected);
        };
        if let Some(interface) = interface_named(name.text()?) {
            interfaces.add(interface);
        }
    }
    Ok(interfaces)
}

/// Saves to the mirror the reply of a query. `draft` is the working buffer for packing
/// attributes and relations.
///
/// # Errors
/// The reply does not have the expected shape; the mirror stays as it was for that datum.
pub fn apply_response(
    search_query: Query,
    correspondence: &MessageText<'_>,
    editor: &mut EditorObject<'_>,
    draft: &mut Vec<u8>,
) -> Result<(), ErrorBatch> {
    let value = expected_value(search_query, correspondence)?;
    if apply_property(search_query, &value, editor)? {
        return Ok(());
    }
    apply_value(search_query, value, editor, draft)
}

/// Saves a reply that is not one of the properties of the record.
fn apply_value(
    search_query: Query,
    value: Amount<'_>,
    editor: &mut EditorObject<'_>,
    draft: &mut Vec<u8>,
) -> Result<(), ErrorBatch> {
    match (search_query, value) {
        (Query::Role, Amount::U32(role)) => editor.role(role),
        (Query::TableIndex, Amount::I32(item_index)) => editor.item_index(item_index),
        (Query::States, Amount::List(listing)) => {
            editor.states(set_from_list(listing)?);
        }
        (Query::Interfaces, Amount::List(listing)) => {
            editor.interfaces(read_interfaces(listing)?);
        }
        (Query::EntryRecord, Amount::Dictionary(entries)) => return apply_token(entries, editor),
        (Query::Attributes, Amount::Dictionary(entries)) => {
            return apply_attributes(&entries, editor, draft);
        }
        (Query::Relations, Amount::List(relations)) => {
            return apply_relations(relations, editor, draft);
        }
        _ => return Err(ErrorBatch::TypeUnexpected),
    }
    Ok(())
}

/// Queries that an object's plan may request: the record (which, with `Properties.Get`, is four
/// requests), index, role, states, interfaces, attributes and relations. It is the cap of each
/// batch task and does not grow.
pub const QUERIES_OF_PLAN: usize = 10;

/// Writes to `destination` the requests still missing according to the plan, one per flag, and returns
/// how many there are. Does not allocate: the destination is lent by the caller.
pub fn queries_of_plan(
    plan: PlanQuery,
    operation_mode: ModeToken,
    destination: &mut [Query; QUERIES_OF_PLAN],
) -> usize {
    let mut quantity = 0;
    let index_card: &[Query] = match operation_mode {
        ModeToken::GetAll => &[Query::EntryRecord],
        ModeToken::PerProperties => &[
            Query::TokenName,
            Query::TokenDescription,
            Query::TokenParent,
            Query::TokenChildren,
        ],
    };
    if plan.index_card {
        for search_query in index_card {
            if let Some(gap) = destination.get_mut(quantity) {
                *gap = *search_query;
                quantity += 1;
            }
        }
    }
    for (does_missing, search_query) in [
        (plan.item_index, Query::TableIndex),
        (plan.role, Query::Role),
        (plan.states, Query::States),
        (plan.interfaces, Query::Interfaces),
        (plan.attributes, Query::Attributes),
        (plan.relations, Query::Relations),
    ] {
        if does_missing && let Some(gap) = destination.get_mut(quantity) {
            *gap = search_query;
            quantity += 1;
        }
    }
    quantity
}

#[cfg(test)]
mod test_suite {
    use super::{ModeToken, QUERIES_OF_PLAN, Query, queries_of_plan};
    use accessible_mirror::PlanQuery;

    fn only_token() -> PlanQuery {
        PlanQuery {
            index_card: true,
            ..PlanQuery::default()
        }
    }

    fn plan_of_mode(operation_mode: ModeToken) -> Vec<Query> {
        let mut destination = [Query::TableIndex; QUERIES_OF_PLAN];
        let quantity = queries_of_plan(only_token(), operation_mode, &mut destination);
        destination[..quantity].to_vec()
    }

    #[test]
    fn unknown_toolkit_and_qt_do_not_receive_get_all() {
        assert_eq!(ModeToken::of_toolkit(None), ModeToken::PerProperties);
        for object_name in ["Qt", "Qt5", "qt", "QT"] {
            assert_eq!(
                ModeToken::of_toolkit(Some(object_name)),
                ModeToken::PerProperties,
                "{object_name}"
            );
        }
        // The rest keeps with a single request.
        for object_name in ["gtk", "Gecko", "Chromium", "atspi", "工具"] {
            assert_eq!(
                ModeToken::of_toolkit(Some(object_name)),
                ModeToken::GetAll,
                "{object_name}"
            );
        }
    }

    #[test]
    fn property_handle_uses_four_requests_and_one_get_all() {
        assert_eq!(plan_of_mode(ModeToken::GetAll), vec![Query::EntryRecord]);
        assert_eq!(
            plan_of_mode(ModeToken::PerProperties),
            vec![
                Query::TokenName,
                Query::TokenDescription,
                Query::TokenParent,
                Query::TokenChildren,
            ]
        );
    }

    #[test]
    fn four_properties_use_properties_get_with_two_arguments() {
        for (search_query, property) in [
            (Query::TokenName, "Name"),
            (Query::TokenDescription, "Description"),
            (Query::TokenParent, "Parent"),
            (Query::TokenChildren, "ChildCount"),
        ] {
            assert_eq!(search_query.member(), "Get", "{property}");
            assert_eq!(search_query.interface(), super::INTERFACE_PROPERTIES);
            assert_eq!(
                search_query.call_arguments(),
                super::ArgumentsBatch::TwoTexts(
                    super::INTERFACE_ORG_A11Y_ATSPI_ACCESSIBLE,
                    property
                )
            );
        }
    }

    #[test]
    fn entire_plan_fits_within_task_limit() {
        let plan = PlanQuery {
            index_card: true,
            item_index: true,
            role: true,
            states: true,
            interfaces: true,
            attributes: true,
            relations: true,
        };
        let mut destination = [Query::TableIndex; QUERIES_OF_PLAN];
        let quantity = queries_of_plan(plan, ModeToken::PerProperties, &mut destination);
        assert_eq!(
            destination[..quantity],
            [
                Query::TokenName,
                Query::TokenDescription,
                Query::TokenParent,
                Query::TokenChildren,
                Query::TableIndex,
                Query::Role,
                Query::States,
                Query::Interfaces,
                Query::Attributes,
                Query::Relations,
            ]
        );
    }
}
