//! Bytes and metadata of a signal accepted by the channel.

use std::fmt::Write as _;
use std::time::Instant;

use domain::TextFixed;
use infrastructure_dbus::{
    DataFields, ErrorCable, Header, MessageText, MethodSignature, TypeUnique, Writer, WriterMessage,
};

use crate::input_event::{AtspiEvent, SUFFIX_SYSTEM, decode_event};

/// Bytes of a slot: a bigger event is shortened or discarded.
pub const BYTES_SLOT_EVENT: usize = 4096;

/// Longest text kept from a change that does not fit. The rest of the slot is for its header.
const BYTES_SHORTENED_TEXT: usize = BYTES_SLOT_EVENT - 512;

/// The detail of a change of text, with its mark.
const DETAIL_BYTES: usize = 64;

/// The bytes of an event message, copied exactly as they arrived, and the time the bus loop
/// received it. The difference with the process time measures the consumer's lag.
pub struct EventRaw {
    length: usize,
    bytes: [u8; BYTES_SLOT_EVENT],
    delivered_value: Instant,
    rescued: bool,
}

impl EventRaw {
    /// Copies the message if it fits in the slot, with the current time as the reception time.
    pub(crate) fn copy_contents(origin_state: &[u8]) -> Option<Self> {
        let mut bytes = [0_u8; BYTES_SLOT_EVENT];
        bytes
            .get_mut(..origin_state.len())?
            .copy_from_slice(origin_state);
        Some(Self {
            length: origin_state.len(),
            bytes,
            delivered_value: Instant::now(),
            rescued: false,
        })
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn for_confirm(origin_state: &[u8], delivered_value: Instant) -> Option<Self> {
        let mut input_event = Self::copy_contents(origin_state)?;
        input_event.delivered_value = delivered_value;
        input_event.mark_rescued();
        Some(input_event)
    }

    /// When the bus loop received it. A monotonic process time.
    #[must_use]
    pub const fn delivered_value(&self) -> Instant {
        self.delivered_value
    }

    pub(crate) const fn rescued(&self) -> bool {
        self.rescued
    }

    pub(super) fn mark_rescued(&mut self) {
        self.rescued = true;
    }

    pub(super) fn summarize_focus(correspondence: &MessageText<'_>) -> Option<Self> {
        let input_event = decode_event(correspondence).ok()?;
        if !input_event.is_gain_of_focus() {
            return None;
        }
        Self::rewrite(correspondence, &input_event, None)
    }

    // Keep a change whose text does not fit in a slot, because only that text is missing.
    pub(super) fn shorten_change(correspondence: &MessageText<'_>) -> Option<Self> {
        let input_event = decode_event(correspondence).ok()?;
        let text = input_event.text_of_value();
        match (input_event.class_kind, input_event.value_type) {
            ("Object", "TextChanged" | "Announcement") => {
                let ends = both_ends(text?);
                Self::rewrite(correspondence, &input_event, Some(ends.as_str()))
            }
            // The mirror asks again for a property that arrives without its value.
            ("Object" | "Window", "PropertyChange") => {
                let whole = text.filter(|text| text.len() <= BYTES_SHORTENED_TEXT);
                Self::rewrite(correspondence, &input_event, whole)
            }
            // A state is whole in its detail and its number.
            ("Object" | "Window", "StateChanged") => {
                Self::rewrite(correspondence, &input_event, None)
            }
            _ => None,
        }
    }

    // Write the event again without its properties and with another text.
    fn rewrite(
        correspondence: &MessageText<'_>,
        input_event: &AtspiEvent<'_>,
        text: Option<&str>,
    ) -> Option<Self> {
        let original = correspondence.masthead();
        let data_fields = header_without_properties(original, input_event.value_type)?;
        let mut raw_bytes = Self::copy_contents(&[])?;
        let mut output_writer = WriterMessage::event_signal(
            &mut raw_bytes.bytes,
            original.fixed.order,
            original.fixed.serial,
            &data_fields,
        )
        .ok()?;
        write_event(output_writer.message_body(), input_event, text).ok()?;
        raw_bytes.length = output_writer.complete().ok()?.len();
        Some(raw_bytes)
    }

    /// The message bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.bytes.get(..self.length).unwrap_or_default()
    }

    /// The message, to pass to `decodificar_evento`.
    ///
    /// # Errors
    /// The bytes do not form a valid message.
    pub fn correspondence(&self) -> Result<MessageText<'_>, ErrorCable> {
        MessageText::decode_message(self.bytes())
    }
}

// Keeps the reference when a signal carries more than fits.
fn header_without_properties<'a>(original: &Header<'a>, member: &'a str) -> Option<DataFields<'a>> {
    Some(DataFields {
        sender: original.data_fields.sender,
        ..DataFields::event_signal(
            original.data_fields.file_path?,
            original.data_fields.interface?.spoken_text().ok()?,
            member,
            MethodSignature::new_instance(b"siiva{sv}").ok()?,
        )
    })
}

// Write the body of an event without its properties.
fn write_event(
    message_body: &mut Writer<'_>,
    input_event: &AtspiEvent<'_>,
    text: Option<&str>,
) -> Result<(), ErrorCable> {
    if input_event.operating_system {
        // The page made this change, not the user.
        let mut detail = TextFixed::<DETAIL_BYTES>::new_item();
        let _ = write!(detail, "{}{SUFFIX_SYSTEM}", input_event.detail);
        message_body.write_string(detail.as_str())?;
    } else {
        message_body.write_string(input_event.detail)?;
    }
    message_body.write_i32(input_event.data1)?;
    message_body.write_i32(input_event.data2)?;
    write_value(message_body, text)?;
    let properties = message_body.open_list(TypeUnique::new_item(b"(sv)")?)?;
    message_body.close_list(properties)
}

// Write a text as the value of an event, or a number when there is none.
fn write_value(message_body: &mut Writer<'_>, text: Option<&str>) -> Result<(), ErrorCable> {
    if let Some(text) = text {
        message_body.open_variant(TypeUnique::new_item(b"s")?)?;
        message_body.write_string(text)?;
    } else {
        message_body.open_variant(TypeUnique::new_item(b"i")?)?;
        message_body.write_i32(0)?;
    }
    message_body.close_variant();
    Ok(())
}

// Join the start of a long text, which a page announces, with its end, which a terminal reads.
fn both_ends(text: &str) -> TextFixed<BYTES_SHORTENED_TEXT> {
    let mut ends = TextFixed::new_item();
    if text.len() <= BYTES_SHORTENED_TEXT {
        let _ = ends.write_str(text);
        return ends;
    }
    let half = BYTES_SHORTENED_TEXT / 2;
    let start = &text[..text.floor_char_boundary(half - 1)];
    let end = &text[text.ceil_char_boundary(text.len() - half)..];
    let _ = write!(ends, "{start}\n{end}");
    ends
}
