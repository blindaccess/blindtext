//! Validate incoming values before dispatch without copying the body.

use crate::alignment::Alignment;
use crate::faults::ErrorCable;
use crate::masthead::MessageText;
use crate::screen_reader::Reader;
use crate::signature::TypeUnique;

// Extension fields may precede the descriptor count in the header.
#[derive(Default)]
pub(crate) struct DescriptorRange(Option<u32>);

impl DescriptorRange {
    // Checking the greatest index covers every reference in the block.
    pub(crate) fn check(&self, descriptors: u32) -> Result<(), ErrorCable> {
        if let Some(index) = self.0.filter(|index| *index >= descriptors) {
            return Err(ErrorCable::InvalidDescriptorIndex { index, descriptors });
        }
        Ok(())
    }
}

impl MessageText<'_> {
    /// Validate the complete incoming message before using its fields and values.
    ///
    /// # Errors
    /// Invalid names, malformed values, mismatched body lengths or invalid descriptor references.
    pub fn validate_input(&self) -> Result<(), ErrorCable> {
        let data_fields = &self.masthead().data_fields;
        data_fields.validate_names()?;
        let mut reader = self.message_body();
        let mut indices = DescriptorRange::default();
        for value_type in data_fields.signature_body().types() {
            reader.validate_value(value_type, &mut indices)?;
        }
        let remaining_excess = reader.remaining();
        if remaining_excess != 0 {
            return Err(ErrorCable::DataLeftovers { remaining_excess });
        }
        indices.check(data_fields.amount_descriptors())
    }
}

impl<'a> Reader<'a> {
    // Inspect constrained scalars and descend through bounded cursors.
    pub(crate) fn validate_value(
        &mut self,
        value_type: TypeUnique<'a>,
        indices: &mut DescriptorRange,
    ) -> Result<(), ErrorCable> {
        match value_type.source_code() {
            b's' => self.read_string()?.spoken_text().map(|_| ()),
            b'h' => {
                let index = self.read_descriptor()?;
                indices.0 = indices.0.max(Some(index));
                Ok(())
            }
            b'a' => self.validate_list(value_type, indices),
            b'(' | b'{' | b'v' => self.validate_container(value_type, indices),
            _ => self.fetch_value(value_type).map(|_| ()),
        }
    }

    // Bound each array by its byte length before inspecting the elements.
    fn validate_list(
        &mut self,
        value_type: TypeUnique<'a>,
        indices: &mut DescriptorRange,
    ) -> Result<(), ErrorCable> {
        let element = value_type
            .element()
            .ok_or(ErrorCable::SignatureIncomplete)?;
        let mut interior = self.enter_list(element)?;
        if element.source_code() != b'y' {
            while interior.remaining() != 0 {
                interior.validate_value(element, indices)?;
            }
        }
        Ok(())
    }

    // Count nesting across dynamic variants and static fields alike.
    fn validate_container(
        &mut self,
        value_type: TypeUnique<'a>,
        indices: &mut DescriptorRange,
    ) -> Result<(), ErrorCable> {
        let mut interior = self.inside()?;
        if let Some(data_fields) = value_type.data_fields() {
            interior.line_up(Alignment::Eight)?;
            for data_field in data_fields {
                interior.validate_value(data_field, indices)?;
            }
        } else {
            let nested = interior.read_type_unique()?;
            interior.validate_value(nested, indices)?;
        }
        self.reach(&interior);
        Ok(())
    }
}
