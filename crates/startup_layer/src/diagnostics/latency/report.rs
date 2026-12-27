//! the output lines of `diagnostico latencia`: a summary, one per segment, the total and the audio
//! defects.

use std::collections::BTreeMap;

use concurrency::latency::percentiles::Percentiles;
use concurrency::latency::stages::SummaryStages;
use infrastructure_audio::CutsAudio;
use messages::latency::{
    TYPE_CUTOFF_TOTAL, TYPE_CUTS_AUDIO, TYPE_ECHO_TOTAL, TYPE_LATENCY, TYPE_LATENCY_CUTOFF,
    TYPE_LATENCY_ECHO, TYPE_LATENCY_STAGE, TYPE_LATENCY_TEXT, TYPE_LATENCY_TOTAL, TYPE_OVERLOAD,
    TYPE_POLICY_AUDIO, TYPE_STAGE_CUTOFF, TYPE_STAGE_ECHO, TYPE_STAGE_TEXT, TYPE_TEXT_TOTAL,
};
use messages::speak_focus::STAGE_UNKNOWN;

use super::reading::PolicyRead;
use crate::diagnostics::text_line::{Data, Format, assemble};

/// what the input brings besides the marks: audio defects, thread policy and overload discards.
/// everything is optional, because an old input may not have it.
#[derive(Default)]
pub struct Extras<'a> {
    pub cuts: Option<CutsAudio>,
    pub policy: Option<&'a PolicyRead>,
    pub discarded_overload: Option<u64>,
}

/// the line types of a report: that of focus or that of the cut.
#[derive(Clone, Copy, Debug)]
pub struct Types {
    pub summary: &'static str,
    pub stage: &'static str,
    pub total: &'static str,
}

/// the report of a focus's path.
pub const TYPES_FOCUS: Types = Types {
    summary: TYPE_LATENCY,
    stage: TYPE_LATENCY_STAGE,
    total: TYPE_LATENCY_TOTAL,
};

/// the report of the key cut.
pub const TYPES_CUTOFF: Types = Types {
    summary: TYPE_LATENCY_CUTOFF,
    stage: TYPE_STAGE_CUTOFF,
    total: TYPE_CUTOFF_TOTAL,
};

/// the report of the cursor text.
pub const TYPES_TEXT: Types = Types {
    summary: TYPE_LATENCY_TEXT,
    stage: TYPE_STAGE_TEXT,
    total: TYPE_TEXT_TOTAL,
};

/// the report of the character echo.
pub const TYPES_ECHO: Types = Types {
    summary: TYPE_LATENCY_ECHO,
    stage: TYPE_STAGE_ECHO,
    total: TYPE_ECHO_TOTAL,
};

/// the report's lines, in order: the cause summary, each segment between consecutive stages, the
/// end-to-end total if there were complete causes and, if the run brings them, the audio cuts, the
/// audio thread policy and the overload discards. durations are in nanoseconds.
#[must_use]
pub fn line_count(
    summary: &SummaryStages,
    names: &BTreeMap<u8, String>,
    value_format: Format,
    extras: &Extras<'_>,
    types: Types,
) -> Vec<String> {
    let mut line_count = vec![assemble(
        value_format,
        types.summary,
        &fields_summary(summary),
    )];
    for range_segment in &summary.spans {
        let data_fields = fields_of(
            object_name(names, range_segment.desde),
            object_name(names, range_segment.hasta),
            &range_segment.percentiles,
        );
        line_count.push(assemble(value_format, types.stage, &data_fields));
    }
    if let (Some(total), Some(first_entry), Some(last_item)) = (
        &summary.tip_to_tip,
        names.keys().next(),
        names.keys().next_back(),
    ) {
        let data_fields = fields_of(
            object_name(names, *first_entry),
            object_name(names, *last_item),
            total,
        );
        line_count.push(assemble(value_format, types.total, &data_fields));
    }
    if let Some(cuts) = extras.cuts {
        line_count.push(line_cuts(cuts, value_format));
    }
    if let Some(policy) = extras.policy {
        line_count.push(line_policy(policy, value_format));
    }
    if let Some(drops) = extras.discarded_overload {
        line_count.push(assemble(
            value_format,
            TYPE_OVERLOAD,
            &[("descartes", integer(drops))],
        ));
    }
    line_count
}

/// the audio thread policy line. without real-time priority the cycle target is not sustained, so
/// it is reported separately and not averaged with the durations.
fn line_policy(policy: &PolicyRead, value_format: Format) -> String {
    if !policy.metric {
        return assemble(value_format, TYPE_POLICY_AUDIO, &[("medida", false.into())]);
    }
    assemble(
        value_format,
        TYPE_POLICY_AUDIO,
        &[
            ("medida", true.into()),
            ("politica", policy.policy.as_str().into()),
            ("prioridad", Data::Number(policy.precedence)),
            ("tiempo_real", policy.time_real.into()),
        ],
    )
}

/// the audio defect line: a cut is not averaged with latency, it is marked as a defect.
fn line_cuts(cuts: CutsAudio, value_format: Format) -> String {
    assemble(
        value_format,
        TYPE_CUTS_AUDIO,
        &[
            ("subcorridas", integer(cuts.subruns)),
            ("tardios", integer(cuts.late_items)),
            ("defecto", (cuts.subruns > 0 || cuts.late_items > 0).into()),
        ],
    )
}

fn fields_summary(summary: &SummaryStages) -> [(&'static str, Data); 3] {
    [
        ("completas", integer(summary.complete_items as u64)),
        ("incompletas", integer(summary.unfinished_items as u64)),
        ("marcas_perdidas", integer(summary.losses)),
    ]
}

/// the six fields of a segment: from which stage to which, and its four percentiles.
fn fields_of(desde: Data, hasta: Data, percentiles: &Percentiles) -> [(&'static str, Data); 6] {
    [
        ("desde", desde),
        ("hasta", hasta),
        ("p50_ns", integer(percentiles.p50)),
        ("p95_ns", integer(percentiles.p95)),
        ("p99_ns", integer(percentiles.p99)),
        ("maximo_ns", integer(percentiles.greatest)),
    ]
}

fn object_name(names: &BTreeMap<u8, String>, stage: u8) -> Data {
    names.get(&stage).map_or_else(
        || Data::from(STAGE_UNKNOWN),
        |spoken_text| Data::from(spoken_text.as_str()),
    )
}

fn integer(input_value: u64) -> Data {
    Data::Number(i64::try_from(input_value).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod test_suite {
    use concurrency::Mark;
    use concurrency::latency::stages::{SchemaStages, summarize};

    use super::*;

    fn mark(stage: u8, cause: u32, nanos: u64) -> Mark {
        Mark {
            stage,
            cause,
            nanos,
        }
    }

    fn names() -> BTreeMap<u8, String> {
        BTreeMap::from([
            (1, "a".to_owned()),
            (2, "b".to_owned()),
            (3, "c".to_owned()),
        ])
    }

    fn summary() -> SummaryStages {
        let marks = [
            mark(1, 1, 0),
            mark(2, 1, 1000),
            mark(3, 1, 4000),
            mark(1, 2, 0),
            mark(2, 2, 3000),
            mark(3, 2, 9000),
        ];
        summarize(&marks, &SchemaStages::new_item(&[1, 2, 3]).unwrap(), 0)
    }

    #[test]
    fn one_summary_line_per_segment_and_total() {
        let line_count = line_count(
            &summary(),
            &names(),
            Format::TextContent,
            &Extras::default(),
            TYPES_FOCUS,
        );
        assert_eq!(line_count.len(), 4);
        assert_eq!(
            line_count[0],
            "latencia: completas=2 incompletas=0 marcas_perdidas=0"
        );
        assert_eq!(
            line_count[1],
            "etapa: desde=a hasta=b p50_ns=1000 p95_ns=3000 p99_ns=3000 maximo_ns=3000"
        );
        assert_eq!(
            line_count[2],
            "etapa: desde=b hasta=c p50_ns=3000 p95_ns=6000 p99_ns=6000 maximo_ns=6000"
        );
        assert_eq!(
            line_count[3],
            "punta_a_punta: desde=a hasta=c p50_ns=4000 p95_ns=9000 p99_ns=9000 maximo_ns=9000"
        );
    }

    #[test]
    fn each_json_line_is_object_with_numbers() {
        let line_count = line_count(
            &summary(),
            &names(),
            Format::Json,
            &Extras::default(),
            TYPES_FOCUS,
        );
        assert_eq!(
            line_count[1],
            "{\"tipo\":\"etapa\",\"desde\":\"a\",\"hasta\":\"b\",\"p50_ns\":1000,\"p95_ns\":3000,\"p99_ns\":3000,\"maximo_ns\":3000}"
        );
    }

    #[test]
    fn unnamed_stage_is_announced_as_unknown() {
        let line_count = line_count(
            &summary(),
            &BTreeMap::new(),
            Format::TextContent,
            &Extras::default(),
            TYPES_FOCUS,
        );
        assert!(line_count[1].starts_with("etapa: desde=desconocida hasta=desconocida"));
    }

    #[test]
    fn without_complete_causes_only_summary_is_available() {
        let blank = summarize(&[], &SchemaStages::new_item(&[1, 2]).unwrap(), 4);
        let line_count = line_count(
            &blank,
            &names(),
            Format::TextContent,
            &Extras::default(),
            TYPES_FOCUS,
        );
        assert_eq!(
            line_count,
            ["latencia: completas=0 incompletas=0 marcas_perdidas=4"]
        );
    }

    #[test]
    fn audio_cutoffs_go_last_and_are_marked_as_defects() {
        let cuts = CutsAudio {
            subruns: 2,
            late_items: 0,
            ..CutsAudio::default()
        };
        let spoken_text = line_count(
            &summary(),
            &names(),
            Format::TextContent,
            &Extras {
                cuts: Some(cuts),
                ..Extras::default()
            },
            TYPES_FOCUS,
        );
        assert_eq!(spoken_text.len(), 5);
        assert_eq!(
            spoken_text[4],
            "cortes_audio: subcorridas=2 tardios=0 defecto=si"
        );
        let json = line_count(
            &summary(),
            &names(),
            Format::Json,
            &Extras {
                cuts: Some(cuts),
                ..Extras::default()
            },
            TYPES_FOCUS,
        );
        assert_eq!(
            json[4],
            "{\"tipo\":\"cortes_audio\",\"subcorridas\":2,\"tardios\":0,\"defecto\":true}"
        );
    }

    #[test]
    fn default_cutoff_setting_is_false() {
        let cuts = CutsAudio::default();
        let line_count = line_count(
            &summary(),
            &names(),
            Format::TextContent,
            &Extras {
                cuts: Some(cuts),
                ..Extras::default()
            },
            TYPES_FOCUS,
        );
        assert_eq!(
            line_count[4],
            "cortes_audio: subcorridas=0 tardios=0 defecto=no"
        );
    }

    #[test]
    fn audio_thread_policy_is_applied_last() {
        let policy = PolicyRead {
            metric: true,
            policy: "other".to_owned(),
            precedence: 0,
            time_real: false,
        };
        let spoken_text = line_count(
            &summary(),
            &names(),
            Format::TextContent,
            &Extras {
                policy: Some(&policy),
                ..Extras::default()
            },
            TYPES_FOCUS,
        );
        assert_eq!(spoken_text.len(), 5);
        assert_eq!(
            spoken_text[4],
            "politica_audio: medida=si politica=other prioridad=0 tiempo_real=no"
        );
    }

    #[test]
    fn overload_discards_are_reported_last() {
        let extras = Extras {
            discarded_overload: Some(7),
            ..Extras::default()
        };
        let line_count = line_count(
            &summary(),
            &names(),
            Format::TextContent,
            &extras,
            TYPES_FOCUS,
        );
        assert_eq!(line_count.len(), 5);
        assert_eq!(line_count[4], "sobrecarga: descartes=7");
    }

    #[test]
    fn unmeasured_policy_reports_that_status() {
        let policy = PolicyRead::default();
        let line_count = line_count(
            &summary(),
            &names(),
            Format::Json,
            &Extras {
                policy: Some(&policy),
                ..Extras::default()
            },
            TYPES_FOCUS,
        );
        assert_eq!(
            line_count[4],
            "{\"tipo\":\"politica_audio\",\"medida\":false}"
        );
    }
}
