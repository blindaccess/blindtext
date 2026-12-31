use std::fmt::Write as _;

use crate::{DecorationLines, Language, ParagraphFormat, TextFixed, VerticalAlign};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontStyle {
    Normal,
    Italic,
    Oblique,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnderlineStyle {
    Simple,
    Double,
    Low,
    Error,
    /// A line of a kind that this list does not have.
    Other,
}

// Visual effects reported on a run of characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontEffect {
    None,
    Engraved,
    Embossed,
    Outline,
}

// Whether a line crosses the text out. Without that attribute there is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StrikeThrough {
    #[default]
    No,
    Yes,
    /// The application says something of it that nobody understands.
    Unknown,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct TextDecoration {
    pub underline: Option<UnderlineStyle>,
    pub strike: StrikeThrough,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CharacterColor {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct CharacterColors {
    pub background: Option<CharacterColor>,
    pub first_flat: Option<CharacterColor>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontStretch {
    Normal,
    Condensed(FontStretchDegree),
    ExpandedState(FontStretchDegree),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontStretchDegree {
    Semi,
    Full,
    Extra,
    Ultra,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VariantCharacter {
    Normal,
    SmallCaps(SmallCapsScope),
    AllSmallCaps(SmallCapsScope),
    BoxSingle,
    UppercaseOfTitle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmallCapsScope {
    Lowercase,
    Everything,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlignment {
    Left,
    Right,
    Center,
    Justified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextDirection {
    LeftTORight,
    RightTOLeft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaselinePosition {
    LineBase,
    Superscript,
    Subscript,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharacterValidity {
    Valid,
    Invalid,
    SpellingError,
    GrammarError,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextWrapMode {
    NothingSelected,
    Character,
    Word,
    WordORCharacter,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct CharacterLayout {
    pub width: Option<FontStretch>,
    pub variant: Option<VariantCharacter>,
    pub alignment: Option<TextAlignment>,
    pub direction_value: Option<TextDirection>,
    pub item_position: Option<BaselinePosition>,
    pub setting: Option<TextWrapMode>,
    pub editable: Option<bool>,
    pub invisible: Option<bool>,
    pub validity_state: Option<CharacterValidity>,
    pub misspelled: bool,
    pub font_effect: Option<FontEffect>,
    pub text_shadow: Option<bool>,
    pub background_height_complete: Option<bool>,
    pub background_stipple: Option<bool>,
    pub foreground_stipple: Option<bool>,
    pub decoration_lines: Option<DecorationLines>,
    pub vertical_align: Option<VerticalAlign>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct DimensionsCharacter {
    pub indentation: Option<i32>,
    pub margin_left: Option<i32>,
    pub margin_right: Option<i32>,
    pub space_above_lines: Option<i32>,
    pub space_under_lines: Option<i32>,
    pub space_between_lines_adjusted: Option<i32>,
}

const MAXIMUM_BYTES_LANGUAGE: usize = 64;

#[derive(PartialEq, Eq)]
pub struct CharacterLanguage(TextFixed<MAXIMUM_BYTES_LANGUAGE>);

impl CharacterLanguage {
    #[must_use]
    pub fn of_label(accessible_label: &str) -> Option<Self> {
        normalize_label(accessible_label).map(Self)
    }
    #[must_use]
    pub fn accessible_label(&self) -> &str {
        self.0.as_str()
    }
}

fn normalize_label(accessible_label: &str) -> Option<TextFixed<MAXIMUM_BYTES_LANGUAGE>> {
    if accessible_label.len() > MAXIMUM_BYTES_LANGUAGE {
        return None;
    }
    let mut spoken_text = TextFixed::new();
    for character in Language::new(accessible_label)
        .ok()?
        .accessible_label()
        .chars()
    {
        spoken_text
            .write_char(character.to_ascii_lowercase())
            .ok()?;
    }
    (spoken_text.as_str() != "und").then_some(spoken_text)
}

#[derive(Default, PartialEq)]
pub struct CharacterTypography {
    pub family: TextFixed<128>,
    pub size_in_points: Option<f64>,
    pub scale_extent: Option<f64>,
    pub displacement_vertical_in_pixels: Option<f64>,
    pub rotation_degrees: Option<f64>,
    pub weight: Option<u16>,
    pub style: Option<FontStyle>,
}

#[derive(Default, PartialEq)]
pub struct CharacterFormat {
    pub typography: CharacterTypography,
    pub decoration: TextDecoration,
    pub colors: CharacterColors,
    pub language: Option<CharacterLanguage>,
    pub composition: CharacterLayout,
    pub paragraph: ParagraphFormat,
    pub dimensions: DimensionsCharacter,
}

impl CharacterFormat {
    /// says whether the span carries the spelling-error mark, by attribute or by validity.
    #[must_use]
    pub fn is_misspelled(&self) -> bool {
        self.composition.is_misspelled()
    }
}

impl CharacterLayout {
    /// The same, for the part of the format that has the mark.
    #[must_use]
    pub fn is_misspelled(&self) -> bool {
        self.misspelled || self.validity_state == Some(CharacterValidity::SpellingError)
    }
}

#[cfg(test)]
mod test_suite {
    use super::{CharacterFormat, CharacterValidity};

    // the mark comes via text-spelling or via the validity of the text.
    #[test]
    fn misspelling_comes_from_attribute_or_validity() {
        let mut format = CharacterFormat::default();
        assert!(!format.is_misspelled());
        format.composition.misspelled = true;
        assert!(format.is_misspelled());
        format.composition.misspelled = false;
        format.composition.validity_state = Some(CharacterValidity::SpellingError);
        assert!(format.is_misspelled());
        format.composition.validity_state = Some(CharacterValidity::GrammarError);
        assert!(!format.is_misspelled());
    }
}
