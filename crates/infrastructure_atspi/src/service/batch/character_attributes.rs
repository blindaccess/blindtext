use std::fmt::Write as _;

use domain::{
    CharacterColor, CharacterFormat, CharacterLanguage, CharacterTypography, FontStyle, RangeText,
    UnderlineStyle,
};
use infrastructure_dbus::{Amount, Dictionary, MessageText};

use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual};
use crate::batch::{ArgumentsBatch, INTERFACE_PROPERTIES, METHOD_PROPERTIES_GET};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_TEXT, METHOD_ORG_A11Y_ATSPI_TEXT_GET_ATTRIBUTE_RUN,
    PROPERTY_ORG_A11Y_ATSPI_TEXT_CARET_OFFSET,
};
use crate::input_event::ReferenceObject;
use crate::service::{ErrorService, ServiceMirror};
use crate::toolkit::ToolkitAdapter;

mod composition;
mod paragraph;
mod strike;

const MAXIMUM_ATTRIBUTES: usize = 64;
const UNITS_PANGO_PER_PIXEL: f64 = 1024.0;

#[derive(Clone, Copy)]
enum FormatProvider {
    Atspi,
    Gtk,
}

impl FormatProvider {
    // Select the attribute units used by the provider.
    const fn from_toolkit_adapter(adapter: ToolkitAdapter) -> Self {
        match adapter {
            ToolkitAdapter::Gtk => Self::Gtk,
            ToolkitAdapter::Qt | ToolkitAdapter::Other | ToolkitAdapter::Unknown => Self::Atspi,
        }
    }

    fn audio_channel(self, input_value: &str) -> Option<u8> {
        match self {
            Self::Atspi => input_value.trim().parse().ok(),
            Self::Gtk => {
                let audio_channel: u16 = input_value.trim().parse().ok()?;
                u8::try_from((u32::from(audio_channel) + 128) / 257).ok()
            }
        }
    }

    fn displacement_vertical(self, input_value: &str) -> Option<f64> {
        let metric = f64::from(input_value.parse::<i32>().ok()?);
        Some(match self {
            Self::Atspi => metric,
            Self::Gtk => metric / UNITS_PANGO_PER_PIXEL,
        })
    }
}

pub enum StateAttributesCharacter {
    InProgress,
    Format,
    Unsuccessful,
}

pub struct SegmentFormat {
    pub value_format: CharacterFormat,
    pub range_extent: RangeText,
}

#[derive(Clone, Copy)]
enum Phase {
    Position,
    Format(i32),
}

pub struct RequestAttributesCharacter {
    individual: RequestIndividual,
    phase: Phase,
    range_segment: Option<SegmentFormat>,
}

impl Default for RequestAttributesCharacter {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestAttributesCharacter {
    #[must_use]
    pub fn new() -> Self {
        Self {
            individual: RequestIndividual::new(),
            phase: Phase::Position,
            range_segment: None,
        }
    }
}

impl RequestAttributesCharacter {
    pub fn take_segment(&mut self) -> Option<SegmentFormat> {
        self.range_segment.take()
    }
}

impl ServiceMirror {
    /// # Errors
    /// The provider is not available or the query could not be sent.
    pub fn start_attributes_character(
        &mut self,
        request: &mut RequestAttributesCharacter,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<(), ErrorService> {
        request.phase = Phase::Position;
        request.range_segment = None;
        self.send_individual(
            &mut request.individual,
            accessible_object,
            MethodIndividual {
                interface: INTERFACE_PROPERTIES,
                member: METHOD_PROPERTIES_GET,
                call_arguments: ArgumentsBatch::TwoTexts(
                    INTERFACE_ORG_A11Y_ATSPI_TEXT,
                    PROPERTY_ORG_A11Y_ATSPI_TEXT_CARET_OFFSET,
                ),
            },
        )
    }

    /// # Errors
    /// The query channel was closed or the request for the segment could not be sent.
    pub fn advance_attributes_character(
        &mut self,
        request: &mut RequestAttributesCharacter,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<StateAttributesCharacter, ErrorService> {
        let Phase::Format(item_position) = request.phase else {
            return self.advance_position_character(request, accessible_object);
        };
        // Use the same toolkit selection as the focus batch.
        let provider = FormatProvider::from_toolkit_adapter(
            self.label_of(accessible_object.sender)
                .map_or(ToolkitAdapter::Unknown, |label| label.toolkit_adapter()),
        );
        let end_point = self.advance_individual(&mut request.individual, |correspondence| {
            request.range_segment = read_format(correspondence, item_position, provider);
            request.range_segment.is_some()
        })?;
        Ok(match end_point {
            EndIndividual::InProgress => StateAttributesCharacter::InProgress,
            EndIndividual::Response(true) => StateAttributesCharacter::Format,
            EndIndividual::Response(false) | EndIndividual::Unsuccessful => {
                StateAttributesCharacter::Unsuccessful
            }
        })
    }

    fn advance_position_character(
        &mut self,
        request: &mut RequestAttributesCharacter,
        accessible_object: ReferenceObject<'_>,
    ) -> Result<StateAttributesCharacter, ErrorService> {
        match self.advance_individual(&mut request.individual, read_position)? {
            EndIndividual::InProgress => Ok(StateAttributesCharacter::InProgress),
            EndIndividual::Response(Some(item_position)) => {
                self.start_segment_attributes(request, accessible_object, item_position)?;
                Ok(StateAttributesCharacter::InProgress)
            }
            EndIndividual::Response(None) | EndIndividual::Unsuccessful => {
                Ok(StateAttributesCharacter::Unsuccessful)
            }
        }
    }

    /// # Errors
    /// The provider is not available or the query could not be sent.
    pub fn start_segment_attributes(
        &mut self,
        request: &mut RequestAttributesCharacter,
        accessible_object: ReferenceObject<'_>,
        item_position: i32,
    ) -> Result<(), ErrorService> {
        request.range_segment = None;
        self.send_individual(
            &mut request.individual,
            accessible_object,
            MethodIndividual {
                interface: INTERFACE_ORG_A11Y_ATSPI_TEXT,
                member: METHOD_ORG_A11Y_ATSPI_TEXT_GET_ATTRIBUTE_RUN,
                call_arguments: ArgumentsBatch::DisplacementWithDefaults(item_position),
            },
        )?;
        request.phase = Phase::Format(item_position);
        Ok(())
    }

    pub fn cancel_attributes_character(&mut self, request: &mut RequestAttributesCharacter) {
        request.range_segment = None;
        self.cancel_individual(&mut request.individual);
    }
}

pub(super) fn read_position(correspondence: &MessageText<'_>) -> Option<i32> {
    let mut input_values = correspondence.input_values();
    let Amount::Alternative(item_position) = input_values.next()?.ok()? else {
        return None;
    };
    let Amount::I32(item_position) = item_position.input_value().ok()? else {
        return None;
    };
    (item_position >= 0 && input_values.next().is_none()).then_some(item_position)
}

fn read_format(
    correspondence: &MessageText<'_>,
    item_position: i32,
    provider: FormatProvider,
) -> Option<SegmentFormat> {
    let (entries, range_extent) = read_segment(correspondence, item_position)?;
    let mut value_format = CharacterFormat::default();
    for (item_index, input_entry) in entries.enumerate() {
        if item_index == MAXIMUM_ATTRIBUTES {
            return None;
        }
        let (Amount::StringValue(keycode), Amount::StringValue(input_value)) = input_entry.ok()?
        else {
            return None;
        };
        let keycode = keycode.spoken_text().ok()?;
        let input_value = input_value.spoken_text().ok()?.trim();
        if keycode == "language" {
            value_format.language = CharacterLanguage::of_label(input_value);
        } else {
            save_attribute(&mut value_format, keycode, input_value, provider).ok()?;
        }
    }
    Some(SegmentFormat {
        value_format,
        range_extent,
    })
}

fn read_segment<'a>(
    correspondence: &MessageText<'a>,
    item_position: i32,
) -> Option<(Dictionary<'a>, RangeText)> {
    if correspondence
        .masthead()
        .data_fields
        .signature_body()
        .bytes()
        != b"a{ss}ii"
    {
        return None;
    }
    let mut input_values = correspondence.input_values();
    let (
        Some(Ok(Amount::Dictionary(entries))),
        Some(Ok(Amount::I32(startup_state))),
        Some(Ok(Amount::I32(end_point))),
        None,
    ) = (
        input_values.next(),
        input_values.next(),
        input_values.next(),
        input_values.next(),
    )
    else {
        return None;
    };
    Some((
        entries,
        range_of_format(startup_state, end_point, item_position)?,
    ))
}

fn range_of_format(startup_state: i32, end_point: i32, item_position: i32) -> Option<RangeText> {
    if !(startup_state..=end_point).contains(&item_position) {
        return None;
    }
    let startup_state = usize::try_from(startup_state).ok()?;
    let end_point = usize::try_from(end_point).ok()?;
    RangeText::new(startup_state, end_point, end_point).ok()
}

fn save_attribute(
    value_format: &mut CharacterFormat,
    keycode: &str,
    input_value: &str,
    provider: FormatProvider,
) -> std::fmt::Result {
    match keycode {
        "family-name" => save_family(&mut value_format.typography, input_value)?,
        "size" | "scale" | "rise" => {
            save_measurement_typographic(
                &mut value_format.typography,
                keycode,
                input_value,
                provider,
            );
        }
        "weight" => value_format.typography.weight = read_weight(input_value),
        "style" => value_format.typography.style = read_style(input_value),
        "underline" => value_format.decoration.underline = read_underline(input_value),
        "strikethrough" => {
            value_format.decoration.strike = strike::read_strike(input_value);
        }
        "bg-color" => value_format.colors.background = read_color(input_value, provider),
        "fg-color" => value_format.colors.first_flat = read_color(input_value, provider),
        _ => composition::store_value(value_format, keycode, input_value),
    }
    Ok(())
}

fn save_family(typography: &mut CharacterTypography, input_value: &str) -> std::fmt::Result {
    if input_value.len() <= 128 && !input_value.chars().any(char::is_control) {
        typography.family.clear();
        typography.family.write_str(input_value)?;
    }
    Ok(())
}

fn read_weight(input_value: &str) -> Option<u16> {
    input_value
        .parse()
        .ok()
        .filter(|weight| (1..=1_000).contains(weight))
}

fn save_measurement_typographic(
    typography: &mut CharacterTypography,
    keycode: &str,
    input_value: &str,
    provider: FormatProvider,
) {
    match keycode {
        "size" => typography.size_in_points = read_size(input_value),
        "scale" => {
            typography.scale_extent = input_value
                .parse()
                .ok()
                .filter(|scale_extent: &f64| scale_extent.is_finite() && *scale_extent >= 0.0);
        }
        "rise" => {
            typography.displacement_vertical_in_pixels =
                provider.displacement_vertical(input_value);
        }
        _ => {}
    }
}

fn read_color(input_value: &str, provider: FormatProvider) -> Option<CharacterColor> {
    let mut channels = input_value.split(',');
    let red = provider.audio_channel(channels.next()?)?;
    let green = provider.audio_channel(channels.next()?)?;
    let blue = provider.audio_channel(channels.next()?)?;
    if channels.next().is_some() {
        return None;
    }
    Some(CharacterColor { red, green, blue })
}

fn read_size(input_value: &str) -> Option<f64> {
    let points = input_value
        .strip_suffix("pt")
        .unwrap_or(input_value)
        .trim_end()
        .parse::<f64>()
        .ok()?;
    (points.is_finite() && points > 0.0 && points <= 10_000.0).then_some(points)
}

fn read_style(input_value: &str) -> Option<FontStyle> {
    match input_value {
        "normal" => Some(FontStyle::Normal),
        "italic" => Some(FontStyle::Italic),
        "oblique" => Some(FontStyle::Oblique),
        _ => None,
    }
}

fn read_underline(input_value: &str) -> Option<UnderlineStyle> {
    match input_value {
        "single" => Some(UnderlineStyle::Simple),
        "double" => Some(UnderlineStyle::Double),
        "low" => Some(UnderlineStyle::Low),
        "error" => Some(UnderlineStyle::Error),
        "none" | "" => None,
        // a line that nobody knows is still a line
        _ => Some(UnderlineStyle::Other),
    }
}

#[cfg(test)]
mod test_suite;
