//! Alignment by type. The boundaries are counted from the first byte of the message.

/// Boundary to which a value is aligned.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Alignment {
    One,
    Two,
    Four,
    Eight,
}

impl Alignment {
    /// Alignment of a type code. One-byte codes and unknown ones give `One`.
    #[must_use]
    pub const fn of_code(source_code: u8) -> Self {
        match source_code {
            b'n' | b'q' => Self::Two,
            b'b' | b'i' | b'u' | b'h' | b's' | b'o' | b'a' => Self::Four,
            b'x' | b't' | b'd' | b'(' | b'{' => Self::Eight,
            _ => Self::One,
        }
    }

    /// Padding bytes missing from `item_position` up to the next boundary.
    #[inline]
    #[must_use]
    pub const fn padding(self, item_position: usize) -> usize {
        let mask = match self {
            Self::One => 0,
            Self::Two => 1,
            Self::Four => 3,
            Self::Eight => 7,
        };
        item_position.wrapping_neg() & mask
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn specification_table() {
        for source_code in *b"ygv" {
            assert_eq!(Alignment::of_code(source_code), Alignment::One);
        }
        for source_code in *b"nq" {
            assert_eq!(Alignment::of_code(source_code), Alignment::Two);
        }
        for source_code in *b"biuhsoa" {
            assert_eq!(Alignment::of_code(source_code), Alignment::Four);
        }
        for source_code in *b"xtd({" {
            assert_eq!(Alignment::of_code(source_code), Alignment::Eight);
        }
    }

    #[test]
    fn pads_each_position_to_8_bytes() {
        let filled: Vec<usize> = (0..=8).map(|p| Alignment::Eight.padding(p)).collect();
        assert_eq!(filled, [0, 7, 6, 5, 4, 3, 2, 1, 0]);
        assert_eq!(Alignment::One.padding(5), 0);
        assert_eq!(Alignment::Two.padding(5), 1);
        assert_eq!(Alignment::Four.padding(5), 3);
    }

    proptest! {
        #[test]
        fn the_padding_is_the_minimum_and_arrives_to_the_edge(item_position in 0_usize..1 << 40) {
            for (alignment, edge) in [
                (Alignment::One, 1),
                (Alignment::Two, 2),
                (Alignment::Four, 4),
                (Alignment::Eight, 8),
            ] {
                let padding = alignment.padding(item_position);
                prop_assert!(padding < edge);
                prop_assert_eq!((item_position + padding) % edge, 0);
            }
        }
    }
}
