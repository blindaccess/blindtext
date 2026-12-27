//! What can still be known of a message whose header is not readable.

use crate::alignment::Alignment;
use crate::faults::ErrorCable;
use crate::masthead::{FIELD_DESCRIPTORS, HeaderFixed, POSITION_LONG_FIELDS};
use crate::screen_reader::Reader;
use crate::signature::TypeUnique;

/// How many descriptors a message carries, without reading its other fields.
///
/// # Errors
/// The list of fields is broken, so nobody can tell.
pub(crate) fn descriptors_in(message: &[u8]) -> Result<u32, ErrorCable> {
    let fixed = HeaderFixed::read_from(message)?;
    let mut block = Reader::new_item(message, fixed.order);
    block.record(POSITION_LONG_FIELDS)?;
    let mut fields = block.enter_list(TypeUnique::FIELD_HEADER)?;
    while fields.remaining() != 0 {
        if let Some(descriptors) = pass_field(&mut fields)? {
            return Ok(descriptors);
        }
    }
    Ok(0)
}

// Go past one field. Gives its value if it is the one of the descriptors.
fn pass_field(fields: &mut Reader<'_>) -> Result<Option<u32>, ErrorCable> {
    fields.line_up(Alignment::Eight)?;
    let code = fields.read_byte()?;
    let mut value = fields.inside()?.inside()?;
    let kind = value.read_type_unique()?;
    if code == FIELD_DESCRIPTORS && kind.bytes() == b"u" {
        return value.read_u32().map(Some);
    }
    value.bypass(kind)?;
    fields.reach(&value);
    Ok(None)
}
