//! Algebraic properties of the domain with arbitrary-size inputs.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use domain::{
    ErrorPositionText, ObjectId, PositionCursor, RangeText, State, StateSet, ancestors_new,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn insert_and_remove_state_preserves_all_the_others_bits(
        bits in any::<u64>(),
        item_index in 0_u32..44,
    ) {
        let current_status = State::from_value(item_index).unwrap();
        let mask = 1_u64 << current_status.item_index();
        let mut item_set = StateSet::desde_bits(bits);

        item_set.insert_item(current_status);
        prop_assert!(item_set.includes(current_status));
        prop_assert_eq!(item_set.bits() & !mask, bits & !mask);

        item_set.remove_from(current_status);
        prop_assert!(!item_set.includes(current_status));
        prop_assert_eq!(item_set.bits(), bits & !mask);
    }

    #[test]
    fn id_object_preserves_each_value_no_null_and_reserve_zero(
        input_value in any::<u32>(),
    ) {
        let outcome = ObjectId::new_item(input_value).map(ObjectId::input_value);
        let anticipated = if input_value == 0 { None } else { Some(input_value) };
        prop_assert_eq!(outcome, anticipated);
    }

    #[test]
    fn range_valid_maintains_endpoints_half_open_and_length(
        startup_state in any::<usize>(),
        sequence_length in 0_usize..=4096,
        margin in 0_usize..=4096,
    ) {
        let end_point = startup_state.checked_add(sequence_length);
        prop_assume!(end_point.is_some());
        let end_point = end_point.unwrap();
        let upper_bound = end_point.saturating_add(margin);
        let range_extent = RangeText::new_item(startup_state, end_point, upper_bound).unwrap();

        prop_assert_eq!(range_extent.startup_state(), startup_state);
        prop_assert_eq!(range_extent.end_point(), end_point);
        prop_assert_eq!(range_extent.sequence_length(), sequence_length);
        prop_assert_eq!(range_extent.is_empty_value(), sequence_length == 0);
        prop_assert!(range_extent.startup_state() <= range_extent.end_point());
        prop_assert!(range_extent.end_point() <= upper_bound);
    }

    #[test]
    fn range_rejects_end_that_exceeds_the_limit(
        startup_state in any::<usize>(),
        overage in 1_usize..=4096,
    ) {
        let end_point = startup_state.checked_add(overage);
        prop_assume!(end_point.is_some());
        let end_point = end_point.unwrap();
        let upper_bound = end_point - 1;

        prop_assert_eq!(
            RangeText::new_item(startup_state, end_point, upper_bound),
            Err(ErrorPositionText::OutsideOfText),
        );
    }

    #[test]
    fn range_rejects_endpoints_inverted_independently_of_limit(
        startup_state in 1_usize..,
        upper_bound in any::<usize>(),
    ) {
        prop_assert_eq!(
            RangeText::new_item(startup_state, startup_state - 1, upper_bound),
            Err(ErrorPositionText::StartGreaterThatEnd),
        );
    }

    #[test]
    fn cursor_accepts_any_position_until_the_final(
        item_position in any::<usize>(),
        margin in 0_usize..=4096,
    ) {
        let upper_bound = item_position.saturating_add(margin);
        let cursor = PositionCursor::new_instance(item_position, upper_bound).unwrap();
        prop_assert_eq!(cursor.offset(), item_position);
        prop_assert!(cursor.offset() <= upper_bound);
    }

    #[test]
    fn ancestors_new_is_the_suffix_after_a_prefix_shared(
        name_prefix in prop::collection::vec(1_u32.., 0..32),
        new_entries in prop::collection::vec(1_u32.., 0..32),
    ) {
        let preceding: Vec<ObjectId> = name_prefix
            .iter()
            .map(|input_value| ObjectId::new_item(*input_value).unwrap())
            .collect();
        let mut current_items = preceding.clone();
        current_items.extend(new_entries.into_iter().map(|input_value| ObjectId::new_item(input_value).unwrap()));

        prop_assert_eq!(
            ancestors_new(&preceding, &current_items),
            &current_items[preceding.len()..],
        );
    }

    #[test]
    fn ancestors_new_from_change_of_branch_returns_the_path_current_remaining(
        common in prop::collection::vec(1_u32.., 0..32),
        previous in 1_u32..,
        current_item in 1_u32..,
        pending_queue in prop::collection::vec(1_u32.., 0..32),
    ) {
        prop_assume!(previous != current_item);
        prop_assume!(!common.is_empty() || !pending_queue.contains(&previous));
        let mut preceding: Vec<ObjectId> = common
            .iter()
            .map(|input_value| ObjectId::new_item(*input_value).unwrap())
            .collect();
        preceding.push(ObjectId::new_item(previous).unwrap());

        let mut current_items: Vec<ObjectId> = common
            .iter()
            .map(|input_value| ObjectId::new_item(*input_value).unwrap())
            .collect();
        current_items.push(ObjectId::new_item(current_item).unwrap());
        current_items.extend(pending_queue.into_iter().map(|input_value| ObjectId::new_item(input_value).unwrap()));

        prop_assert_eq!(
            ancestors_new(&preceding, &current_items),
            &current_items[common.len()..],
        );
    }
}

#[test]
fn object_id_and_option_use_four_bytes() {
    assert_eq!(std::mem::size_of::<ObjectId>(), 4);
    assert_eq!(std::mem::size_of::<Option<ObjectId>>(), 4);
}
