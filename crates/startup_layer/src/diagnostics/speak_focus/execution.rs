//! the `speak-focus` command: the hook that prints about the reader's run.
//!
//! the reader prints nothing; this hook adds, at start, the real-time notice, the affinity that was
//! applied, and the `ready_state` line that test scripts wait for, and at close, what was said, the
//! marks, the counts, the audio report and the bus deregistration.

use application_layer::voice_port::VoiceOutput;
use domain::ReaderVoice;
use messages::speak_focus::{
    TYPE_AFFINITY, TYPE_NOTICE_TIME_REAL, TYPE_READY, TYPE_WAKE_BUS, TYPE_WITHOUT_KEYBOARD,
};
use messages::{
    language::SessionLanguage,
    screen_reader::{MissingVoice, ReaderAnnouncement},
};

use super::audio_report::ReportAudio;
use super::summary;
use crate::diagnostics::output_result::{Output, write_deregistration};
use crate::diagnostics::text_line::Format;
use crate::order::SpeakFocusOptions;
use crate::screen_reader::hook_callback::{Hook, ShutdownData};
use crate::screen_reader::policy::{PolicyCallback, name_policy};
use crate::screen_reader::{Outcome, SchedulingApplied};

/// the diagnostic hook: prints what the real reader stays silent about.
struct HookDiagnostic<'a> {
    output_result: Output<'a>,
    options: SpeakFocusOptions,
}

impl Hook for HookDiagnostic<'_> {
    fn begin_state(
        &mut self,
        (voice_output, _): (&mut dyn VoiceOutput, SessionLanguage),
        scheduling: SchedulingApplied,
        policy: Option<PolicyCallback>,
        keyboard_foreign: Option<ReaderAnnouncement>,
        notice_speech: Option<MissingVoice>,
    ) -> Outcome {
        if let Some(notice) = notice_speech {
            eprintln!(
                "{}",
                notice.notice(messages::language::SessionLanguage::Spanish)
            );
        }
        let voice = if notice_speech.is_some() {
            ReaderVoice::Espeak
        } else {
            self.options.configuration().speech_effective()
        };
        let engine = infrastructure_config::name_speech(&voice);
        self.output_result
            .text_line("motor_voz", &[("nombre", engine.into())])?;
        print_policy(&mut self.output_result, policy)?;
        print_wait(&mut self.output_result, scheduling, &self.options)?;
        if let Some(holder) = keyboard_foreign {
            let reason = reason_without_keyboard(holder);
            self.output_result
                .text_line(TYPE_WITHOUT_KEYBOARD, &[("motivo", reason.into())])?;
        }
        // Orca already speaks, and both would be heard at once
        if matches!(keyboard_foreign, Some(ReaderAnnouncement::KeyboardOccupied)) {
            voice_output.mute_audio();
        }
        // the test scripts wait for this line before they start moving focus
        self.output_result.text_line(TYPE_READY, &[])?;
        Ok(())
    }

    fn shut(&mut self, project_data: ShutdownData<'_, '_, '_>) -> Outcome {
        let ShutdownData {
            journal,
            wakeups,
            counters,
            readers,
            audio,
            unregistration,
        } = project_data;
        let report = ReportAudio {
            counted: audio.counted,
            cuts: audio.cuts,
            policy: audio.policy,
            requested_entry: audio.requested_entry,
            time_elapsed: audio.time_elapsed,
        };
        summary::print_output(
            &mut self.output_result,
            readers,
            journal,
            &counters,
            &report,
        )?;
        for (cause, nanos) in wakeups.iter() {
            self.output_result.text_line(
                TYPE_WAKE_BUS,
                &[
                    ("causa", i64::from(cause).into()),
                    ("nanos", i64::try_from(nanos).unwrap_or(i64::MAX).into()),
                ],
            )?;
        }
        write_deregistration(&mut self.output_result, unregistration?)?;
        Ok(())
    }
}

/// runs the reader's run with the diagnostic hook.
///
/// # Errors
/// the same as the reader's run, plus those of the output writing.
pub fn execute(options: &SpeakFocusOptions) -> Outcome {
    let standard_form = std::io::stdout();
    let mut hook_callback = HookDiagnostic {
        output_result: Output::new(standard_form.lock(), format_of(options)),
        options: options.clone(),
    };
    crate::screen_reader::execution::run(
        &options.configuration(),
        messages::language::SessionLanguage::Spanish,
        &mut hook_callback,
    )
}

/// why the reader started without its keys.
const fn reason_without_keyboard(holder: ReaderAnnouncement) -> &'static str {
    match holder {
        ReaderAnnouncement::KeyboardOccupied => "orca",
        _ => "monitor_ocupado",
    }
}

/// text or json, depending on `--json`.
const fn format_of(options: &SpeakFocusOptions) -> Format {
    if options.json {
        Format::Json
    } else {
        Format::TextContent
    }
}

/// the real-time notice line, which the run also says aloud.
fn print_policy(
    output_result: &mut Output<'_>,
    policy: Option<PolicyCallback>,
) -> std::io::Result<()> {
    let Some(policy) = policy else {
        return Ok(());
    };
    if policy.is_time_real() {
        return Ok(());
    }
    output_result.text_line(
        TYPE_NOTICE_TIME_REAL,
        &[
            ("politica", name_policy(policy.scheduling).into()),
            ("prioridad", i64::from(policy.precedence).into()),
        ],
    )
}

/// the kernel CPU (zero and `fijada=0` if it was not pinned), the share that was requested (zero if
/// none), and the configured spin, for the measurement.
fn print_wait(
    output_result: &mut Output<'_>,
    scheduling: SchedulingApplied,
    options: &SpeakFocusOptions,
) -> std::io::Result<()> {
    let SchedulingApplied { cpu, portion_us } = scheduling;
    output_result.text_line(
        TYPE_AFFINITY,
        &[
            ("fijada", i64::from(cpu.is_some()).into()),
            ("cpu", i64::from(cpu.unwrap_or(0)).into()),
            (
                "porcion_us",
                i64::try_from(portion_us).unwrap_or(i64::MAX).into(),
            ),
            (
                "giro_us",
                i64::try_from(options.rotation_us)
                    .unwrap_or(i64::MAX)
                    .into(),
            ),
            (
                "ventana_ms",
                i64::try_from(options.window_rotation_ms)
                    .unwrap_or(i64::MAX)
                    .into(),
            ),
        ],
    )
}
