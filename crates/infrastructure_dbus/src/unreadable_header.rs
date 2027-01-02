//! What can still be known of a message whose header is not readable.

use crate::alignment::Alignment;
use crate::faults::ErrorCable;
use crate::masthead::{
    FIELD_DESCRIPTORS, FIELD_SERIAL_RESPONSE, HeaderFixed, POSITION_LONG_FIELDS, TypeMessage,
};
use crate::screen_reader::Reader;
use crate::signature::TypeUnique;

/// What a message without a readable header still tells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Remains {
    /// How many descriptors it carries.
    pub(crate) descriptors: u32,
    /// The request that it answers.
    pub(crate) answered: Option<u32>,
}

/// Reads the numbers of a header and passes over its other fields.
///
/// # Errors
/// The list of fields is broken, so nobody can tell.
pub(crate) fn remains_of(message: &[u8]) -> Result<Remains, ErrorCable> {
    let fixed = HeaderFixed::read_from(message)?;
    let mut block = Reader::new(message, fixed.order);
    block.record(POSITION_LONG_FIELDS)?;
    let mut fields = block.enter_list(TypeUnique::FIELD_HEADER)?;
    let (mut descriptors, mut answered) = (None, None);
    let mut is_doubtful = false;
    while fields.remaining() != 0 {
        match pass_field(&mut fields)? {
            Some((FIELD_DESCRIPTORS, number)) if descriptors.is_none() => {
                descriptors = Some(number);
            }
            // two answers in one message are of nobody
            Some((FIELD_SERIAL_RESPONSE, number)) => {
                is_doubtful |= answered.replace(number).is_some();
            }
            _ => {}
        }
    }
    let is_answer = matches!(
        fixed.value_type,
        TypeMessage::ReturnMethod | TypeMessage::Error
    );
    Ok(Remains {
        descriptors: descriptors.unwrap_or(0),
        answered: answered.filter(|number| is_answer && !is_doubtful && *number != 0),
    })
}

// Go past one field. Gives its code and its value if it is one of the numbers.
fn pass_field(fields: &mut Reader<'_>) -> Result<Option<(u8, u32)>, ErrorCable> {
    fields.line_up(Alignment::Eight)?;
    let code = fields.read_byte()?;
    let mut value = fields.inside()?.inside()?;
    let kind = value.read_type_unique()?;
    let is_number = matches!(code, FIELD_DESCRIPTORS | FIELD_SERIAL_RESPONSE);
    if is_number && kind.bytes() == b"u" {
        let number = value.read_u32()?;
        fields.reach(&value);
        return Ok(Some((code, number)));
    }
    value.bypass(kind)?;
    fields.reach(&value);
    Ok(None)
}
