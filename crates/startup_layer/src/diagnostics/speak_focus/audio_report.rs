//! what `speak-focus` prints about the audio on close: what the callback counted, its defects, and
//! the quantum that pipewire says the graph has.
//!
//! the effective quantum comes from `pw_stream_get_time`: `size` is the size of the buffer that
//! pipewire asks of the stream, in frames of the stream, and `delay` the delay reported toward the
//! device, in the unit that `rate` says. these are graph data, not a key-to-audio measurement.
//! separately, the callback notes the smallest and the largest cycle it received, which does not
//! depend on `pw_stream_get_time` answering.

use std::io;

use ffi_pipewire::{ErrorStream, TimeOutput};
use infrastructure_audio::{CutsAudio, PolicyCallback};
use messages::speak_focus::{
    NOTICE_CUTS_AUDIO, TYPE_AUDIO_CALLBACK, TYPE_AUDIO_CUTS, TYPE_AUDIO_POLICY,
    TYPE_HOW_MUCH_EFFECTIVE,
};

use crate::diagnostics::output_result::Output;
use crate::diagnostics::text_line::Data;
use crate::screen_reader::audio_counters::SnapshotAudio;
use crate::screen_reader::policy::name_policy;

/// the run's audio, to print.
pub struct ReportAudio {
    pub counted: SnapshotAudio,
    /// the defects the callback counted: sub-runs and late callbacks.
    pub cuts: CutsAudio,
    /// the callback thread's policy, if it managed to publish it.
    pub policy: Option<PolicyCallback>,
    /// the latency requested from pipewire, as `(pictures, base)`.
    pub requested_entry: (u32, u32),
    /// the stream time query, made before closing the stream.
    pub time_elapsed: Result<TimeOutput, ErrorStream>,
}

impl ReportAudio {
    /// there were audio cuts or late callbacks: it is a defect, not a statistical figure.
    #[must_use]
    pub const fn fallback_default(&self) -> bool {
        self.cuts.subruns > 0 || self.cuts.late_items > 0
    }
}

/// an unsigned number as data; it saturates instead of failing.
fn number(input_value: u64) -> Data {
    Data::Number(i64::try_from(input_value).unwrap_or(i64::MAX))
}

/// prints what the callback counted, its defects (cuts and late ones) and the effective quantum. if
/// there is any defect, it also warns on standard error.
///
/// # Errors
/// the write fails.
pub fn print_output(output_result: &mut Output<'_>, report: &ReportAudio) -> io::Result<()> {
    let counted = report.counted;
    output_result.text_line(
        TYPE_AUDIO_CALLBACK,
        &[
            ("callbacks", number(counted.callbacks)),
            ("parciales", number(counted.partial_items)),
            ("vacios_tras_datos", number(counted.empty_after_data)),
            ("descartadas", number(counted.dropped_items)),
            ("ciclo_minimo", number(counted.cycle_minimum)),
            ("ciclo_maximo", number(counted.cycle_maximum)),
        ],
    )?;
    output_result.text_line(
        TYPE_AUDIO_CUTS,
        &[
            ("subcorridas", number(report.cuts.subruns)),
            ("tardios", number(report.cuts.late_items)),
            ("profundidad_maxima", number(report.cuts.depth_maximum)),
            ("bloques_en_cero", number(report.cuts.blocks_in_zero)),
            (
                "muestras_de_relleno",
                number(report.cuts.samples_of_padding),
            ),
            ("defecto", report.fallback_default().into()),
        ],
    )?;
    if report.fallback_default() {
        eprintln!("{NOTICE_CUTS_AUDIO}");
    }
    print_policy(output_result, report.policy)?;
    let (pictures, base) = report.requested_entry;
    let mut data_fields: Vec<(&str, Data)> = vec![
        ("pedido_cuadros", number(u64::from(pictures))),
        ("pedido_base", number(u64::from(base))),
    ];
    match &report.time_elapsed {
        Ok(time_elapsed) => data_fields.extend(fields_of_time(time_elapsed)),
        Err(error) => data_fields.push(("error", error.to_string().into())),
    }
    output_result.text_line(TYPE_HOW_MUCH_EFFECTIVE, &data_fields)
}

/// the callback thread's scheduling policy line. if the callback did not manage to publish it, it
/// says it was not measured.
fn print_policy(output_result: &mut Output<'_>, policy: Option<PolicyCallback>) -> io::Result<()> {
    let Some(policy) = policy else {
        return output_result.text_line(TYPE_AUDIO_POLICY, &[("medida", false.into())]);
    };
    output_result.text_line(
        TYPE_AUDIO_POLICY,
        &[
            ("medida", true.into()),
            ("politica", name_policy(policy.scheduling).into()),
            ("prioridad", i64::from(policy.precedence).into()),
            ("tiempo_real", policy.is_time_real().into()),
        ],
    )
}

/// the `pw_time` fields that matter for the quantum.
fn fields_of_time(time_elapsed: &TimeOutput) -> [(&'static str, Data); 6] {
    [
        ("size", number(time_elapsed.size)),
        ("rate_num", number(u64::from(time_elapsed.rate_num))),
        ("rate_denom", number(u64::from(time_elapsed.rate_denom))),
        ("delay", Data::Number(time_elapsed.delay)),
        ("queued", number(time_elapsed.queued)),
        ("buffered", number(time_elapsed.buffered)),
    ]
}
