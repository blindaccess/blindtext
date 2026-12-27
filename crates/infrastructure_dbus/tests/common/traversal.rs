//! Exercise the same decoder boundary from native tests and the fuzz target.

use infrastructure_dbus::{Amount, Dictionary, ErrorCable, Header, HeaderFixed, MessageText};

// Visit each complete value and force its delayed validation.
pub fn traverse(input_value: Amount<'_>) -> Result<usize, ErrorCable> {
    match input_value {
        Amount::StringValue(string) => {
            string.spoken_text()?;
            Ok(1)
        }
        Amount::List(elements) => traverse_values(elements),
        Amount::Structure(fields) => traverse_values(fields),
        Amount::Dictionary(entries) => traverse_dictionary(entries),
        Amount::Alternative(variant) => traverse(variant.input_value()?).map(|count| count + 1),
        _ => Ok(1),
    }
}

// Count a list or structure and each value it contains.
fn traverse_values<'a>(
    mut values: impl Iterator<Item = Result<Amount<'a>, ErrorCable>>,
) -> Result<usize, ErrorCable> {
    values.try_fold(1, |total, value| Ok(total + traverse(value?)?))
}

// Visit dictionary keys before their corresponding values.
fn traverse_dictionary(mut entries: Dictionary<'_>) -> Result<usize, ErrorCable> {
    entries.try_fold(1, |total, entry| {
        let (key, value) = entry?;
        Ok(total + traverse(key)? + traverse(value)?)
    })
}

// Exercise header decoding, dispatch validation, value iteration and skipping.
pub fn exercise_decoder(data: &[u8]) {
    let _ = HeaderFixed::read_from(data);
    let _ = Header::decode_message(data);
    let Ok(message) = MessageText::decode_message(data) else {
        return;
    };
    let _ = message.validate_input();
    for value in message.input_values() {
        let Ok(value) = value else {
            break;
        };
        let _ = traverse(value);
    }
    let mut body = message.message_body();
    let _ = body.skip_signature(message.masthead().data_fields.signature_body());
}
