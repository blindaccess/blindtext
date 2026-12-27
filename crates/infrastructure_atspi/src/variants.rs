//! tolerant reading of variants: an unexpected type is discarded and never makes it fail.
//!
//! senders put whatever they want in `any_data` and in property dictionaries. what is not
//! understood is skipped; only a corrupt body is an error.

use crate::cache::ReferenceObject;
use infrastructure_dbus::{Alternative, Amount, Dictionary, ErrorCable};

/// the content of a variant, if it is of a type that is understood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataVariant<'a> {
    TextContent(&'a str),
    Integer(i32),
    Natural(u32),
    Boolean(bool),
    /// referencia a un objeto, `(so)`.
    Reference(ReferenceObject<'a>),
    /// any other type: it is discarded.
    Discarded,
}

fn reference_of(input_value: Amount<'_>) -> Result<Option<ReferenceObject<'_>>, ErrorCable> {
    let Amount::Structure(mut data_fields) = input_value else {
        return Ok(None);
    };
    let (Some(object_name), Some(file_path), None) =
        (data_fields.next(), data_fields.next(), data_fields.next())
    else {
        return Ok(None);
    };
    match (object_name?, file_path?) {
        (Amount::StringValue(object_name), Amount::DirectoryPath(file_path)) => {
            Ok(Some(ReferenceObject {
                name_bus: object_name.spoken_text()?,
                file_path,
            }))
        }
        _ => Ok(None),
    }
}

/// classifies a variant. an unknown type gives `Descartado`.
///
/// # Errors
/// only if the content is malformed.
pub fn classify<'a>(variant: &Alternative<'a>) -> Result<DataVariant<'a>, ErrorCable> {
    Ok(match variant.input_value()? {
        Amount::StringValue(string) => DataVariant::TextContent(string.spoken_text()?),
        Amount::I32(input_value) => DataVariant::Integer(input_value),
        Amount::U32(input_value) => DataVariant::Natural(input_value),
        Amount::Boolean(input_value) => DataVariant::Boolean(input_value),
        structure @ Amount::Structure(_) => {
            reference_of(structure)?.map_or(DataVariant::Discarded, DataVariant::Reference)
        }
        _ => DataVariant::Discarded,
    })
}

/// traverses an `a{sv}` dictionary classifying each value.
#[derive(Clone, Debug)]
pub struct PropertiesEvent<'a> {
    entries: Dictionary<'a>,
}

impl<'a> PropertiesEvent<'a> {
    /// wraps the dictionary of an event.
    #[must_use]
    pub fn new_item(entries: Dictionary<'a>) -> Self {
        Self { entries }
    }
}

impl<'a> Iterator for PropertiesEvent<'a> {
    type Item = Result<(&'a str, DataVariant<'a>), ErrorCable>;

    fn next(&mut self) -> Option<Self::Item> {
        let (keycode, input_value) = match self.entries.next()? {
            Ok(input_entry) => input_entry,
            Err(error) => return Some(Err(error)),
        };
        let (Amount::StringValue(keycode), Amount::Alternative(variant)) = (keycode, input_value)
        else {
            return Some(Err(ErrorCable::TypeUnexpected {
                anticipated: b'v',
                source_code: b'?',
            }));
        };
        Some(
            keycode
                .spoken_text()
                .and_then(|keycode| Ok((keycode, classify(&variant)?))),
        )
    }
}
