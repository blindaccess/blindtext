//! How the application counts the places of a text.

/// What is known of the places of a run of text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunMeasure {
    /// The characters outside the basic plane, such as an emoji, take two places.
    pub is_wide: bool,
    /// The text goes on after what was read.
    pub is_cut: bool,
}

impl RunMeasure {
    // The places that a character takes.
    const fn width(self, character: char) -> usize {
        if self.is_wide {
            character.len_utf16()
        } else {
            1
        }
    }

    /// The places that a text takes.
    #[must_use]
    pub fn places(self, text: &str) -> usize {
        text.chars().map(|character| self.width(character)).sum()
    }

    /// Where the character of a place starts in the text. The second place of an emoji is the emoji.
    #[must_use]
    pub fn byte_at(self, text: &str, place: usize) -> Option<usize> {
        let mut end = 0;
        text.char_indices().find_map(|(byte, character)| {
            end += self.width(character);
            (place < end).then_some(byte)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::RunMeasure;

    // An emoji moves what comes after it one place further, only where it counts as two.
    #[test]
    fn an_emoji_takes_the_places_of_its_application() {
        for (is_wide, places, letter) in [(false, 4, [1, 2]), (true, 5, [2, 3])] {
            let measure = RunMeasure {
                is_wide,
                is_cut: false,
            };
            assert_eq!(measure.places("🦀abc"), places);
            assert_eq!(measure.byte_at("🦀abc", 0), Some(0));
            assert_eq!(
                letter.map(|place| measure.byte_at("🦀abc", place)),
                [Some(4), Some(5)]
            );
            assert_eq!(measure.byte_at("🦀abc", places), None);
        }
    }
}
