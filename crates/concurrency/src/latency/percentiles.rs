//! percentiles by nearest rank, without interpolation.

use std::fmt;

/// error when calculating percentiles.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ErrorPercentiles {
    /// the series has no values.
    SeriesEmpties,
}

impl fmt::Display for ErrorPercentiles {
    fn fmt(&self, output_result: &mut fmt::Formatter<'_>) -> fmt::Result {
        output_result.write_str(match self {
            Self::SeriesEmpties => "percentiles.serie_vacia",
        })
    }
}

impl std::error::Error for ErrorPercentiles {}

/// summary of a series of durations in nanoseconds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Percentiles {
    /// percentile 50.
    pub p50: u64,
    /// percentile 95.
    pub p95: u64,
    /// percentile 99.
    pub p99: u64,
    /// maximum value.
    pub greatest: u64,
}

/// value of percentile `p` (1 to 100) of an already sorted, non-empty series, by nearest rank: the
/// element of rank `ceil(p * n / 100)`.
fn per_range(ordered_sequence: &[u64], p: usize) -> u64 {
    let range_extent = (p * ordered_sequence.len()).div_ceil(100).max(1);
    ordered_sequence[range_extent - 1]
}

/// computes p50, p95, p99 and maximum. The series is sorted in place.
///
/// # Errors
///
/// returns `SeriesEmpties` if there are no values.
pub fn calculate(sequence_set: &mut [u64]) -> Result<Percentiles, ErrorPercentiles> {
    if sequence_set.is_empty() {
        return Err(ErrorPercentiles::SeriesEmpties);
    }
    sequence_set.sort_unstable();
    Ok(Percentiles {
        p50: per_range(sequence_set, 50),
        p95: per_range(sequence_set, 95),
        p99: per_range(sequence_set, 99),
        greatest: per_range(sequence_set, 100),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::{ErrorPercentiles, Percentiles, calculate};

    #[test]
    fn empty_series_is_an_error() {
        assert_eq!(calculate(&mut []), Err(ErrorPercentiles::SeriesEmpties));
    }

    #[test]
    fn one_element() {
        let r = calculate(&mut [42]).unwrap();
        assert_eq!(
            r,
            Percentiles {
                p50: 42,
                p95: 42,
                p99: 42,
                greatest: 42
            }
        );
    }

    #[test]
    fn two_elements() {
        let r = calculate(&mut [20, 10]).unwrap();
        assert_eq!(r.p50, 10);
        assert_eq!(r.p95, 20);
        assert_eq!(r.p99, 20);
        assert_eq!(r.greatest, 20);
    }

    #[test]
    fn one_hundred_elements_out_of_order() {
        let mut sequence_set: Vec<u64> = (1..=100).rev().collect();
        let r = calculate(&mut sequence_set).unwrap();
        assert_eq!((r.p50, r.p95, r.p99, r.greatest), (50, 95, 99, 100));
    }

    #[test]
    fn known_case_of_ten() {
        let mut sequence_set: Vec<u64> = (1..=10).map(|n| n * 10).collect();
        let r = calculate(&mut sequence_set).unwrap();
        assert_eq!((r.p50, r.p95, r.p99, r.greatest), (50, 100, 100, 100));
    }

    #[test]
    fn repeated_values() {
        let r = calculate(&mut [5, 5, 5, 5, 9]).unwrap();
        assert_eq!((r.p50, r.p95, r.p99, r.greatest), (5, 9, 9, 9));
    }
}
