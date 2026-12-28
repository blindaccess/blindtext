//! what `hablar-foco` prints on exit: what was said, the latency marks and the counts.
//!
//! the marks are printed raw, one per line, with their stage, their cause and their time. the
//! percentiles per stage are calculated by `blindtext diagnostico latencia` (f01.028) by reading
//! these lines; the calculation lives in `concurrencia::latencia` (decision 0052). the rest of this
//! file only counts.

use std::io;

use concurrency::ReaderMarks;
#[cfg(feature = "contar-reservas")]
use messages::speak_focus::{
    FIELD_FOCUSES_MEASURED, FIELD_FOCUSES_WITH_RESERVATIONS, FIELD_MAXIMUM_RESERVATIONS_FOCUS,
    TYPE_RESERVATIONS_FOCUS,
};
use messages::speak_focus::{
    FOCUSES_AFTER_PREWARMED, FOCUSES_AFTER_PREWARMED_FIRST_TIME, FOCUSES_WITHOUT_PREWARMED,
    FOCUSES_WITHOUT_PREWARMED_FIRST_TIME, NOTICE_MARKS_LOST, REFERENCES_RECORTADAS,
    SOURCE_APPLICATION, SOURCE_NONE, SOURCE_TOOLKIT, STAGE_UNKNOWN, TYPE_HITS_MIRROR, TYPE_MARK,
    TYPE_MARKS_LOST, TYPE_SAID, TYPE_SPEAK_END, WARMED_CANCELLED, WARMED_COMPLETE, WARMED_STARTED,
};

use super::audio_report::{ReportAudio, print_output as print_audio};
use crate::diagnostics::output_result::Output;
use crate::diagnostics::text_line::Data;
use crate::screen_reader::Log;
use crate::screen_reader::continuation_stages::StageContinuation;
use crate::screen_reader::cut_stages::StageCutoff;
use crate::screen_reader::echo_stages::StageEcho;
use crate::screen_reader::event_loop::{Counters, SourceName};
use crate::screen_reader::stages::Stage;
use crate::screen_reader::text_stages::StageText;
use crate::screen_reader::voice_stages::StageSpeech;

/// prints everything from the close, in order: what was said, the marks and the counts. the marks
/// come from two rings: the loop's and the audio callback's; they are printed one after the other,
/// and whoever reads them groups them by cause.
///
/// # Errors
/// the write fails.
pub fn print_output(
    output_result: &mut Output<'_>,
    readers: &mut [&mut ReaderMarks],
    journal: &Log,
    counters: &Counters,
    audio: &ReportAudio,
) -> io::Result<()> {
    print_sayings(output_result, journal)?;
    let losses = print_marks(output_result, readers)?;
    print_end(output_result, counters, journal.losses())?;
    print_hits(output_result, counters)?;
    #[cfg(feature = "contar-reservas")]
    print_reservations(output_result, counters)?;
    print_audio(output_result, audio)?;
    if losses > 0 {
        eprintln!("{NOTICE_MARKS_LOST}");
    }
    Ok(())
}

/// one line per phrase said, with the cause that originated it.
fn print_sayings(output_result: &mut Output<'_>, journal: &Log) -> io::Result<()> {
    for declared_value in journal.sayings() {
        output_result.text_line(
            TYPE_SAID,
            &[
                ("causa", i64::from(declared_value.cause).into()),
                ("frase", declared_value.phrase.as_str().into()),
            ],
        )?;
    }
    Ok(())
}

/// one line per mark of each ring and another with the lost ones from all of them; returns how many
/// were lost.
fn print_marks(
    output_result: &mut Output<'_>,
    readers: &mut [&mut ReaderMarks],
) -> io::Result<u64> {
    let mut losses = 0_u64;
    for screen_reader in readers {
        for mark in screen_reader.pending_items() {
            let object_name = name_of_stage(mark.stage);
            output_result.text_line(
                TYPE_MARK,
                &[
                    ("etapa", i64::from(mark.stage).into()),
                    ("nombre", object_name.into()),
                    ("causa", i64::from(mark.cause).into()),
                    (
                        "nanos",
                        i64::try_from(mark.nanos).unwrap_or(i64::MAX).into(),
                    ),
                ],
            )?;
        }
        losses = losses.saturating_add(screen_reader.losses());
    }
    output_result.text_line(
        TYPE_MARKS_LOST,
        &[("cantidad", i64::try_from(losses).unwrap_or(i64::MAX).into())],
    )?;
    Ok(losses)
}

/// the name of a focus or cut stage; the ones it does not know are said as unknown.
fn name_of_stage(number: u8) -> &'static str {
    if let Some(stage) = Stage::from_number(number) {
        return stage.object_name();
    }
    if let Some(stage) = StageCutoff::from_number(number) {
        return stage.object_name();
    }
    if let Some(stage) = StageEcho::from_number(number) {
        return stage.object_name();
    }
    if let Some(stage) = StageContinuation::from_number(number) {
        return stage.object_name();
    }
    if let Some(stage) = StageSpeech::from_number(number) {
        return stage.object_name();
    }
    if let Some(stage) = StageText::from_number(number) {
        return stage.object_name();
    }
    STAGE_UNKNOWN
}

/// the closing counts line.
fn print_end(
    output_result: &mut Output<'_>,
    counters: &Counters,
    sayings_lost: u64,
) -> io::Result<()> {
    let mut project_data: Vec<(&str, Data)> = fields_end(counters)
        .iter()
        .chain(fields_end_remainder(counters).iter())
        .map(|(keycode, input_value)| {
            (
                *keycode,
                Data::Number(i64::try_from(*input_value).unwrap_or(i64::MAX)),
            )
        })
        .collect();
    project_data.push((
        "dichos_perdidos",
        Data::Number(i64::try_from(sayings_lost).unwrap_or(i64::MAX)),
    ));
    output_result.text_line(TYPE_SPEAK_END, &project_data)
}

/// one line per toolkit with its focus events and those resolved with zero bus round trips
/// (f06.037).
fn print_hits(output_result: &mut Output<'_>, counters: &Counters) -> io::Result<()> {
    let others = counters.hits.others();
    for toolkit in counters.hits.toolkits().chain(others.iter()) {
        let origin_state = match toolkit.origin_state {
            SourceName::Toolkit => SOURCE_TOOLKIT,
            SourceName::ApplicationInstance => SOURCE_APPLICATION,
            SourceName::NothingSelected => SOURCE_NONE,
        };
        output_result.text_line(
            TYPE_HITS_MIRROR,
            &[
                ("toolkit", toolkit.object_name.as_str().into()),
                ("origen", origin_state.into()),
                ("focos", Data::Number(i64::from(toolkit.item_count.focuses))),
                (
                    "cero_viajes",
                    Data::Number(i64::from(toolkit.item_count.zero_round_trips)),
                ),
            ],
        )?;
    }
    Ok(())
}

/// the memory reservation line of each focus path; it only exists with `contar-reservas` (f11.031).
#[cfg(feature = "contar-reservas")]
fn print_reservations(output_result: &mut Output<'_>, counters: &Counters) -> io::Result<()> {
    output_result.text_line(
        TYPE_RESERVATIONS_FOCUS,
        &[
            (
                FIELD_FOCUSES_MEASURED,
                Data::Number(i64::from(counters.focuses_measured)),
            ),
            (
                FIELD_FOCUSES_WITH_RESERVATIONS,
                Data::Number(i64::from(counters.focuses_with_reservations)),
            ),
            (
                FIELD_MAXIMUM_RESERVATIONS_FOCUS,
                Data::Number(i64::from(counters.maximum_reservations_focus)),
            ),
        ],
    )
}

/// the run's counters printed in the closing line.
fn fields_end(counters: &Counters) -> [(&'static str, u64); 24] {
    [
        ("focos", u64::from(counters.focuses)),
        ("reemplazados", u64::from(counters.replaced)),
        ("sin_texto", u64::from(counters.without_text)),
        ("segundos_dichos", u64::from(counters.seconds_sayings)),
        (
            "segundos_descartados",
            u64::from(counters.seconds_discarded),
        ),
        ("profundidad_continuacion", counters.depth_continuation),
        ("bloques_voz", counters.blocks_speech),
        ("bloques_voz_en_cero", counters.blocks_speech_in_zero),
        ("lotes_iniciados", u64::from(counters.batches_started)),
        ("lotes_cancelados", u64::from(counters.batches_cancelled)),
        ("rechazos_cola", u64::from(counters.rejections_queue)),
        ("reintentos_ok", u64::from(counters.retries_ok)),
        (
            "pendientes_reemplazados",
            u64::from(counters.pending_replaced),
        ),
        (
            "descartes_sobrecarga",
            u64::from(counters.discarded_overload),
        ),
        ("cortes_tecla", u64::from(counters.cuts_key)),
        ("cortes_fallidos", u64::from(counters.cuts_failed)),
        ("textos_cortados", u64::from(counters.texts_cut)),
        ("textos_fallidos", u64::from(counters.texts_failed)),
        ("entrada_fallida", u64::from(counters.input_failed)),
        ("entrada_fin", u64::from(counters.input_end)),
        ("ecos_dichos", u64::from(counters.echoes_sayings)),
        ("ecos_en_contrasena", u64::from(counters.echoes_in_password)),
        ("ecos_sin_tecla", u64::from(counters.echoes_without_key)),
        ("ecos_descartados", u64::from(counters.echoes_discarded)),
    ]
}

/// the voice, bus, audio and reference counters of the closing line.
fn fields_end_remainder(counters: &Counters) -> [(&'static str, u64); 18] {
    [
        ("rechazadas", u64::from(counters.declined_items)),
        ("viajes", u64::from(counters.round_trips)),
        ("lotes_fallidos", u64::from(counters.batches_failed)),
        ("bus_perdido", u64::from(counters.lost_bus)),
        ("bus_reconectado", u64::from(counters.reconnected_bus)),
        ("audio_copiadas", counters.audio_copied),
        ("escrituras_bloqueadas", counters.writes_blocked),
        (
            "primer_pcm_tras_espera_de_lugar",
            u64::from(counters.first_pcm_after_wait_of_place),
        ),
        ("rachas_con_giro", u64::from(counters.streaks_with_rotation)),
        ("tramos_de_giro", counters.segments_of_rotation),
        (
            REFERENCES_RECORTADAS,
            u64::from(counters.references_recortadas),
        ),
        (WARMED_STARTED, u64::from(counters.warmed_started)),
        (WARMED_COMPLETE, u64::from(counters.warmed_complete)),
        (WARMED_CANCELLED, u64::from(counters.warmed_cancelled)),
        (
            FOCUSES_AFTER_PREWARMED,
            u64::from(counters.focuses_after_prewarmed),
        ),
        (
            FOCUSES_AFTER_PREWARMED_FIRST_TIME,
            u64::from(counters.focuses_after_prewarmed_first_time),
        ),
        (
            FOCUSES_WITHOUT_PREWARMED,
            u64::from(counters.focuses_without_prewarmed),
        ),
        (
            FOCUSES_WITHOUT_PREWARMED_FIRST_TIME,
            u64::from(counters.focuses_without_prewarmed_first_time),
        ),
    ]
}
