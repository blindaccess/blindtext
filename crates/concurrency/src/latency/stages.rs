//! duration between stages from marks grouped by cause.

use std::collections::BTreeMap;
use std::fmt;

use super::percentiles::{Percentiles, calculate};
use crate::Mark;

/// percentiles of a segment between two consecutive stages.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SummarySegment {
    /// origin stage of the segment.
    pub from: u8,
    /// destination stage of the segment.
    pub until: u8,
    /// percentiles of the duration in nanoseconds.
    pub percentiles: Percentiles,
}

/// result of the analysis of a sequence of marks.
///
/// with `losses > 0` the ring discarded marks: the percentiles may be skewed (truncated causes
/// are counted as incomplete, but those that lost all their marks are not visible) and whoever
/// shows it must warn about it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SummaryStages {
    /// a summary for each pair of consecutive stages in the schema, in increasing order.
    pub spans: Vec<SummarySegment>,
    /// end-to-end percentiles (first to last stage), if there were complete causes.
    pub tip_to_tip: Option<Percentiles>,
    /// complete causes that entered the percentiles.
    pub complete_items: usize,
    /// causes missing some stage of the schema; they do not enter the percentiles.
    pub unfinished_items: usize,
    /// marks that the ring reported as lost.
    pub losses: u64,
}

/// reason why a list of stages is not a valid schema.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ErrorSchema {
    /// no stage was given.
    Blank,
    /// the stages are not in strictly increasing order (unordered or repeated).
    NoIncreasing,
}

impl fmt::Display for ErrorSchema {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blank => f.write_str("el esquema de etapas está vacío"),
            Self::NoIncreasing => {
                f.write_str("las etapas del esquema deben ser estrictamente crecientes")
            }
        }
    }
}

impl std::error::Error for ErrorSchema {}

/// stages a cause must have to be considered complete: non-empty and strictly increasing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchemaStages {
    stages: Vec<u8>,
    /// a stage that only some of the paths go through.
    optional: Option<u8>,
}

impl SchemaStages {
    /// validates and builds the schema.
    ///
    /// # Errors
    /// `Blank` if there are no stages; `NoIncreasing` if there is disorder or duplicates.
    pub fn new(stages: &[u8]) -> Result<Self, ErrorSchema> {
        if stages.is_empty() {
            return Err(ErrorSchema::Blank);
        }
        if stages.windows(2).any(|couple| couple[0] >= couple[1]) {
            return Err(ErrorSchema::NoIncreasing);
        }
        Ok(Self {
            stages: stages.to_vec(),
            optional: None,
        })
    }

    /// a cause without this stage is complete too: it gives its duration from end to end.
    #[must_use]
    pub const fn with_optional(mut self, stage: u8) -> Self {
        self.optional = Some(stage);
        self
    }

    /// stages of the schema, in increasing order.
    #[must_use]
    pub fn stages(&self) -> &[u8] {
        &self.stages
    }
}

/// groups by cause and computes durations between consecutive stages and end-to-end.
///
/// a cause is complete only if it has all the stages of the schema that are not optional, and none before the previous
/// one: a clock that goes backwards measures nothing. Marks of stages outside the schema are
/// ignored (they do not make a cause incomplete). A stage repeated in a cause is taken by its first
/// time. `losses` is what the ring reported and is copied into the summary.
#[must_use]
pub fn summarize(marks: &[Mark], schema: &SchemaStages, losses: u64) -> SummaryStages {
    let stages = schema.stages();
    let mut series: Vec<Vec<u64>> = vec![Vec::new(); stages.len().saturating_sub(1)];
    let mut total: Vec<u64> = Vec::new();
    let mut unfinished_items = 0;
    for hours in group_per_cause(marks, stages).values() {
        let has_it = |stage: &u8| hours.contains_key(stage) || schema.optional == Some(*stage);
        let present = stages.iter().filter_map(|stage| hours.get(stage).copied());
        let ordered: Vec<u64> = present.collect();
        if !stages.iter().all(has_it) || !ordered.is_sorted() {
            unfinished_items += 1;
            continue;
        }
        for (sequence_set, couple) in series.iter_mut().zip(stages.windows(2)) {
            if let (Some(from), Some(until)) = (hours.get(&couple[0]), hours.get(&couple[1])) {
                sequence_set.push(until.saturating_sub(*from));
            }
        }
        if let (Some(first_entry), Some(last_item)) = (ordered.first(), ordered.last()) {
            total.push(last_item.saturating_sub(*first_entry));
        }
    }

    let complete_items = total.len();
    let spans = stages
        .windows(2)
        .zip(series.iter_mut())
        .filter_map(|(couple, sequence_set)| {
            calculate(sequence_set)
                .ok()
                .map(|percentiles| SummarySegment {
                    from: couple[0],
                    until: couple[1],
                    percentiles,
                })
        })
        .collect();
    SummaryStages {
        spans,
        tip_to_tip: calculate(&mut total).ok(),
        complete_items,
        unfinished_items,
        losses,
    }
}

/// time of each stage per cause; for a repeated stage, keeps the first one.
fn group_per_cause(marks: &[Mark], stages: &[u8]) -> BTreeMap<u32, BTreeMap<u8, u64>> {
    let mut per_cause: BTreeMap<u32, BTreeMap<u8, u64>> = BTreeMap::new();
    for mark in marks.iter().filter(|mark| stages.contains(&mark.stage)) {
        per_cause
            .entry(mark.cause)
            .or_default()
            .entry(mark.stage)
            .or_insert(mark.nanos);
    }
    per_cause
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod test_suite {
    use super::{ErrorSchema, SchemaStages, summarize};
    use crate::Mark;

    fn mark(stage: u8, cause: u32, nanos: u64) -> Mark {
        Mark {
            stage,
            cause,
            nanos,
        }
    }

    fn schema(stages: &[u8]) -> SchemaStages {
        SchemaStages::new(stages).expect("esquema válido")
    }

    #[test]
    fn schema_is_validated() {
        assert_eq!(SchemaStages::new(&[]), Err(ErrorSchema::Blank));
        assert_eq!(SchemaStages::new(&[2, 1]), Err(ErrorSchema::NoIncreasing));
        assert_eq!(SchemaStages::new(&[1, 1]), Err(ErrorSchema::NoIncreasing));
        assert!(SchemaStages::new(&[1, 2, 3]).is_ok());
    }

    #[test]
    fn no_marks_means_no_pending_events() {
        let r = summarize(&[], &schema(&[1, 2]), 0);
        assert_eq!(r.spans.len(), 0);
        assert!(r.tip_to_tip.is_none());
        assert_eq!((r.complete_items, r.unfinished_items, r.losses), (0, 0, 0));
    }

    #[test]
    fn calculates_spans_and_end_to_end_latency() {
        let marks = [
            mark(1, 1, 100),
            mark(2, 1, 150),
            mark(3, 1, 400),
            mark(1, 2, 1000),
            mark(2, 2, 1010),
            mark(3, 2, 1100),
        ];
        let r = summarize(&marks, &schema(&[1, 2, 3]), 0);
        assert_eq!(r.complete_items, 2);
        assert_eq!(r.spans.len(), 2);
        assert_eq!((r.spans[0].from, r.spans[0].until), (1, 2));
        assert_eq!(r.spans[0].percentiles.p50, 10);
        assert_eq!(r.spans[0].percentiles.greatest, 50);
        assert_eq!(r.spans[1].percentiles.greatest, 250);
        let total = r.tip_to_tip.expect("hay causas completas");
        assert_eq!((total.p50, total.greatest), (100, 300));
    }

    // The immediate echo does not wait for the application and the confirmed one does. Both reach the sound.
    #[test]
    fn a_path_without_an_optional_stage_is_complete() {
        let marks = [
            mark(1, 1, 100),
            mark(3, 1, 150),
            mark(1, 2, 200),
            mark(2, 2, 230),
            mark(3, 2, 300),
        ];
        let schema = schema(&[1, 2, 3]).with_optional(2);
        let r = summarize(&marks, &schema, 0);
        assert_eq!((r.complete_items, r.unfinished_items), (2, 0));
        let total = r.tip_to_tip.expect("hay causas completas");
        assert_eq!((total.p50, total.greatest), (50, 100));
        assert_eq!(r.spans.len(), 2);
        // without its end it is still not measured
        let r = summarize(&marks[2..4], &schema, 0);
        assert_eq!((r.complete_items, r.unfinished_items), (0, 1));
    }

    #[test]
    fn counts_incomplete_items_separately() {
        let marks = [
            mark(1, 1, 0),
            mark(2, 1, 10),
            mark(1, 2, 0),
            mark(1, 3, 0),
            mark(2, 3, 30),
        ];
        let r = summarize(&marks, &schema(&[1, 2]), 0);
        assert_eq!((r.complete_items, r.unfinished_items), (2, 1));
        assert_eq!(r.spans[0].percentiles.greatest, 30);
    }

    #[test]
    fn out_of_order_marks_are_sorted_by_stage() {
        let marks = [mark(2, 1, 60), mark(1, 1, 10)];
        let r = summarize(&marks, &schema(&[1, 2]), 0);
        assert_eq!(r.spans[0].percentiles.p50, 50);
    }

    // A clock that goes back measures nothing, whatever the order of the marks in the file.
    #[test]
    fn a_reversed_timeline_does_not_count() {
        let reversed = [mark(1, 1, 90), mark(2, 1, 50), mark(3, 1, 10)];
        let shuffled = [mark(3, 2, 90), mark(1, 2, 10), mark(2, 2, 10)];
        let marks = [&reversed[..], &shuffled].concat();
        let summary = summarize(&marks, &schema(&[1, 2, 3]), 0);
        assert_eq!((summary.complete_items, summary.unfinished_items), (1, 1));
        assert_eq!(summary.tip_to_tip.unwrap().p50, 80);
    }

    #[test]
    fn single_stage_has_no_segments() {
        let r = summarize(&[mark(1, 1, 5), mark(1, 2, 6)], &schema(&[1]), 0);
        assert_eq!(r.spans.len(), 0);
        assert_eq!(r.complete_items, 2);
    }

    #[test]
    fn missing_last_stage_in_any_path_means_none_are_complete() {
        let marks = [mark(1, 1, 0), mark(2, 1, 10), mark(1, 2, 0), mark(2, 2, 20)];
        let r = summarize(&marks, &schema(&[1, 2, 3]), 0);
        assert_eq!((r.complete_items, r.unfinished_items), (0, 2));
        assert!(r.tip_to_tip.is_none());
    }

    #[test]
    fn loss_truncation_is_not_reported_as_complete() {
        // cause 7 with three marks and a ring of capacity 2: the last two survive.
        let marks = [mark(2, 7, 150), mark(3, 7, 400)];
        let r = summarize(&marks, &schema(&[1, 2, 3]), 1);
        assert_eq!((r.complete_items, r.unfinished_items, r.losses), (0, 1, 1));
        assert!(r.tip_to_tip.is_none());
    }

    #[test]
    fn stages_outside_schema_are_ignored() {
        let marks = [mark(1, 1, 0), mark(9, 1, 5), mark(2, 1, 10)];
        let r = summarize(&marks, &schema(&[1, 2]), 0);
        assert_eq!((r.complete_items, r.unfinished_items), (1, 0));
        assert_eq!(r.spans[0].percentiles.p50, 10);
    }

    #[test]
    fn a_cause_with_only_foreign_stages_does_not_exist() {
        let marks = [mark(1, 1, 0), mark(2, 1, 10), mark(9, 2, 5)];
        let r = summarize(&marks, &schema(&[1, 2]), 0);
        assert_eq!((r.complete_items, r.unfinished_items), (1, 0));
        let alone = summarize(&[mark(9, 2, 5)], &schema(&[1, 2]), 0);
        assert_eq!(alone, summarize(&[], &schema(&[1, 2]), 0));
    }
}
