use domain::StrikeThrough;
use infrastructure_dbus::{
    DataFields, Flags, MethodSignature, OrderBytes, TypeMessage, TypeUnique, WriterMessage,
};

use super::{
    CharacterColor, FontStyle, FormatProvider, MAXIMUM_ATTRIBUTES, MessageText, UnderlineStyle,
    read_format,
};
use crate::toolkit::ToolkitAdapter;

fn response(entries: &[(&str, &str)], startup_state: i32, end_point: i32) -> Vec<u8> {
    let mut bytes = vec![0; 8192];
    let data_fields = DataFields {
        serial_response: Some(1),
        signature: Some(MethodSignature::new(b"a{ss}ii").unwrap()),
        ..DataFields::default()
    };
    let mut correspondence = WriterMessage::new(
        &mut bytes,
        OrderBytes::Small,
        (TypeMessage::ReturnMethod, Flags::default()),
        2,
        &data_fields,
    )
    .unwrap();
    let message_body = correspondence.message_body();
    let dictionary = message_body
        .open_list(TypeUnique::new(b"(ss)").unwrap())
        .unwrap();
    for (keycode, input_value) in entries {
        message_body.open_structure().unwrap();
        message_body.write_string(keycode).unwrap();
        message_body.write_string(input_value).unwrap();
        message_body.close_structure();
    }
    message_body.close_list(dictionary).unwrap();
    message_body.write_i32(startup_state).unwrap();
    message_body.write_i32(end_point).unwrap();
    correspondence.complete().unwrap().to_vec()
}

#[test]
fn collects_segment_attributes_at_requested_position() {
    let bytes = response(
        &[
            ("bg-color", "0, 128, 255"),
            ("fg-color", "255,0,1"),
            ("weight", "700"),
            ("style", "italic"),
            ("language", "es-AR"),
            ("underline", "double"),
            ("strikethrough", "true"),
            ("invalid", "false"),
            ("size", "16.5pt"),
            ("scale", "1.25"),
            ("family-name", "DejaVu Sans"),
            ("desconocido", "otro"),
        ],
        2,
        6,
    );
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    let value_format = read_format(&correspondence, 4, FormatProvider::Atspi)
        .unwrap()
        .value_format;
    assert_eq!(value_format.colors.background.unwrap().green, 128);
    assert_eq!(value_format.colors.first_flat.unwrap().blue, 1);
    assert_eq!(value_format.typography.family.as_str(), "DejaVu Sans");
    assert_eq!(value_format.typography.size_in_points, Some(16.5));
    assert_eq!(value_format.typography.scale_extent, Some(1.25));
    assert_eq!(value_format.typography.weight, Some(700));
    assert_eq!(value_format.typography.style, Some(FontStyle::Italic));
    assert_eq!(
        value_format
            .language
            .as_ref()
            .map(domain::CharacterLanguage::accessible_label),
        Some("es-ar")
    );
    assert_eq!(
        value_format.decoration.underline,
        Some(UnderlineStyle::Double)
    );
    assert_eq!(value_format.decoration.strike, StrikeThrough::Yes);
    assert_eq!(
        value_format.composition.validity_state,
        Some(domain::CharacterValidity::Valid)
    );
    assert!(read_format(&correspondence, 1, FormatProvider::Atspi).is_none());
    assert!(read_format(&correspondence, 7, FormatProvider::Atspi).is_none());
}

// A spelling marker can coexist with a separate validity warning.
#[test]
fn reads_the_exact_spelling_marker_without_overwriting_validity() {
    for (input_value, misspelled) in [("misspelled", true), ("false", false), ("unknown", false)] {
        let bytes = response(
            &[("text-spelling", input_value), ("invalid", "grammar")],
            2,
            4,
        );
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let layout = read_format(&correspondence, 2, FormatProvider::Atspi)
            .unwrap()
            .value_format
            .composition;
        assert_eq!(layout.misspelled, misspelled);
        assert_eq!(
            layout.validity_state,
            Some(domain::CharacterValidity::GrammarError)
        );
    }
}

// Treat explicit absence and unsupported effects as different inputs.
#[test]
fn reads_font_effects_and_shadow_from_the_text_run() {
    use domain::FontEffect;

    for (effect, shadow, expected_effect, expected_shadow) in [
        ("none", "none", Some(FontEffect::None), Some(false)),
        ("engrave", "black", Some(FontEffect::Engraved), Some(true)),
        ("emboss", "none", Some(FontEffect::Embossed), Some(false)),
        ("outline", "black", Some(FontEffect::Outline), Some(true)),
        ("other", "orange", None, None),
    ] {
        let bytes = response(&[("font-effect", effect), ("text-shadow", shadow)], 0, 2);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let layout = read_format(&correspondence, 0, FormatProvider::Atspi)
            .unwrap()
            .value_format
            .composition;
        assert_eq!(layout.font_effect, expected_effect);
        assert_eq!(layout.text_shadow, expected_shadow);
    }
}

// Preserve signed degrees, fractions, and a reported zero.
#[test]
fn reads_only_finite_text_rotation_degrees() {
    for (supplied, expected) in [
        ("0", Some(0.0)),
        ("-17.5", Some(-17.5)),
        ("90", Some(90.0)),
        ("inf", None),
        ("NaN", None),
        ("90px", None),
    ] {
        let bytes = response(&[("text-rotation", supplied)], 0, 2);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let format = read_format(&correspondence, 0, FormatProvider::Atspi)
            .unwrap()
            .value_format;
        assert_eq!(format.typography.rotation_degrees, expected);
    }
}

#[test]
fn preserves_provider_zero_scale() {
    let bytes = response(&[("scale", "0")], 0, 1);
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    let range_segment = read_format(&correspondence, 0, FormatProvider::Atspi).unwrap();
    assert_eq!(
        range_segment.value_format.typography.scale_extent,
        Some(0.0)
    );
}

#[test]
fn never_reads_more_than_allowed_attributes() {
    let bytes = response(&[("weight", "700"); MAXIMUM_ATTRIBUTES + 1], 0, 1);
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    assert!(read_format(&correspondence, 0, FormatProvider::Atspi).is_none());
}

#[test]
fn discards_values_with_invalid_format() {
    let bytes = response(
        &[
            ("bg-color", "0,256,0"),
            ("fg-color", "1,2,3,4"),
            ("size", "NaN"),
            ("scale", "inf"),
            ("weight", "4000"),
            ("family-name", "Familia\ninválida"),
            ("style", "desconocido"),
            ("language", "a_b"),
            ("underline", "desconocido"),
            ("strikethrough", "1"),
            ("indent", "2147483648"),
            ("invisible", "a veces"),
            ("invalid", "desconocido"),
            ("left-margin", "auto"),
            ("pixels-above-lines", "-1"),
        ],
        0,
        1,
    );
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    let value_format = read_format(&correspondence, 0, FormatProvider::Atspi)
        .unwrap()
        .value_format;
    assert!(value_format.colors.background.is_none());
    assert!(value_format.colors.first_flat.is_none());
    assert!(value_format.typography.family.is_empty());
    assert_eq!(value_format.typography.size_in_points, None);
    assert_eq!(value_format.typography.scale_extent, None);
    assert_eq!(value_format.typography.weight, None);
    assert_eq!(value_format.typography.style, None);
    assert!(value_format.language.is_none());
    // there is a line, although nobody knows of which kind
    assert_eq!(
        value_format.decoration.underline,
        Some(UnderlineStyle::Other)
    );
    assert_eq!(value_format.decoration.strike, StrikeThrough::Yes);
    assert!(value_format.dimensions.indentation.is_none());
    assert_eq!(value_format.composition.invisible, None);
    assert_eq!(value_format.composition.validity_state, None);
    assert!(value_format.dimensions.margin_left.is_none());
    assert!(value_format.dimensions.space_above_lines.is_none());
}

#[test]
fn decodes_negative_indent_and_distinguishes_zero_from_missing_margin() {
    let bytes = response(&[("indent", "-12"), ("right-margin", "0")], 0, 2);
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    let range_segment = read_format(&correspondence, 1, FormatProvider::Atspi).unwrap();
    let dimensions = range_segment.value_format.dimensions;
    assert_eq!(dimensions.indentation, Some(-12));
    assert_eq!(dimensions.margin_left, None);
    assert_eq!(dimensions.margin_right, Some(0));
}

#[test]
fn normalizes_offset_according_to_provider() {
    for (input_value, provider, anticipated) in [
        ("1536", FormatProvider::Gtk, Some(1.5)),
        ("-2048", FormatProvider::Gtk, Some(-2.0)),
        ("-2", FormatProvider::Atspi, Some(-2.0)),
        ("0", FormatProvider::Gtk, Some(0.0)),
        ("inf", FormatProvider::Gtk, None),
    ] {
        let bytes = response(&[("rise", input_value)], 0, 2);
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let value_format = read_format(&correspondence, 1, provider)
            .unwrap()
            .value_format;
        assert_eq!(
            value_format.typography.displacement_vertical_in_pixels,
            anticipated
        );
    }
}

#[test]
fn distinguishes_position_from_offset_relative_to_base_line() {
    let bytes = response(&[("text-position", "sub"), ("rise", "-2048")], 0, 2);
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    let value_format = read_format(&correspondence, 1, FormatProvider::Gtk)
        .unwrap()
        .value_format;
    assert_eq!(
        value_format.composition.item_position,
        Some(domain::BaselinePosition::Subscript)
    );
    assert_eq!(
        value_format.typography.displacement_vertical_in_pixels,
        Some(-2.0)
    );
}

#[test]
fn converts_16_bit_gtk_palette_without_confusing_web_palette() {
    let bytes = response(
        &[("fg-color", "65535,32768,255"), ("bg-color", "1,2,3")],
        0,
        2,
    );
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    let scale_extent =
        FormatProvider::from_toolkit_adapter(ToolkitAdapter::from_toolkit_name(Some("GTK")));
    let colors = read_format(&correspondence, 1, scale_extent)
        .unwrap()
        .value_format
        .colors;
    assert_eq!(
        colors.first_flat,
        Some(CharacterColor {
            red: 255,
            green: 128,
            blue: 1
        })
    );
    assert_eq!(
        colors.background,
        Some(CharacterColor {
            red: 0,
            green: 0,
            blue: 0
        })
    );
}

// Stipple flags accept only the boolean values of the ATK attribute set.
#[test]
fn reads_background_and_foreground_stipple() {
    for (background, foreground, expected_background, expected_foreground) in [
        ("true", "false", Some(true), Some(false)),
        ("false", "true", Some(false), Some(true)),
        ("yes", "1", None, None),
    ] {
        let bytes = response(
            &[("bg-stipple", background), ("fg-stipple", foreground)],
            0,
            2,
        );
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let layout = read_format(&correspondence, 0, FormatProvider::Atspi)
            .unwrap()
            .value_format
            .composition;
        assert_eq!(layout.background_stipple, expected_background);
        assert_eq!(layout.foreground_stipple, expected_foreground);
    }
}

// Writer reports paragraph style, line height, writing mode, decoration and alignment.
#[test]
fn reads_the_paragraph_and_line_attributes_of_writer() {
    use domain::{DecorationLines, LineHeight, VerticalAlign, WritingMode};

    let bytes = response(
        &[
            ("paragraph-style", "Text Body"),
            ("line-height", "150%"),
            ("writing-mode", "rl-tb"),
            ("text-decoration", "underline line-through"),
            ("vertical-align", "super"),
        ],
        0,
        2,
    );
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    let value_format = read_format(&correspondence, 0, FormatProvider::Atspi)
        .unwrap()
        .value_format;
    assert_eq!(value_format.paragraph.style_name.as_str(), "Text Body");
    assert_eq!(
        value_format.paragraph.line_height,
        Some(LineHeight::Percent(150))
    );
    assert_eq!(
        value_format.paragraph.writing_mode,
        Some(WritingMode::RightToLeftTopToBottom)
    );
    assert_eq!(
        value_format.composition.decoration_lines,
        Some(DecorationLines {
            underline: true,
            line_through: true,
            ..DecorationLines::default()
        })
    );
    assert_eq!(
        value_format.composition.vertical_align,
        Some(VerticalAlign::Superscript)
    );
}

// Fixed heights round to tenths of a millimetre and unknown words are dropped.
#[test]
fn reads_fixed_line_height_and_rejects_unknown_values() {
    use domain::LineHeight;

    let bytes = response(
        &[
            ("line-height", "4.23mm"),
            ("writing-mode", "diagonal"),
            ("text-decoration", "underline wavy"),
            ("vertical-align", "high"),
        ],
        0,
        2,
    );
    let correspondence = MessageText::decode_message(&bytes).unwrap();
    let value_format = read_format(&correspondence, 0, FormatProvider::Atspi)
        .unwrap()
        .value_format;
    assert_eq!(
        value_format.paragraph.line_height,
        Some(LineHeight::TenthsOfMillimetre(42))
    );
    assert!(value_format.paragraph.writing_mode.is_none());
    assert!(value_format.composition.decoration_lines.is_none());
    assert!(value_format.composition.vertical_align.is_none());
}
