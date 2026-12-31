use std::fmt::{self, Write};

use domain::{
    BaselinePosition, CharacterFormat, CharacterLayout, CharacterValidity, FontEffect, FontStretch,
    FontStretchDegree, SmallCapsScope, TextAlignment, TextDirection, TextWrapMode,
    VariantCharacter,
};

use crate::language::SessionLanguage;

use super::FormatSpeech;

type Change = (&'static str, (Option<&'static str>, Option<&'static str>));
type Value = fn(CharacterLayout, SessionLanguage) -> Option<&'static str>;

// Resolve recognized layout attributes in presentation order.
const ATTRIBUTES: [(&str, &str, Value); 15] = [
    (
        "Ancho tipográfico",
        "Font stretch",
        |value_format, language| value_format.width.map(|value| name_width(value, language)),
    ),
    ("Variante", "Variant", |value_format, language| {
        value_format
            .variant
            .map(|value| name_variant(value, language))
    }),
    ("Alineación", "Alignment", |value_format, language| {
        value_format
            .alignment
            .map(|value| name_alignment(value, language))
    }),
    (
        "Dirección del texto",
        "Text direction",
        |value_format, language| {
            value_format
                .direction_value
                .map(|value| name_direction(value, language))
        },
    ),
    (
        "Posición del texto",
        "Text position",
        |value_format, language| {
            value_format
                .item_position
                .map(|value| name_position(value, language))
        },
    ),
    (
        "Ajuste de línea",
        "Line wrapping",
        |value_format, language| {
            value_format
                .setting
                .map(|value| name_setting(value, language))
        },
    ),
    ("Editable", "Editable", |value_format, language| {
        value_format
            .editable
            .map(|value| name_boolean(value, language))
    }),
    (
        "Texto invisible",
        "Invisible text",
        |value_format, language| {
            value_format
                .invisible
                .map(|value| name_boolean(value, language))
        },
    ),
    (
        "Validez del texto",
        "Text validity",
        |value_format, language| {
            value_format
                .validity_state
                .map(|value| validity_name(value, language))
        },
    ),
    ("Ortografía", "Spelling", |value_format, language| {
        (value_format.misspelled
            && value_format.validity_state != Some(CharacterValidity::SpellingError))
        .then(|| language.text("incorrecta", "misspelled"))
    }),
    (
        "Efecto tipográfico",
        "Font effect",
        |value_format, language| {
            value_format
                .font_effect
                .map(|effect| name_font_effect(effect, language))
        },
    ),
    (
        "Sombra del texto",
        "Text shadow",
        |value_format, language| {
            value_format.text_shadow.map(|shadow| {
                if shadow {
                    language.text("negra", "black")
                } else {
                    language.text("ninguna", "none")
                }
            })
        },
    ),
    (
        "Fondo a altura de línea",
        "Full-height background",
        |value_format, language| {
            value_format
                .background_height_complete
                .map(|value| name_boolean(value, language))
        },
    ),
    (
        "Fondo con trama",
        "Background stipple",
        |value_format, language| {
            value_format
                .background_stipple
                .map(|value| name_boolean(value, language))
        },
    ),
    (
        "Texto con trama",
        "Foreground stipple",
        |value_format, language| {
            value_format
                .foreground_stipple
                .map(|value| name_boolean(value, language))
        },
    ),
];

// The same mistake may be told by its mark, by the validity or by both. While it goes on, another way of
// telling it is not a change.
fn with_same_mistake(mut layout: CharacterLayout) -> CharacterLayout {
    layout.misspelled = false;
    layout
        .validity_state
        .get_or_insert(CharacterValidity::SpellingError);
    layout
}

pub(super) fn attributes(
    mut current_item: CharacterLayout,
    mut previous: CharacterLayout,
    language: SessionLanguage,
) -> impl Iterator<Item = Change> {
    if current_item.is_misspelled() && previous.is_misspelled() {
        (current_item, previous) = (with_same_mistake(current_item), with_same_mistake(previous));
    }
    ATTRIBUTES
        .into_iter()
        .map(move |(spanish, english, value)| {
            (
                language.text(spanish, english),
                (value(current_item, language), value(previous, language)),
            )
        })
}

fn name_boolean(input_value: bool, language: SessionLanguage) -> &'static str {
    if input_value {
        language.text("sí", "yes")
    } else {
        "no"
    }
}

type Dimension = fn(&CharacterFormat) -> Option<f64>;

const DIMENSIONS: [(&str, &str, Dimension); 7] = [
    (
        "Sangría del párrafo",
        "Paragraph indentation",
        |value_format| value_format.dimensions.indentation.map(f64::from),
    ),
    ("Margen izquierdo", "Left margin", |value_format| {
        value_format.dimensions.margin_left.map(f64::from)
    }),
    ("Margen derecho", "Right margin", |value_format| {
        value_format.dimensions.margin_right.map(f64::from)
    }),
    (
        "Espacio sobre las líneas",
        "Space above lines",
        |value_format| value_format.dimensions.space_above_lines.map(f64::from),
    ),
    (
        "Espacio bajo las líneas",
        "Space below lines",
        |value_format| value_format.dimensions.space_under_lines.map(f64::from),
    ),
    (
        "Espacio entre líneas ajustadas",
        "Space between wrapped lines",
        |value_format| {
            value_format
                .dimensions
                .space_between_lines_adjusted
                .map(f64::from)
        },
    ),
    (
        "Desplazamiento vertical",
        "Vertical offset",
        |value_format| value_format.typography.displacement_vertical_in_pixels,
    ),
];

pub(super) fn write_dimensions(
    speech: &mut FormatSpeech<'_, impl Write>,
    current_item: &CharacterFormat,
    previous: Option<&CharacterFormat>,
) -> fmt::Result {
    for (spanish, english, read) in DIMENSIONS {
        let current = read(current_item);
        if current != previous.and_then(read) {
            speech.label(speech.language.text(spanish, english))?;
            write_pixels(speech, current)?;
        }
    }
    write_rotation(speech, current_item, previous)?;
    super::paragraph::write_paragraph(speech, current_item, previous)
}

// Report the current angle or its removal from the run.
fn write_rotation(
    speech: &mut FormatSpeech<'_, impl Write>,
    current: &CharacterFormat,
    previous: Option<&CharacterFormat>,
) -> fmt::Result {
    let angle = current.typography.rotation_degrees;
    if angle == previous.and_then(|format| format.typography.rotation_degrees) {
        return Ok(());
    }
    speech.label(speech.language.text("Rotación del texto", "Text rotation"))?;
    let Some(angle) = angle else {
        return speech.output.write_str(speech.not_reported());
    };
    speech.number(angle)?;
    let unit = if matches!(angle, 1.0 | -1.0) {
        speech.language.text(" grado", " degree")
    } else {
        speech.language.text(" grados", " degrees")
    };
    speech.output.write_str(unit)
}

fn write_pixels(speech: &mut FormatSpeech<'_, impl Write>, value: Option<f64>) -> fmt::Result {
    let Some(pixels) = value else {
        return speech.output.write_str(speech.not_reported());
    };
    speech.number(pixels)?;
    let unit = if matches!(pixels, 1.0 | -1.0) {
        speech.language.text(" píxel", " pixel")
    } else {
        speech.language.text(" píxeles", " pixels")
    };
    speech.output.write_str(unit)
}

fn name_width(width: FontStretch, language: SessionLanguage) -> &'static str {
    match width {
        FontStretch::Normal => "normal",
        FontStretch::Condensed(degree) => name_condensed(degree, language),
        FontStretch::ExpandedState(degree) => name_expanded(degree, language),
    }
}

fn name_condensed(degree: FontStretchDegree, language: SessionLanguage) -> &'static str {
    match degree {
        FontStretchDegree::Semi => language.text("semicondensado", "semi-condensed"),
        FontStretchDegree::Full => language.text("condensado", "condensed"),
        FontStretchDegree::Extra => language.text("extracondensado", "extra-condensed"),
        FontStretchDegree::Ultra => language.text("ultracondensado", "ultra-condensed"),
    }
}

fn name_expanded(degree: FontStretchDegree, language: SessionLanguage) -> &'static str {
    match degree {
        FontStretchDegree::Semi => language.text("semiexpandido", "semi-expanded"),
        FontStretchDegree::Full => language.text("expandido", "expanded"),
        FontStretchDegree::Extra => language.text("extraexpandido", "extra-expanded"),
        FontStretchDegree::Ultra => language.text("ultraexpandido", "ultra-expanded"),
    }
}

fn name_variant(variant: VariantCharacter, language: SessionLanguage) -> &'static str {
    match variant {
        VariantCharacter::Normal => "normal",
        VariantCharacter::SmallCaps(scope_range) => name_small_caps(scope_range, language),
        VariantCharacter::AllSmallCaps(scope_range) => name_versalitas_small(scope_range, language),
        VariantCharacter::BoxSingle => language.text("caja única", "unicase"),
        VariantCharacter::UppercaseOfTitle => {
            language.text("mayúsculas de título", "titling capitals")
        }
    }
}

fn name_small_caps(scope_range: SmallCapsScope, language: SessionLanguage) -> &'static str {
    match scope_range {
        SmallCapsScope::Lowercase => language.text("versalitas", "small caps"),
        SmallCapsScope::Everything => language.text("todo en versalitas", "all small caps"),
    }
}

fn name_versalitas_small(scope_range: SmallCapsScope, language: SessionLanguage) -> &'static str {
    match scope_range {
        SmallCapsScope::Lowercase => language.text("versalitas pequeñas", "petite caps"),
        SmallCapsScope::Everything => {
            language.text("todo en versalitas pequeñas", "all petite caps")
        }
    }
}

fn name_alignment(alignment: TextAlignment, language: SessionLanguage) -> &'static str {
    match alignment {
        TextAlignment::Left => language.text("izquierda", "left"),
        TextAlignment::Right => language.text("derecha", "right"),
        TextAlignment::Center => language.text("centrada", "centered"),
        TextAlignment::Justified => language.text("justificada", "justified"),
    }
}

fn name_direction(direction_value: TextDirection, language: SessionLanguage) -> &'static str {
    match direction_value {
        TextDirection::LeftTORight => language.text("de izquierda a derecha", "left to right"),
        TextDirection::RightTOLeft => language.text("de derecha a izquierda", "right to left"),
    }
}

fn name_position(item_position: BaselinePosition, language: SessionLanguage) -> &'static str {
    match item_position {
        BaselinePosition::LineBase => language.text("línea base", "baseline"),
        BaselinePosition::Superscript => language.text("superíndice", "superscript"),
        BaselinePosition::Subscript => language.text("subíndice", "subscript"),
    }
}

// Name the reported font effect in the session language.
fn name_font_effect(effect: FontEffect, language: SessionLanguage) -> &'static str {
    match effect {
        FontEffect::None => language.text("ninguno", "none"),
        FontEffect::Engraved => language.text("grabado", "engraved"),
        FontEffect::Embossed => language.text("relieve", "embossed"),
        FontEffect::Outline => language.text("contorno", "outline"),
    }
}

fn validity_name(validity_state: CharacterValidity, language: SessionLanguage) -> &'static str {
    match validity_state {
        CharacterValidity::Valid => language.text("válido", "valid"),
        CharacterValidity::Invalid => language.text("inválido", "invalid"),
        CharacterValidity::SpellingError => language.text("error ortográfico", "spelling error"),
        CharacterValidity::GrammarError => language.text("error gramatical", "grammar error"),
    }
}

fn name_setting(setting: TextWrapMode, language: SessionLanguage) -> &'static str {
    match setting {
        TextWrapMode::NothingSelected => language.text("sin ajuste", "no wrapping"),
        TextWrapMode::Character => language.text("por carácter", "by character"),
        TextWrapMode::Word => language.text("por palabra", "by word"),
        TextWrapMode::WordORCharacter => {
            language.text("por palabra o carácter", "by word or character")
        }
    }
}
