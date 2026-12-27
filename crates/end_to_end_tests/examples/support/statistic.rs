//! percentile by nearest rank, with a previously sorted array.
pub(crate) fn percentile(ordered: &[u64], percentage: u8) -> Option<u64> {
    if !(1..=100).contains(&percentage) {
        return None;
    }
    let item_index = ordered
        .len()
        .checked_mul(usize::from(percentage))?
        .div_ceil(100)
        .checked_sub(1)?;
    ordered.get(item_index).copied()
}

#[cfg(test)]
mod test_suite {
    use super::percentile;
    #[test]
    fn nearest_range_and_boundaries() {
        let samples: Vec<_> = (1..=1000).collect();
        assert_eq!(percentile(&samples, 50), Some(500));
        assert_eq!(percentile(&samples, 95), Some(950));
        assert_eq!(percentile(&samples, 99), Some(990));
        assert_eq!(percentile(&[10, 20, 30, 40], 50), Some(20));
        assert_eq!(percentile(&[10, 20, 30, 40], 95), Some(40));
        assert_eq!(percentile(&[7], 99), Some(7));
    }
    #[test]
    fn empty_input_and_invalid_percentages_have_no_result() {
        assert_eq!(percentile(&[], 50), None);
        assert_eq!(percentile(&[1], 0), None);
        assert_eq!(percentile(&[1], 101), None);
    }
}
