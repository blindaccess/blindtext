use domain::{
    BaselinePosition, CharacterFormat, CharacterValidity, DimensionsCharacter, FontEffect,
    FontStretch, FontStretchDegree, SmallCapsScope, TextAlignment, TextDirection, TextWrapMode,
    VariantCharacter,
};

// Decode layout attributes from the accessible text run.
pub(super) fn store_value(value_format: &mut CharacterFormat, keycode: &str, input_value: &str) {
    match keycode {
        "stretch" => value_format.composition.width = read_width(input_value),
        "variant" => value_format.composition.variant = read_variant(input_value),
        "justification" => value_format.composition.alignment = read_alignment(input_value),
        "direction" => value_format.composition.direction_value = read_direction(input_value),
        "text-position" => value_format.composition.item_position = read_position(input_value),
        "wrap-mode" => value_format.composition.setting = read_setting(input_value),
        "text-rotation" => value_format.typography.rotation_degrees = read_rotation(input_value),
        "text-spelling" => value_format.composition.misspelled = input_value == "misspelled",
        _ => save_property(value_format, keycode, input_value),
    }
}

fn save_property(value_format: &mut CharacterFormat, keycode: &str, input_value: &str) {
    match keycode {
        "invalid" => value_format.composition.validity_state = read_validity(input_value),
        "font-effect" => value_format.composition.font_effect = read_font_effect(input_value),
        "text-shadow" => value_format.composition.text_shadow = read_text_shadow(input_value),
        "indent" => value_format.dimensions.indentation = input_value.parse().ok(),
        "left-margin" => value_format.dimensions.margin_left = input_value.parse().ok(),
        "right-margin" => value_format.dimensions.margin_right = input_value.parse().ok(),
        _ => save_flag(value_format, keycode, input_value),
    }
}

// Decode the attributes whose value is a plain boolean.
fn save_flag(value_format: &mut CharacterFormat, keycode: &str, input_value: &str) {
    let layout = &mut value_format.composition;
    let flag = match keycode {
        "editable" => &mut layout.editable,
        "invisible" => &mut layout.invisible,
        "bg-stipple" => &mut layout.background_stipple,
        "fg-stipple" => &mut layout.foreground_stipple,
        "bg-full-height" => &mut layout.background_height_complete,
        _ => return super::paragraph::save_extended(value_format, keycode, input_value),
    };
    *flag = input_value.parse().ok();
}

pub(super) fn save_spacing(dimensions: &mut DimensionsCharacter, keycode: &str, input_value: &str) {
    let metric = match keycode {
        "pixels-above-lines" => &mut dimensions.space_above_lines,
        "pixels-below-lines" => &mut dimensions.space_under_lines,
        "pixels-inside-wrap" => &mut dimensions.space_between_lines_adjusted,
        _ => return,
    };
    *metric = input_value.parse().ok().filter(|pixels| *pixels >= 0);
}

// Decode the effect names exposed by the ATK bridge.
fn read_font_effect(input_value: &str) -> Option<FontEffect> {
    match input_value {
        "none" => Some(FontEffect::None),
        "engrave" => Some(FontEffect::Engraved),
        "emboss" => Some(FontEffect::Embossed),
        "outline" => Some(FontEffect::Outline),
        _ => None,
    }
}

// Decode the supported shadow values.
fn read_text_shadow(input_value: &str) -> Option<bool> {
    match input_value {
        "none" => Some(false),
        "black" => Some(true),
        _ => None,
    }
}

// Accept finite rotation angles in degrees.
fn read_rotation(input_value: &str) -> Option<f64> {
    input_value
        .parse::<f64>()
        .ok()
        .filter(|angle| angle.is_finite())
}

fn read_width(input_value: &str) -> Option<FontStretch> {
    let (degree, width) = input_value
        .rsplit_once(['-', '_'])
        .unwrap_or(("", input_value));
    let degree = read_degree(degree, width == input_value)?;
    match width {
        "normal" if degree == FontStretchDegree::Full => Some(FontStretch::Normal),
        "condensed" => Some(FontStretch::Condensed(degree)),
        "expanded" => Some(FontStretch::ExpandedState(degree)),
        _ => None,
    }
}

fn read_degree(degree: &str, without_prefix: bool) -> Option<FontStretchDegree> {
    match degree {
        "" if without_prefix => Some(FontStretchDegree::Full),
        "semi" => Some(FontStretchDegree::Semi),
        "extra" => Some(FontStretchDegree::Extra),
        "ultra" => Some(FontStretchDegree::Ultra),
        _ => None,
    }
}

const VARIANTS: &[(&str, VariantCharacter)] = &[
    ("normal", VariantCharacter::Normal),
    (
        "small_caps",
        VariantCharacter::Versalitas(SmallCapsScope::Lowercase),
    ),
    (
        "all_small_caps",
        VariantCharacter::Versalitas(SmallCapsScope::Everything),
    ),
    (
        "petite_caps",
        VariantCharacter::VersalitasSmall(SmallCapsScope::Lowercase),
    ),
    (
        "all_petite_caps",
        VariantCharacter::VersalitasSmall(SmallCapsScope::Everything),
    ),
    ("unicase", VariantCharacter::BoxSingle),
    ("title_caps", VariantCharacter::UppercaseOfTitle),
];

fn read_variant(input_value: &str) -> Option<VariantCharacter> {
    let bytes = input_value
        .bytes()
        .map(|byte| if byte == b'-' { b'_' } else { byte });
    VARIANTS
        .iter()
        .find_map(|(keycode, variant)| bytes.clone().eq(keycode.bytes()).then_some(*variant))
}

fn read_alignment(input_value: &str) -> Option<TextAlignment> {
    match input_value {
        "left" => Some(TextAlignment::Left),
        "right" => Some(TextAlignment::Right),
        "center" => Some(TextAlignment::Center),
        "fill" | "justify" => Some(TextAlignment::Justified),
        _ => None,
    }
}

fn read_direction(input_value: &str) -> Option<TextDirection> {
    match input_value {
        "ltr" => Some(TextDirection::LeftTORight),
        "rtl" => Some(TextDirection::RightTOLeft),
        _ => None,
    }
}

fn read_position(input_value: &str) -> Option<BaselinePosition> {
    match input_value {
        "baseline" => Some(BaselinePosition::LineBase),
        "super" => Some(BaselinePosition::Superscript),
        "sub" => Some(BaselinePosition::Subscript),
        _ => None,
    }
}

fn read_validity(input_value: &str) -> Option<CharacterValidity> {
    match input_value {
        "false" => Some(CharacterValidity::Valid),
        "true" => Some(CharacterValidity::Invalid),
        "spelling" => Some(CharacterValidity::SpellingError),
        "grammar" => Some(CharacterValidity::GrammarError),
        _ => None,
    }
}

fn read_setting(input_value: &str) -> Option<TextWrapMode> {
    match input_value {
        "none" => Some(TextWrapMode::NothingSelected),
        "char" => Some(TextWrapMode::Character),
        "word" => Some(TextWrapMode::Word),
        "word-char" => Some(TextWrapMode::WordORCharacter),
        _ => None,
    }
}
