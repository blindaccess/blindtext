//! properties of spoken numeric expansions.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use messages::{ErrorOrdinal, write_cardinal, write_ordinal};
use proptest::prelude::*;

proptest! {
    #[test]
    fn each_cardinal_i64_produces_text_spanish_no_empty(number in any::<i64>()) {
        let mut spoken_text = String::new();
        write_cardinal(number, &mut spoken_text).unwrap();

        prop_assert!(!spoken_text.is_empty());
        prop_assert!(!spoken_text.chars().any(char::is_uppercase));
        prop_assert!(!spoken_text.contains("  "));
    }

    #[test]
    fn ordinal_outside_of_range_returns_error_without_write(
        number in prop_oneof![Just(0_u16), 10_000_u16..=u16::MAX],
    ) {
        let mut spoken_text = String::new();
        prop_assert_eq!(
            write_ordinal(number, &mut spoken_text),
            Err(ErrorOrdinal::OutsideOfRange(number)),
        );
        prop_assert!(spoken_text.is_empty());
    }

    #[test]
    fn each_ordinal_admitted_produces_text_no_empty(number in 1_u16..=9_999) {
        let mut spoken_text = String::new();
        write_ordinal(number, &mut spoken_text).unwrap();
        prop_assert!(!spoken_text.is_empty());
    }
}

proptest! {
    #[test]
    fn normalization_of_any_utf8_ends_without_panic(
        spoken_text in any::<String>(),
        separate in any::<bool>(),
        threshold in 0_usize..=8,
        tier in 0_u8..4,
    ) {
        let score = match tier {
            0 => domain::PunctuationLevel::NothingSelected,
            1 => domain::PunctuationLevel::Several,
            2 => domain::PunctuationLevel::TheMajority,
            _ => domain::PunctuationLevel::Everyone,
        };
        let options = messages::NormalizationOptions {
            separate_identifiers: separate,
            threshold_repetition: threshold,
            score,
            ..messages::NormalizationOptions::default()
        };
        let mut output_result = String::new();
        prop_assert!(messages::normalize(&spoken_text, options, &mut output_result).is_ok());
    }
}
