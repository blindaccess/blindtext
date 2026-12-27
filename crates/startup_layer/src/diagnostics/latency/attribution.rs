//! the attribution of each stage to its cause (f01.027): what happened from the moment the key
//! arrived until each stage of what it caused.
//!
//! a cause starts at the key that cut the voice and adopts everything that key causes (the focus
//! event, the decision, the text, the voice order, the first audible frame, the echo or the cursor
//! text). here the marks are gathered by cause and, for each stage, the duration from the key's
//! arrival is computed, with its percentiles. a cause that did not start at a key (a desktop event)
//! is not included: its path is summarized in its own section.

use std::collections::BTreeMap;

use concurrency::Mark;
use concurrency::latency::percentiles::calculate;
use messages::latency::{
    TYPE_CONTINUATION_TOTAL, TYPE_LATENCY_CONTINUATION, TYPE_LATENCY_SPEECH, TYPE_SOURCE_KEY,
    TYPE_SPEECH_TOTAL, TYPE_STAGE_CONTINUATION, TYPE_STAGE_SPEECH,
};
use messages::speak_focus::{FIRST_STAGE_CUTOFF, FIRST_STAGE_ECHO};

use super::report::Types;
use crate::diagnostics::text_line::{Data, Format, assemble};

/// the report of a focus continuation.
pub const TYPES_CONTINUATION: Types = Types {
    summary: TYPE_LATENCY_CONTINUATION,
    stage: TYPE_STAGE_CONTINUATION,
    total: TYPE_CONTINUATION_TOTAL,
};

/// the report of the voice worker.
pub const TYPES_SPEECH: Types = Types {
    summary: TYPE_LATENCY_SPEECH,
    stage: TYPE_STAGE_SPEECH,
    total: TYPE_SPEECH_TOTAL,
};

/// one line per stage: the duration from the key's arrival until that stage, for causes that
/// started at a key. the cut stages and the echo arrival are not included: they already count from
/// the key in their own section.
#[must_use]
pub fn lines_source(
    marks: &[Mark],
    names: &BTreeMap<u8, String>,
    value_format: Format,
) -> Vec<String> {
    let keycaps = arrivals_of_keys(marks);
    if keycaps.is_empty() {
        return Vec::new();
    }
    let mut series: BTreeMap<u8, BTreeMap<u32, u64>> = BTreeMap::new();
    for mark in marks.iter().filter(|mark| count_for_source(mark.stage)) {
        if keycaps.contains_key(&mark.cause) {
            let hour = series
                .entry(mark.stage)
                .or_default()
                .entry(mark.cause)
                .or_insert(mark.nanos);
            *hour = (*hour).min(mark.nanos);
        }
    }
    let mut line_count = Vec::new();
    for (stage, hours) in series {
        let mut durations: Vec<u64> = hours
            .iter()
            .filter_map(|(cause, hour)| hour.checked_sub(*keycaps.get(cause)?))
            .collect();
        let Ok(percentiles) = calculate(&mut durations) else {
            continue;
        };
        let object_name = names.get(&stage).map_or("", String::as_str);
        let data_fields = [
            ("hasta", Data::from(object_name)),
            ("causas", integer(durations.len() as u64)),
            ("p50_ns", integer(percentiles.p50)),
            ("p95_ns", integer(percentiles.p95)),
            ("p99_ns", integer(percentiles.p99)),
            ("maximo_ns", integer(percentiles.greatest)),
        ];
        line_count.push(assemble(value_format, TYPE_SOURCE_KEY, &data_fields));
    }
    line_count
}

/// the arrival time of each cutting key, by cause; if a cause has several, the first.
fn arrivals_of_keys(marks: &[Mark]) -> BTreeMap<u32, u64> {
    let mut keycaps = BTreeMap::new();
    for mark in marks.iter().filter(|mark| mark.stage == FIRST_STAGE_CUTOFF) {
        let hour = keycaps.entry(mark.cause).or_insert(mark.nanos);
        *hour = (*hour).min(mark.nanos);
    }
    keycaps
}

/// the cut stages (101 to 110) and the echo arrival (111) already count from the key.
const fn count_for_source(stage: u8) -> bool {
    stage < FIRST_STAGE_CUTOFF || stage > FIRST_STAGE_ECHO
}

fn integer(input_value: u64) -> Data {
    Data::Number(i64::try_from(input_value).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn mark(stage: u8, cause: u32, nanos: u64) -> Mark {
        Mark {
            stage,
            cause,
            nanos,
        }
    }

    fn names() -> BTreeMap<u8, String> {
        BTreeMap::from([(1, "evento_recibido".to_owned()), (8, "audible".to_owned())])
    }

    #[test]
    fn stages_are_timed_from_cause_key() {
        let marks = [
            mark(101, 7, 1_000),
            mark(1, 7, 3_000),
            mark(8, 7, 11_000),
            mark(101, 8, 20_000),
            mark(1, 8, 25_000),
            mark(8, 8, 40_000),
        ];
        let line_count = lines_source(&marks, &names(), Format::TextContent);
        assert_eq!(line_count.len(), 2);
        assert!(line_count[0].starts_with("origen_tecla: hasta=evento_recibido causas=2"));
        assert!(line_count[0].contains("p50_ns=2000"));
        assert!(line_count[0].contains("maximo_ns=5000"));
        assert!(line_count[1].contains("hasta=audible causas=2"));
        assert!(line_count[1].contains("maximo_ns=20000"));
    }

    #[test]
    fn cause_not_started_by_key_is_not_admitted() {
        let marks = [
            mark(101, 7, 1_000),
            mark(1, 7, 3_000),
            mark(1, 9, 5_000),
            mark(8, 9, 6_000),
        ];
        let line_count = lines_source(&marks, &names(), Format::TextContent);
        assert_eq!(line_count.len(), 1);
        assert!(line_count[0].contains("causas=1"));
    }

    #[test]
    fn no_source_lines_without_keys() {
        let marks = [mark(1, 1, 0), mark(8, 1, 10)];
        assert_eq!(lines_source(&marks, &names(), Format::TextContent).len(), 0);
    }

    #[test]
    fn cutoff_stages_are_not_repeated_at_source() {
        let marks = [mark(101, 1, 0), mark(102, 1, 50), mark(111, 1, 0)];
        assert_eq!(lines_source(&marks, &names(), Format::TextContent).len(), 0);
    }
}
