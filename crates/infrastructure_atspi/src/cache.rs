//! Reading of `Cache.GetItems` and `Cache.AddAccessible` in their two signatures.
//!
//! The new signature replaces the list of children with two integers: `a((so)(so)(so)iiassusau)`.
//! Qt still uses the old one, `a((so)(so)(so)a(so)assusau)`. It is chosen by the body's signature,
//! not by the sender.

use crate::states::set_from_list;
use domain::StateSet;
use infrastructure_dbus::{
    Amount, DirectoryPath, ErrorCable, List, MessageText, MethodSignature, Values,
};
use std::fmt;

const SIGNATURE_ITEMS_NEW: &[u8] = b"a((so)(so)(so)iiassusau)";
const SIGNATURE_ITEMS_OLD: &[u8] = b"a((so)(so)(so)a(so)assusau)";
const SIGNATURE_ITEM_NEW: &[u8] = b"((so)(so)(so)iiassusau)";
const SIGNATURE_ITEM_OLD: &[u8] = b"((so)(so)(so)a(so)assusau)";

/// Failures reading the cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCache {
    /// The body's signature is neither of the two known ones.
    SignatureUnknown,
    /// A field is missing, or the body does not carry the expected value.
    FieldMissing,
    /// A field has a type that the signature does not allow.
    FieldUnexpected,
    /// The body is malformed.
    Cable(ErrorCable),
}

impl fmt::Display for ErrorCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SignatureUnknown => write!(f, "firma de caché desconocida"),
            Self::FieldMissing => write!(f, "falta un campo del elemento de caché"),
            Self::FieldUnexpected => write!(f, "campo de caché con un tipo inesperado"),
            Self::Cable(error) => write!(f, "cuerpo de caché inválido: {error}"),
        }
    }
}

impl std::error::Error for ErrorCache {}

impl From<ErrorCable> for ErrorCache {
    fn from(error: ErrorCable) -> Self {
        Self::Cable(error)
    }
}

/// Which signature the sender uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatCache {
    /// `iiassusau`: index in the parent and number of children.
    Fresh,
    /// `a(so)assusau`: list of children instead of the two integers.
    Old,
}

impl FormatCache {
    /// Format of a list of items, or `None` if the signature is not one of `GetItems`.
    #[must_use]
    pub fn of_list(signature: MethodSignature<'_>) -> Option<Self> {
        match signature.bytes() {
            SIGNATURE_ITEMS_NEW => Some(Self::Fresh),
            SIGNATURE_ITEMS_OLD => Some(Self::Old),
            _ => None,
        }
    }

    /// Format of a single item, the one of `AddAccessible`.
    #[must_use]
    pub fn of_element(signature: MethodSignature<'_>) -> Option<Self> {
        match signature.bytes() {
            SIGNATURE_ITEM_NEW => Some(Self::Fresh),
            SIGNATURE_ITEM_OLD => Some(Self::Old),
            _ => None,
        }
    }
}

/// reference to an object: bus name and path, `(so)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReferenceObject<'a> {
    pub name_bus: &'a str,
    pub file_path: DirectoryPath<'a>,
}

/// An object of the cache.
#[derive(Clone, Debug)]
pub struct ElementCache<'a> {
    pub reference: ReferenceObject<'a>,
    pub application_layer: ReferenceObject<'a>,
    pub parent_node: ReferenceObject<'a>,
    /// Absent in the old signature, which does not carry it.
    pub index_in_parent: Option<i32>,
    /// In the old signature it is the number of children listed.
    pub amount_children: i32,
    pub interfaces: List<'a>,
    pub object_name: &'a str,
    pub role: u32,
    pub details: &'a str,
    /// Integers of `GetState`: the first one carries the low bits.
    pub states: List<'a>,
}

fn following<'a>(input_values: &mut Values<'a>) -> Result<Amount<'a>, ErrorCache> {
    input_values
        .next()
        .ok_or(ErrorCache::FieldMissing)?
        .map_err(ErrorCache::from)
}

fn string<'a>(input_values: &mut Values<'a>) -> Result<&'a str, ErrorCache> {
    match following(input_values)? {
        Amount::StringValue(string) => Ok(string.spoken_text()?),
        _ => Err(ErrorCache::FieldUnexpected),
    }
}

fn integer(input_values: &mut Values<'_>) -> Result<i32, ErrorCache> {
    match following(input_values)? {
        Amount::I32(input_value) => Ok(input_value),
        _ => Err(ErrorCache::FieldUnexpected),
    }
}

fn natural(input_values: &mut Values<'_>) -> Result<u32, ErrorCache> {
    match following(input_values)? {
        Amount::U32(input_value) => Ok(input_value),
        _ => Err(ErrorCache::FieldUnexpected),
    }
}

fn listing<'a>(input_values: &mut Values<'a>) -> Result<List<'a>, ErrorCache> {
    match following(input_values)? {
        Amount::List(listing) => Ok(listing),
        _ => Err(ErrorCache::FieldUnexpected),
    }
}

fn reference<'a>(input_values: &mut Values<'a>) -> Result<ReferenceObject<'a>, ErrorCache> {
    let Amount::Structure(mut data_fields) = following(input_values)? else {
        return Err(ErrorCache::FieldUnexpected);
    };
    let name_bus = string(&mut data_fields)?;
    match following(&mut data_fields)? {
        Amount::DirectoryPath(file_path) => Ok(ReferenceObject {
            name_bus,
            file_path,
        }),
        _ => Err(ErrorCache::FieldUnexpected),
    }
}

/// Reads the index in the parent and the number of children. The old format has the list of the
/// children instead.
fn place_and_children(
    data_fields: &mut Values<'_>,
    value_format: FormatCache,
) -> Result<(Option<i32>, i32), ErrorCache> {
    if value_format == FormatCache::Fresh {
        return Ok((Some(integer(data_fields)?), integer(data_fields)?));
    }
    let mut quantity: usize = 0;
    for child in listing(data_fields)? {
        child?;
        quantity = quantity.saturating_add(1);
    }
    Ok((None, i32::try_from(quantity).unwrap_or(i32::MAX)))
}

impl<'a> ElementCache<'a> {
    /// The object's states as a 64-bit set.
    ///
    /// # Errors
    /// If the state list is malformed.
    pub fn set_states(&self) -> Result<StateSet, ErrorCable> {
        set_from_list(self.states.clone())
    }

    fn from_value(input_value: Amount<'a>, value_format: FormatCache) -> Result<Self, ErrorCache> {
        let Amount::Structure(mut data_fields) = input_value else {
            return Err(ErrorCache::FieldUnexpected);
        };
        let reference_object = reference(&mut data_fields)?;
        let application_layer = reference(&mut data_fields)?;
        let parent_node = reference(&mut data_fields)?;
        let (index_in_parent, amount_children) =
            place_and_children(&mut data_fields, value_format)?;
        Ok(Self {
            reference: reference_object,
            application_layer,
            parent_node,
            index_in_parent,
            amount_children,
            interfaces: listing(&mut data_fields)?,
            object_name: string(&mut data_fields)?,
            role: natural(&mut data_fields)?,
            details: string(&mut data_fields)?,
            states: listing(&mut data_fields)?,
        })
    }

    /// Reads the single element of `AddAccessible`.
    ///
    /// # Errors
    /// [`ErrorCache::SignatureUnknown`] if the signature is neither of the two, or an invalid body.
    pub fn from_signal(correspondence: &MessageText<'a>) -> Result<Self, ErrorCache> {
        let value_format =
            FormatCache::of_element(correspondence.masthead().data_fields.signature_body())
                .ok_or(ErrorCache::SignatureUnknown)?;
        let input_value = correspondence
            .input_values()
            .next()
            .ok_or(ErrorCache::FieldMissing)??;
        Self::from_value(input_value, value_format)
    }
}

/// Reads the `(so)` reference carried by the `RemoveAccessible` signal.
///
/// # Errors
/// The body is not a reference, or has something else.
pub fn reference_from_signal<'a>(
    correspondence: &MessageText<'a>,
) -> Result<ReferenceObject<'a>, ErrorCache> {
    if correspondence
        .masthead()
        .data_fields
        .signature_body()
        .bytes()
        != b"(so)"
    {
        return Err(ErrorCache::SignatureUnknown);
    }
    let mut input_values = correspondence.input_values();
    let removed = reference(&mut input_values)?;
    if input_values.next().is_some() {
        return Err(ErrorCache::FieldUnexpected);
    }
    Ok(removed)
}

/// The elements of a `GetItems` reply, read one at a time.
#[derive(Clone, Debug)]
pub struct ItemsCache<'a> {
    elements: List<'a>,
    value_format: FormatCache,
}

impl<'a> ItemsCache<'a> {
    /// Prepares the reading of a `GetItems` reply.
    ///
    /// # Errors
    /// [`ErrorCache::SignatureUnknown`] if the signature is neither of the two, or an invalid body.
    pub fn from_message(correspondence: &MessageText<'a>) -> Result<Self, ErrorCache> {
        let value_format =
            FormatCache::of_list(correspondence.masthead().data_fields.signature_body())
                .ok_or(ErrorCache::SignatureUnknown)?;
        match correspondence
            .input_values()
            .next()
            .ok_or(ErrorCache::FieldMissing)??
        {
            Amount::List(elements) => Ok(Self {
                elements,
                value_format,
            }),
            _ => Err(ErrorCache::FieldUnexpected),
        }
    }

    /// detected format.
    #[must_use]
    pub fn value_format(&self) -> FormatCache {
        self.value_format
    }
}

impl<'a> Iterator for ItemsCache<'a> {
    type Item = Result<ElementCache<'a>, ErrorCache>;

    fn next(&mut self) -> Option<Self::Item> {
        let input_value = match self.elements.next()? {
            Ok(input_value) => input_value,
            Err(error) => return Some(Err(error.into())),
        };
        Some(ElementCache::from_value(input_value, self.value_format))
    }
}
