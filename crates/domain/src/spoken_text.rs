//! Units and positions of text expressed in Unicode characters, not bytes.

/// Unit that can be requested when navigating through a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnitText {
    Character,
    Word,
    Sentence,
    Line,
    Paragraph,
}

/// Editing operation confirmed by a change in the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditionConfirmed {
    Duplicate,
    Erasure,
    Cutoff,
    Stuck,
}

/// Technical error when validating a text position or range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum ErrorPositionText {
    #[error("texto.inicio_mayor_que_fin")]
    StartGreaterThatEnd,
    #[error("texto.fuera_de_texto")]
    OutsideOfText,
}

/// Half-open character interval `[inicio, fin)`.
///
/// `longitud_texto` and both ends count `char` values; therefore they do not necessarily match the
/// byte indices of a UTF-8 string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RangeText {
    startup_state: usize,
    end_point: usize,
}

impl RangeText {
    /// Builds a valid range within a text of `longitud_texto` characters.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorPosicionTexto::InicioMayorQueFin`] if `inicio` exceeds `fin`, or
    /// [`ErrorPosicionTexto::FueraDeTexto`] if `fin` exceeds the length of the text.
    pub fn new_item(
        startup_state: usize,
        end_point: usize,
        length_text: usize,
    ) -> Result<Self, ErrorPositionText> {
        if startup_state > end_point {
            return Err(ErrorPositionText::StartGreaterThatEnd);
        }
        if end_point > length_text {
            return Err(ErrorPositionText::OutsideOfText);
        }
        Ok(Self {
            startup_state,
            end_point,
        })
    }

    /// First included character; it may equal the end for an empty range.
    #[must_use]
    pub const fn startup_state(self) -> usize {
        self.startup_state
    }

    /// Position of the first excluded character.
    #[must_use]
    pub const fn end_point(self) -> usize {
        self.end_point
    }

    /// Number of included characters.
    #[must_use]
    pub const fn sequence_length(self) -> usize {
        self.end_point - self.startup_state
    }

    /// Indicates whether the range contains no characters.
    #[must_use]
    pub const fn is_empty_value(self) -> bool {
        self.startup_state == self.end_point
    }
}

/// Difference between two contiguous selections of the same text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChangeSelectionText {
    pub addition_items: usize,
    pub withdrawn: usize,
    pub fragment_added: Option<RangeText>,
}

impl ChangeSelectionText {
    #[must_use]
    pub fn entre(previous: Option<RangeText>, current_item: Option<RangeText>) -> Self {
        let (Some(previous), Some(current_item)) = (previous, current_item) else {
            return Self {
                addition_items: current_item.map_or(0, RangeText::sequence_length),
                withdrawn: previous.map_or(0, RangeText::sequence_length),
                fragment_added: current_item,
            };
        };
        let beginning_common = previous.startup_state.max(current_item.startup_state);
        let final_common = previous.end_point.min(current_item.end_point);
        let overlapping = final_common.saturating_sub(beginning_common);
        let addition_items = current_item.sequence_length() - overlapping;
        let withdrawn = previous.sequence_length() - overlapping;
        let fragment_added = match () {
            () if addition_items == 0 => None,
            () if overlapping == 0 => Some(current_item),
            () if current_item.startup_state == beginning_common => {
                RangeText::new_item(final_common, current_item.end_point, current_item.end_point)
                    .ok()
            }
            () if current_item.end_point == final_common => RangeText::new_item(
                current_item.startup_state,
                beginning_common,
                current_item.end_point,
            )
            .ok(),
            () => None,
        };
        Self {
            addition_items,
            withdrawn,
            fragment_added,
        }
    }
}

/// Position between characters of a text; the end may be `longitud_texto`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PositionCursor(usize);

impl PositionCursor {
    /// Builds a valid position between `0` and `longitud_texto`, inclusive.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorPosicionTexto::FueraDeTexto`] if `posicion` exceeds the length.
    pub fn new_instance(
        item_position: usize,
        length_text: usize,
    ) -> Result<Self, ErrorPositionText> {
        if item_position > length_text {
            return Err(ErrorPositionText::OutsideOfText);
        }
        Ok(Self(item_position))
    }

    /// Returns the offset in characters.
    #[must_use]
    pub const fn offset(self) -> usize {
        self.0
    }
}

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use super::{ChangeSelectionText, ErrorPositionText, PositionCursor, RangeText};

    #[test]
    fn range_is_half_open_and_allows_empty_at_end() {
        let range_extent = RangeText::new_item(1, 3, 3).unwrap();
        assert_eq!(range_extent.startup_state(), 1);
        assert_eq!(range_extent.end_point(), 3);
        assert_eq!(range_extent.sequence_length(), 2);
        let blank = RangeText::new_item(3, 3, 3).unwrap();
        assert!(blank.is_empty_value());
    }

    #[test]
    fn range_rejects_reversed_and_out_of_text_endpoints() {
        assert_eq!(
            RangeText::new_item(2, 1, 3),
            Err(ErrorPositionText::StartGreaterThatEnd)
        );
        assert_eq!(
            RangeText::new_item(0, 4, 3),
            Err(ErrorPositionText::OutsideOfText)
        );
    }

    #[test]
    fn offsets_count_unicode_characters_not_bytes() {
        let spoken_text = "aé🦀";
        let sequence_length = spoken_text.chars().count();
        assert_eq!(sequence_length, 3);
        assert_eq!(spoken_text.len(), 7);
        let range_extent = RangeText::new_item(1, 3, sequence_length).unwrap();
        assert_eq!(range_extent.sequence_length(), 2);
        assert_eq!(
            PositionCursor::new_instance(3, sequence_length)
                .unwrap()
                .offset(),
            3
        );
    }

    #[test]
    fn cursor_accepts_end_and_rejects_positions_beyond() {
        assert_eq!(PositionCursor::new_instance(3, 3).unwrap().offset(), 3);
        assert_eq!(
            PositionCursor::new_instance(4, 3),
            Err(ErrorPositionText::OutsideOfText)
        );
    }

    #[test]
    fn selection_distinguishes_extend_reduce_and_replace() {
        let previous = RangeText::new_item(2, 4, 10).unwrap();
        let extended = RangeText::new_item(2, 6, 10).unwrap();
        let added_item = RangeText::new_item(4, 6, 10).unwrap();
        assert_eq!(
            ChangeSelectionText::entre(Some(previous), Some(extended)),
            ChangeSelectionText {
                addition_items: 2,
                withdrawn: 0,
                fragment_added: Some(added_item),
            }
        );
        assert_eq!(
            ChangeSelectionText::entre(Some(extended), Some(previous)).withdrawn,
            2
        );
        let other_item = RangeText::new_item(7, 9, 10).unwrap();
        assert_eq!(
            ChangeSelectionText::entre(Some(previous), Some(other_item)),
            ChangeSelectionText {
                addition_items: 2,
                withdrawn: 2,
                fragment_added: Some(other_item),
            }
        );
        assert_eq!(
            ChangeSelectionText::entre(Some(previous), None).withdrawn,
            2
        );
    }
}
