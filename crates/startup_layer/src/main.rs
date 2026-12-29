//! `blindtext` binary, the only composition root.

#![forbid(unsafe_code)]
// outside Linux the events command does not exist and its parts are left unused
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

mod config;
mod diagnostics;
mod order;
mod screen_reader;
mod voice_places;

/// with `count-reservations`, the binary counts the memory reservations of the thread that serves
/// focus events.
#[cfg(feature = "count-reservations")]
#[global_allocator]
static ALLOCATOR_COUNTER: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

use messages::language::SessionLanguage;
use std::process::ExitCode;

use crate::order::{
    CliCommand, DiagnosticCommand, ReaderOptions, parse_localized, session_language,
};
use crate::screen_reader::VoiceKey;
use crate::screen_reader::configuration::ReaderConfig;

fn main() -> ExitCode {
    let language = session_language();
    let parameters = parse_localized(language);
    let outcome = match parameters.order {
        // `blindtext reader` is the explicit synonym of the reader
        Some(CliCommand::Reader(options)) => run_reader(&options, language),
        Some(CliCommand::Config { action_event }) => config::run(&action_event, language),
        Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::Events(options),
        }) => diagnostics::events::execute(&options),
        Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::Tree(options),
        }) => diagnostics::tree::execute(&options),
        Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::Focus(options),
        }) => diagnostics::navigation_target::execute(&options),
        Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::UserSettings(options),
        }) => diagnostics::settings::execute(&options),
        Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::SpeakFocus(options),
        }) => diagnostics::speak_focus::execute(&options),
        Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::Latency(options),
        }) => diagnostics::latency::execute(&options).map_err(Into::into),
        // without a subcommand it starts the reader, which is the normal mode of use
        None => run_reader(&parameters.screen_reader, language),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", diagnostics::texts::error_fatal(error.as_ref()));
            ExitCode::FAILURE
        }
    }
}

// The chosen voice says its name, or eSpeak tells that it speaks in its place.
fn greeting_of_choice(configuration: &ReaderConfig) -> screen_reader::Greeting {
    let chosen = configuration.voice;
    let heard = application_layer::voice_choice::as_heard(chosen, &crate::voice_places::shelf());
    if configuration.speech_effective() == chosen {
        screen_reader::Greeting::VoiceChosen(heard)
    } else {
        screen_reader::Greeting::VoiceTooSlow(heard)
    }
}

// Read preferences at startup and on service reload, with CLI overrides.
fn run_reader(options: &ReaderOptions, language: SessionLanguage) -> screen_reader::Outcome {
    screen_reader::execute(language, options.replace, || {
        let read_items = config::read_for_reader(language);
        let key = VoiceKey::of_environment();
        let mut configuration = options.configuration(read_items.preferences());
        if key != VoiceKey::Unused {
            configuration.voice = read_items.preferences().voice;
        }
        let greeting_state = if key == VoiceKey::Now {
            greeting_of_choice(&configuration)
        } else if read_items.alerts().is_empty() {
            screen_reader::Greeting::Normal
        } else {
            screen_reader::Greeting::WithNoticeOfConfiguration
        };
        (configuration, greeting_state)
    })
}
