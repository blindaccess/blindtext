//! `blindtext diagnostics latency` (f01.028): percentiles per stage from the raw marks.
//!
//! reads what `diagnostico hablar-foco` prints (from a file or from standard input, in text or
//! json) and writes one line per segment between stages, plus the end-to-end total and the audio
//! cuts with late callbacks. the calculation is from `concurrency::latency`, the same one
//! `latency_benchmark` uses; here it is only read and written. works on any system: it does not touch
//! the bus or the audio.

mod attribution;
mod extras;
mod hits;
mod line_fields;
mod reading;
mod report;

use std::fs::File;
use std::io::{self, BufRead, BufReader, Write as _};
use std::path::Path;

use std::collections::{BTreeMap, BTreeSet};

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
    #[error("{text}: {0}", text = NO_COULD_READ)]
    Reading(#[from] io::Error),
    #[error("{text}", text = WITHOUT_MARKS)]
    WithoutMarks,
    #[error("{text}", text = SCHEMA_INVALID)]
    Schema(#[from] ErrorSchema),
    #[error("{text}", text = WITHOUT_CAUSES_COMPLETE)]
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
/// separated by their number: the cut ones start at [`FIRST_STAGE_CUTOFF`].
fn calculate(reading: &reading::Reading, value_format: Format) -> Result<Output, ErrorLatency> {
    if reading.marks.is_empty() {
        return Err(ErrorLatency::WithoutMarks);
    }
    let mut line_count = Vec::new();
    let navigation_target =
        summarize_section(reading, value_format, Section::Focus, &mut line_count)?;
    if navigation_target.is_none() {
        general_lines(reading, value_format, &mut line_count);
    }
    let cutoff = summarize_section(reading, value_format, Section::Cutoff, &mut line_count)?;
    let reverberation = summarize_section(reading, value_format, Section::Echo, &mut line_count)?;
    let report = summarize_section(reading, value_format, Section::TextContent, &mut line_count)?;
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
    let complete_text = report.as_ref().map_or(0, |summary| summary.complete_items);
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

/// without a focus section the general figures of the run still go out once.
fn general_lines(reading: &reading::Reading, value_format: Format, line_count: &mut Vec<String>) {
    let (extras, _) = extras_and_types(reading, Section::Focus);
    line_count.extend(report::extra_lines(&extras, value_format));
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

/// the stages that a path cannot miss: without them nothing was measured from end to end.
fn ends_of(section_body: Section) -> &'static [u8] {
    match section_body {
        Section::Focus => &[1, 8],
        Section::Cutoff => &[FIRST_STAGE_CUTOFF, FIRST_STAGE_CUTOFF + 2],
        Section::Echo => &[FIRST_STAGE_ECHO, FIRST_STAGE_ECHO + 3],
        // a cursor may move without a key, so only the sound is required
        Section::TextContent => &[FIRST_STAGE_TEXT + 4],
        Section::Continuation | Section::Speech => &[],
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
                policies: &reading.policies_audio,
                discarded_overload: reading.discarded_overload,
                unattributed: reading.unattributed,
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
    let mut stages: BTreeSet<u8> = names.keys().copied().collect();
    stages.extend(ends_of(section_body));
    if section_body == Section::TextContent && stages.len() == 1 {
        // a sound alone took no time from anywhere, so the beginning is missed
        stages.insert(FIRST_STAGE_TEXT);
    }
    let stages: Vec<u8> = stages.into_iter().collect();
    let mut schema = SchemaStages::new(&stages)?;
    if section_body == Section::Echo {
        // the immediate echo does not wait for the insertion
        schema = schema.with_optional(FIRST_STAGE_ECHO + 1);
    }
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
        _ => Ok(Box::new(io::stdin().lock())),
    }
}

#[cfg(test)]
mod tests;
