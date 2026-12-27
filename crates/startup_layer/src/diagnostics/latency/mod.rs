//! `blindtext diagnostico latencia` (f01.028): percentiles per stage from the raw marks.
//!
//! reads what `diagnostico hablar-foco` prints (from a file or from standard input, in text or
//! json) and writes one line per segment between stages, plus the end-to-end total and the audio
//! cuts with late callbacks. the calculation is from `concurrencia::latencia`, the same one
//! `banco_latencia` uses; here it is only read and written. works on any system: it does not touch
//! the bus or the audio.

mod attribution;
mod hits;
mod line_fields;
mod reading;
mod report;

use std::fs::File;
use std::io::{self, BufRead, BufReader, Write as _};
use std::path::Path;

use std::collections::BTreeMap;

use concurrency::latency::stages::{ErrorSchema, SchemaStages, SummaryStages, summarize};
use messages::latency::{NO_COULD_READ, SCHEMA_INVALID, WITHOUT_CAUSES_COMPLETE, WITHOUT_MARKS};
use messages::speak_focus::{
    FIRST_STAGE_CONTINUATION, FIRST_STAGE_CUTOFF, FIRST_STAGE_ECHO, FIRST_STAGE_SPEECH,
    FIRST_STAGE_TEXT, NOTICE_CUTS_AUDIO, NOTICE_MARKS_LOST,
};

use crate::diagnostics::text_line::Format;
use crate::order::LatencyOptions;

/// why the latency could not be calculated; the text comes from the message catalog.
#[derive(Debug, thiserror::Error)]
pub enum ErrorLatency {
    #[error("{spoken_text}: {0}", spoken_text = NO_COULD_READ)]
    Reading(#[from] io::Error),
    #[error("{spoken_text}", spoken_text = WITHOUT_MARKS)]
    WithoutMarks,
    #[error("{spoken_text}", spoken_text = SCHEMA_INVALID)]
    Schema(#[from] ErrorSchema),
    #[error("{spoken_text}", spoken_text = WITHOUT_CAUSES_COMPLETE)]
    WithoutCausesComplete,
}

/// runs the command.
///
/// # Errors
/// reading fails, writing the output fails, the input has no marks, or no cause reached all the
/// stages of its section.
pub fn execute(options: &LatencyOptions) -> Result<(), ErrorLatency> {
    let value_format = format_of(options);
    let reading = reading::read_from(open_resource(options.file_item.as_deref())?)?;
    let output_result = calculate(&reading, value_format)?;
    author(&output_result)?;
    if missing_causes(&output_result) {
        return Err(ErrorLatency::WithoutCausesComplete);
    }
    Ok(())
}

/// the format requested on the command line.
fn format_of(options: &LatencyOptions) -> Format {
    if options.json {
        Format::Json
    } else {
        Format::TextContent
    }
}

/// writes the lines and the notices to standard output.
fn author(output_result: &Output) -> io::Result<()> {
    let mut standard_form = io::stdout().lock();
    for text_line in &output_result.line_count {
        writeln!(standard_form, "{text_line}")?;
    }
    standard_form.flush()?;
    notify(output_result);
    Ok(())
}

/// no cause reached all the stages of the section that the input brings.
fn missing_causes(output_result: &Output) -> bool {
    let complete_items = output_result.complete_items
        + output_result.complete_cutoff
        + output_result.complete_echo
        + output_result.complete_text;
    complete_items == 0
}

/// warns on standard error about what makes the run doubtful or defective.
fn notify(output_result: &Output) {
    if output_result.losses > 0 {
        eprintln!("{NOTICE_MARKS_LOST}");
    }
    if output_result.fallback_default {
        eprintln!("{NOTICE_CUTS_AUDIO}");
    }
}

/// what is printed and what decides the exit code.
struct Output {
    line_count: Vec<String>,
    /// complete causes of the focus path.
    complete_items: usize,
    /// complete causes of the key cut.
    complete_cutoff: usize,
    /// complete causes of the character echo.
    complete_echo: usize,
    /// complete causes of the cursor text.
    complete_text: usize,
    losses: u64,
    /// the run has audio cuts or late callbacks: it is a defect and it is reported.
    fallback_default: bool,
}

/// computes the reader's summary, in two sections: the focus path and the key cut. the stages are
/// separated by their number: the cut ones start at [`PRIMERA_ETAPA_CORTE`].
fn calculate(reading: &reading::Reading, value_format: Format) -> Result<Output, ErrorLatency> {
    if reading.marks.is_empty() {
        return Err(ErrorLatency::WithoutMarks);
    }
    let mut line_count = Vec::new();
    let navigation_target =
        summarize_section(reading, value_format, Section::Focus, &mut line_count)?;
    let cutoff = summarize_section(reading, value_format, Section::Cutoff, &mut line_count)?;
    let reverberation = summarize_section(reading, value_format, Section::Echo, &mut line_count)?;
    let spoken_text =
        summarize_section(reading, value_format, Section::TextContent, &mut line_count)?;
    summarize_section(
        reading,
        value_format,
        Section::Continuation,
        &mut line_count,
    )?;
    summarize_section(reading, value_format, Section::Speech, &mut line_count)?;
    line_count.extend(attribution::lines_source(
        &reading.marks,
        &reading.names,
        value_format,
    ));
    line_count.extend(reading.hits.line_count(value_format));
    let complete_items = navigation_target
        .as_ref()
        .map_or(0, |summary| summary.complete_items);
    let complete_cutoff = cutoff.as_ref().map_or(0, |summary| summary.complete_items);
    let complete_echo = reverberation
        .as_ref()
        .map_or(0, |summary| summary.complete_items);
    let complete_text = spoken_text
        .as_ref()
        .map_or(0, |summary| summary.complete_items);
    let fallback_default = reading
        .cuts
        .is_some_and(|cuts| cuts.subruns > 0 || cuts.late_items > 0);
    Ok(Output {
        line_count,
        complete_items,
        complete_cutoff,
        complete_echo,
        complete_text,
        losses: reading.losses,
        fallback_default,
    })
}

/// which section a mark belongs to, by its stage number.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Section {
    Focus,
    Cutoff,
    Echo,
    /// the second part of a focus, after the first.
    Continuation,
    /// the voice worker's times, attributed to the cause of each phrase.
    Speech,
    TextContent,
}

/// the section of a stage: focus comes before the cut and the cut before the echo.
fn section_of(stage: u8) -> Section {
    if stage >= FIRST_STAGE_TEXT {
        Section::TextContent
    } else if stage >= FIRST_STAGE_SPEECH {
        Section::Speech
    } else if stage >= FIRST_STAGE_CONTINUATION {
        Section::Continuation
    } else if stage >= FIRST_STAGE_ECHO {
        Section::Echo
    } else if stage >= FIRST_STAGE_CUTOFF {
        Section::Cutoff
    } else {
        Section::Focus
    }
}

/// the extras and line types of each section: only focus carries the audio defects.
fn extras_and_types(
    reading: &reading::Reading,
    section_body: Section,
) -> (report::Extras<'_>, report::Types) {
    match section_body {
        Section::Focus => (
            report::Extras {
                cuts: reading.cuts,
                policy: reading.policy_audio.as_ref(),
                discarded_overload: reading.discarded_overload,
            },
            report::TYPES_FOCUS,
        ),
        Section::Cutoff => (report::Extras::default(), report::TYPES_CUTOFF),
        Section::Echo => (report::Extras::default(), report::TYPES_ECHO),
        Section::TextContent => (report::Extras::default(), report::TYPES_TEXT),
        Section::Continuation => (report::Extras::default(), attribution::TYPES_CONTINUATION),
        Section::Speech => (report::Extras::default(), attribution::TYPES_SPEECH),
    }
}

/// summarizes a section and adds its lines. returns `None` if the input has no marks for that
/// section.
fn summarize_section(
    reading: &reading::Reading,
    value_format: Format,
    section_body: Section,
    line_count: &mut Vec<String>,
) -> Result<Option<SummaryStages>, ErrorLatency> {
    let mut marks = Vec::new();
    let mut names = BTreeMap::new();
    for mark in &reading.marks {
        if section_of(mark.stage) != section_body {
            continue;
        }
        marks.push(*mark);
        if let Some(object_name) = reading.names.get(&mark.stage) {
            names.insert(mark.stage, object_name.clone());
        }
    }
    if marks.is_empty() {
        return Ok(None);
    }
    let stages: Vec<u8> = names.keys().copied().collect();
    let schema = SchemaStages::new_item(&stages)?;
    let summary = summarize(&marks, &schema, reading.losses);
    let (extras, types) = extras_and_types(reading, section_body);
    line_count.extend(report::line_count(
        &summary,
        &names,
        value_format,
        &extras,
        types,
    ));
    Ok(Some(summary))
}

/// the requested file, or standard input if none was requested or `-` was requested.
fn open_resource(file_item: Option<&Path>) -> io::Result<Box<dyn BufRead>> {
    match file_item {
        Some(file_path) if file_path != Path::new("-") => {
            Ok(Box::new(BufReader::new(File::open(file_path)?)))
        }
        _ => Ok(Box::new(BufReader::new(io::stdin()))),
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn read_from(spoken_text: &str) -> reading::Reading {
        reading::read_from(spoken_text.as_bytes()).unwrap()
    }

    #[test]
    fn missing_markers_is_an_error() {
        let error = calculate(&read_from("listo:\n"), Format::TextContent).err();
        assert!(matches!(error, Some(ErrorLatency::WithoutMarks)));
    }

    #[test]
    fn complete_cause_marks_provide_summary_and_total() {
        let reading = read_from(
            "marca: etapa=1 nombre=a causa=1 nanos=0\n\
             marca: etapa=2 nombre=b causa=1 nanos=500\n",
        );
        let output_result = calculate(&reading, Format::TextContent).unwrap();
        assert_eq!(output_result.complete_items, 1);
        assert_eq!(output_result.line_count.len(), 3);
    }

    #[test]
    fn marks_without_complete_cause_are_reported() {
        let reading = read_from(
            "marca: etapa=1 nombre=a causa=1 nanos=0\n\
             marca: etapa=2 nombre=b causa=2 nanos=500\n",
        );
        let output_result = calculate(&reading, Format::TextContent).unwrap();
        assert_eq!(output_result.complete_items, 0);
        assert_eq!(output_result.line_count.len(), 1);
    }

    #[test]
    fn missing_file_is_a_read_error() {
        let error = open_resource(Some(Path::new("/no/existe/marcas.txt"))).err();
        assert!(error.is_some());
    }

    #[test]
    fn mirror_hits_follow_section_reports() {
        let reading = read_from(
            "marca: etapa=1 nombre=a causa=1 nanos=0\n\
             marca: etapa=2 nombre=b causa=1 nanos=500\n\
             aciertos_espejo: toolkit=GTK origen=toolkit focos=4 cero_viajes=3\n",
        );
        let output_result = calculate(&reading, Format::TextContent).unwrap();
        assert_eq!(output_result.line_count.len(), 5);
        assert!(output_result.line_count[3].starts_with("aciertos_espejo: toolkit=GTK"));
        assert_eq!(
            output_result.line_count[4],
            "aciertos_espejo_total: focos=4 cero_viajes=3 tasa_por_mil=750"
        );
    }

    #[test]
    fn cutoff_resumes_in_its_own_section() {
        let reading = read_from(
            "marca: etapa=1 nombre=a causa=9 nanos=0\n\
             marca: etapa=2 nombre=b causa=9 nanos=500\n\
             marca: etapa=101 nombre=tecla_llegada causa=1 nanos=1000\n\
             marca: etapa=102 nombre=generacion_subida causa=1 nanos=1050\n\
             marca: etapa=101 nombre=tecla_llegada causa=2 nanos=2000\n\
             marca: etapa=102 nombre=generacion_subida causa=2 nanos=2070\n",
        );
        let output_result = calculate(&reading, Format::TextContent).unwrap();
        assert_eq!(output_result.complete_items, 1);
        assert_eq!(output_result.line_count.len(), 6);
        assert!(output_result.line_count[3].starts_with("latencia_corte: completas=2"));
        assert!(
            output_result.line_count[4]
                .starts_with("etapa_corte: desde=tecla_llegada hasta=generacion_subida")
        );
        assert!(output_result.line_count[5].starts_with("corte_total: desde=tecla_llegada"));
    }

    #[test]
    fn echo_resumes_in_its_own_section() {
        let reading = read_from(
            "marca: etapa=1 nombre=a causa=1 nanos=0\n\
             marca: etapa=2 nombre=b causa=1 nanos=500\n\
             marca: etapa=111 nombre=tecla_llegada causa=1 nanos=1000\n\
             marca: etapa=113 nombre=orden_a_voz_eco causa=1 nanos=1100\n\
             marca: etapa=114 nombre=primer_cuadro_audible_eco causa=1 nanos=15000\n",
        );
        let output_result = calculate(&reading, Format::TextContent).unwrap();
        assert_eq!(output_result.complete_items, 1);
        assert_eq!(output_result.complete_echo, 1);
        // summary, segment and total of focus; summary, two segments and total of echo
        assert_eq!(output_result.line_count.len(), 7);
        assert!(output_result.line_count[3].starts_with("latencia_eco: completas=1"));
        assert!(
            output_result.line_count[4]
                .starts_with("etapa_eco: desde=tecla_llegada hasta=orden_a_voz_eco")
        );
        assert!(output_result.line_count[6].starts_with("eco_total: desde=tecla_llegada"));
    }

    #[test]
    fn run_with_cutoffs_is_marked_as_defective() {
        let reading = read_from(
            "marca: etapa=1 nombre=a causa=1 nanos=0\n\
             marca: etapa=2 nombre=b causa=1 nanos=500\n\
             audio_cortes: subcorridas=1 tardios=0 defecto=si\n",
        );
        let output_result = calculate(&reading, Format::TextContent).unwrap();
        assert!(output_result.fallback_default);
        assert_eq!(output_result.line_count.len(), 4);
        assert_eq!(
            output_result.line_count[3],
            "cortes_audio: subcorridas=1 tardios=0 defecto=si"
        );
    }

    #[test]
    fn continuation_and_speech_preserve_echo_and_remain_attributed_to_its_cause() {
        let reading = read_from(
            "marca: etapa=111 nombre=tecla_llegada causa=5 nanos=1000\n\
             marca: etapa=113 nombre=orden_a_voz_eco causa=5 nanos=1100\n\
             marca: etapa=114 nombre=primer_cuadro_audible_eco causa=5 nanos=15000\n\
             marca: etapa=121 nombre=continuacion_encolada causa=5 nanos=2000\n\
             marca: etapa=122 nombre=continuacion_primer_pcm causa=5 nanos=9000\n\
             marca: etapa=131 nombre=voz_orden_tomada causa=5 nanos=1200\n\
             marca: etapa=132 nombre=voz_primer_pcm causa=5 nanos=1900\n\
             marca: etapa=133 nombre=voz_fin causa=5 nanos=8000\n",
        );
        let output_result = calculate(&reading, Format::TextContent).unwrap();
        assert_eq!(output_result.complete_echo, 1);
        let spoken_text = output_result.line_count.join("\n");
        assert!(spoken_text.contains("latencia_continuacion: completas=1"));
        assert!(spoken_text.contains("latencia_voz: completas=1"));
        assert!(spoken_text.contains("voz_total: desde=voz_orden_tomada hasta=voz_fin"));
    }

    #[test]
    fn key_and_its_effect_share_the_same_output_cause() {
        let reading = read_from(
            "marca: etapa=101 nombre=tecla_llegada causa=4 nanos=1000\n\
             marca: etapa=102 nombre=generacion_subida causa=4 nanos=1050\n\
             marca: etapa=1 nombre=evento_recibido causa=4 nanos=6000\n\
             marca: etapa=8 nombre=primer_cuadro_audible causa=4 nanos=19000\n",
        );
        let output_result = calculate(&reading, Format::TextContent).unwrap();
        let spoken_text = output_result.line_count.join("\n");
        assert!(spoken_text.contains("origen_tecla: hasta=evento_recibido causas=1 p50_ns=5000"));
        assert!(
            spoken_text.contains("origen_tecla: hasta=primer_cuadro_audible causas=1 p50_ns=18000")
        );
    }
}
