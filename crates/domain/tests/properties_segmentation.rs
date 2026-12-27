//! Segmentation properties, and those of the date and time parsers.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use domain::{Date, Hour, clauses, partitions_identifier, sentences};
use proptest::prelude::*;
use proptest::test_runner::TestCaseResult;

fn check_partitions<'a>(
    spoken_text: &'a str,
    fragments: impl Iterator<Item = &'a str>,
) -> TestCaseResult {
    let total_characters = spoken_text.chars().count();
    let mut offset_bytes = 0;
    let mut offset_characters = 0;
    let mut reconstruction = String::with_capacity(spoken_text.len());

    for piece in fragments {
        prop_assert!(!piece.is_empty());
        offset_bytes += piece.len();
        offset_characters += piece.chars().count();
        prop_assert!(spoken_text.is_char_boundary(offset_bytes));
        prop_assert!(offset_characters <= total_characters);
        reconstruction.push_str(piece);
    }

    prop_assert_eq!(offset_bytes, spoken_text.len());
    prop_assert_eq!(offset_characters, total_characters);
    prop_assert_eq!(reconstruction, spoken_text);
    Ok(())
}

proptest! {
    #[test]
    fn segmenters_preserve_any_string_utf8(spoken_text in any::<String>()) {
        check_partitions(&spoken_text, sentences(&spoken_text))?;
        check_partitions(&spoken_text, clauses(&spoken_text))?;
        check_partitions(&spoken_text, partitions_identifier(&spoken_text))?;
    }

    #[test]
    fn the_parsers_of_date_and_time_no_suffer_with_entries_arbitrary(spoken_text in any::<String>()) {
        let _date = Date::parse_input(&spoken_text);
        let _time = Hour::parse_input(&spoken_text);
    }

    #[test]
    fn every_date_validates_returns_to_be_analyzed_in_both_formats(
        day in 1_u8..=31,
        month in 1_u8..=12,
        year in 1_u16..=9999,
    ) {
        let calendar_date = Date::new_instance(day, month, year);
        prop_assume!(calendar_date.is_some());
        let calendar_date = calendar_date.unwrap();

        let format_day_month = format!("{:02}/{:02}/{:04}", calendar_date.day(), calendar_date.month(), calendar_date.year());
        let format_iso = format!("{:04}-{:02}-{:02}", calendar_date.year(), calendar_date.month(), calendar_date.day());
        prop_assert_eq!(Date::parse_input(&format_day_month), Some(calendar_date));
        prop_assert_eq!(Date::parse_input(&format_iso), Some(calendar_date));
    }

    #[test]
    fn every_time_validates_returns_to_be_analyzed_with_its_precision(
        hour in 0_u8..=23,
        minute in 0_u8..=59,
        second_item in prop::option::of(0_u8..=59),
    ) {
        let input_value = Hour::new_instance(hour, minute, second_item).unwrap();
        let value_format = if let Some(second_item) = input_value.second_item() {
            format!("{:02}:{:02}:{:02}", input_value.hour(), input_value.minute(), second_item)
        } else {
            format!("{:02}:{:02}", input_value.hour(), input_value.minute())
        };
        prop_assert_eq!(Hour::parse_input(&value_format), Some(input_value));
    }
}
