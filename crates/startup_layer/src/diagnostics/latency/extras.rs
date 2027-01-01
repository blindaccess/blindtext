//! The lines of what a run tells besides its marks.

use infrastructure_audio::CutsAudio;
use messages::latency::{TYPE_CUTS_AUDIO, TYPE_OVERLOAD, TYPE_POLICY_AUDIO, TYPE_UNATTRIBUTED};

use super::reading::PolicyRead;
use super::report::{Extras, integer};
use crate::diagnostics::text_line::{Data, Format, assemble};

/// the lines of what the run tells besides its marks.
#[must_use]
pub fn extra_lines(extras: &Extras<'_>, value_format: Format) -> Vec<String> {
    let mut line_count = Vec::new();
    if let Some(cuts) = extras.cuts {
        line_count.push(line_cuts(cuts, value_format));
    }
    let policies = extras.policies.iter();
    line_count.extend(policies.map(|policy| line_policy(policy, value_format)));
    if let Some(drops) = extras.discarded_overload {
        line_count.push(assemble(
            value_format,
            TYPE_OVERLOAD,
            &[("descartes", integer(drops))],
        ));
    }
    if extras.unattributed > 0 {
        line_count.push(assemble(
            value_format,
            TYPE_UNATTRIBUTED,
            &[("cantidad", integer(extras.unattributed))],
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
