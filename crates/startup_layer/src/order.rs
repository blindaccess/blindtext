//! command line of `blindtext`: syntax only, no logic.

use clap::{Args, Parser, Subcommand};
use messages::language::SessionLanguage;

use domain::{EchoMode, PauseFinal, PauseMaximum, Preferences, ReaderVoice, VoicePath};

use crate::config::ConfigCommand;

mod diagnostics;
mod help;

pub(crate) use help::{parse_localized, session_language};

use crate::screen_reader::configuration::{CoreAffinity, ReaderCompatibility, ReaderConfig};
pub use diagnostics::*;

// The whole command line.
#[derive(Debug, Parser)]
#[command(
    name = "blindtext",
    version,
    about = messages::screen_reader::HELP_PROGRAM,
    args_conflicts_with_subcommands = true
)]
pub struct CommandLine {
    /// the reader's options when there is no subcommand: plain `blindtext` starts the reader.
    #[command(flatten)]
    pub screen_reader: ReaderOptions,
    #[command(subcommand)]
    pub order: Option<CliCommand>,
}

#[derive(Debug, Subcommand)]
pub enum CliCommand {
    /// starts the screen reader; it is the same as `blindtext` without a subcommand.
    #[command(name = "reader", alias = "lector", about = messages::screen_reader::HELP_READER)]
    Reader(ReaderOptions),
    /// reads and changes the preferences file (f31.005).
    #[command(about = messages::configuration::HELP_CONFIG)]
    Config {
        #[command(subcommand)]
        action_event: ConfigCommand,
    },
    // The tools to see what goes on inside.
    #[command(name = "diagnostics", alias = "diagnostico", about = messages::diagnostics::help::HELP_DIAGNOSTICS)]
    Diagnostic {
        #[command(subcommand)]
        action_event: DiagnosticCommand,
    },
}

/// the real reader's options. the test ones (`--events`, `--json`, `--stop-core-ms`) are only
/// for the diagnostic.
#[derive(Clone, Debug, Args)]
pub struct ReaderOptions {
    // Request a handoff from the existing reader on the session bus.
    #[arg(long, alias = "reemplazar", help = messages::screen_reader::HELP_REPLACE)]
    pub replace: bool,
    #[arg(
        long = "voice", alias = "voz",
        value_name = "VOZ",
        value_parser = parse_voice,
        help = messages::screen_reader::HELP_SPEECH
    )]
    pub voice: Option<ReaderVoice>,
    #[arg(
        long,
        value_name = "RUTA",
        value_parser = parse_path,
        help = messages::screen_reader::HELP_ONNXRUNTIME
    )]
    pub onnxruntime: Option<VoicePath>,
    #[arg(
        long = "voices", alias = "voces",
        value_name = "RUTA",
        value_parser = parse_path,
        help = messages::screen_reader::HELP_VOICES
    )]
    pub voices: Option<VoicePath>,
    #[arg(
        long = "navigation-voice", alias = "voz-navegacion",
        value_name = "RUTA",
        value_parser = parse_path,
        help = messages::screen_reader::HELP_NAVIGATION_VOICE
    )]
    pub navigation_voice: Option<VoicePath>,
    #[arg(
        long = "daniela-package", alias = "paquete-daniela",
        value_name = "RUTA",
        value_parser = parse_path,
        help = messages::screen_reader::HELP_PACKAGE_DANIELA
    )]
    pub package_daniela: Option<VoicePath>,
    #[arg(long = "lock-daniela-weights", alias = "bloquear-pesos-daniela", help = messages::screen_reader::HELP_BLOCK_WEIGHTS_DANIELA)]
    pub block_weights_daniela: bool,
    #[arg(
        long = "daniela-threads", alias = "hilos-daniela",
        value_name = "N",
        default_value_t = 0,
        value_parser = analyzer_threads_daniela(),
        help = messages::screen_reader::HELP_THREADS_DANIELA
    )]
    pub threads_daniela: u8,
    #[arg(
        long = "daniela-pitch", alias = "tono-daniela",
        value_name = "PORCENTAJE",
        value_parser = parse_tone_daniela,
        help = messages::screen_reader::HELP_TONE_DANIELA
    )]
    pub tone_daniela: Option<domain::DanielaPitch>,
    #[arg(
        long = "daniela-speed", alias = "velocidad-daniela",
        value_name = "PORCENTAJE",
        value_parser = parse_speed_daniela,
        help = messages::screen_reader::HELP_SPEED_DANIELA
    )]
    pub speed_daniela: Option<domain::DanielaSpeed>,
    #[arg(
        long = "espeak-daniela-threshold", alias = "umbral-espeak-daniela",
        value_name = "PORCENTAJE",
        value_parser = parse_daniela_threshold,
        help = messages::screen_reader::HELP_THRESHOLD_ESPEAK_DANIELA
    )]
    pub threshold_espeak_daniela: Option<domain::DanielaSpeed>,
    #[arg(
        long = "daniela-duration", alias = "duracion-daniela",
        value_name = "PORCENTAJE",
        value_parser = parse_duration_daniela,
        help = messages::screen_reader::HELP_DURATION_DANIELA
    )]
    pub daniela_duration: Option<domain::DanielaDuration>,
    /// d08: the exact argument has to stay in argv so that Chromium recognizes its reader; clap
    /// validates that it is `orca`, and the reader does nothing different with the value.
    #[allow(dead_code)]
    #[arg(
        long = "compatibility", alias = "compatibilidad",
        value_name = "PROGRAMA",
        value_enum,
        help = messages::screen_reader::HELP_COMPATIBILITY
    )]
    pub compatibility: Option<ReaderCompatibility>,
    #[arg(
        long = "affinity", alias = "afinidad",
        value_name = "MODO",
        value_enum,
        default_value_t,
        help = messages::speak_focus::HELP_SPEAK_FOCUS_AFFINITY
    )]
    pub affinity: CoreAffinity,
    #[arg(
        long = "slice-us", alias = "porcion-us",
        value_name = "MICROSEGUNDOS",
        default_value_t = 100,
        help = messages::speak_focus::HELP_SPEAK_FOCUS_PORTION
    )]
    pub portion_us: u64,
    #[arg(
        long = "latency", alias = "latencia",
        value_name = "CUADROS",
        help = messages::speak_focus::HELP_SPEAK_FOCUS_LATENCY
    )]
    pub latency: Option<u32>,
    #[arg(
        long = "lead", alias = "adelanto",
        value_name = "MUESTRAS",
        help = messages::speak_focus::HELP_SPEAK_FOCUS_LEAD
    )]
    pub lead: Option<usize>,
    #[arg(
        long = "echo", alias = "eco",
        value_name = "MODO",
        value_parser = parse_echo,
        help = messages::speak_focus::HELP_SPEAK_FOCUS_ECHO
    )]
    pub reverberation: Option<EchoMode>,
    #[arg(long = "no-warmup", alias = "sin-precalentado", help = messages::speak_focus::HELP_SPEAK_FOCUS_WITHOUT_PREWARMED)]
    pub without_prewarmed: bool,
    #[arg(
        long = "maximum-pause-ms", alias = "pausa-maxima-ms",
        value_name = "MS",
        value_parser = clap::value_parser!(u64).range(PauseMaximum::MINIMUM_MS..=PauseMaximum::MAXIMUM_MS),
        help = messages::speak_focus::HELP_SPEAK_FOCUS_PAUSE_MAXIMUM
    )]
    pub pause_maximum_ms: Option<u64>,
    #[arg(
        long = "final-pause-ms", alias = "pausa-final-ms",
        value_name = "MS",
        value_parser = clap::value_parser!(u64).range(PauseFinal::MINIMUM_MS..=PauseFinal::MAXIMUM_MS),
        help = messages::speak_focus::HELP_SPEAK_FOCUS_PAUSE_FINAL
    )]
    pub pause_final_ms: Option<u64>,
}

impl ReaderOptions {
    /// the reader's configuration (decision 0062): each preference comes from the command line if
    /// requested there, otherwise from the file, and otherwise has its default value, which
    /// `preferences` already provides when the file does not name it.
    #[must_use]
    pub fn configuration(&self, preferences: &Preferences) -> ReaderConfig {
        ReaderConfig {
            affinity: self.affinity,
            portion_us: self.portion_us,
            latency: self.latency,
            lead: self.lead,
            reverberation: self.reverberation.unwrap_or(preferences.reverberation),
            indentation: preferences.indentation,
            programming_profile: preferences.programming_profile,
            format_to_the_navigate: preferences.format_to_the_navigate,
            adaptive_terminal_output: preferences.adaptive_terminal_output,
            say_all_on_page_load: preferences.say_all_on_page_load,
            capitals: preferences.capitals,
            web_mode: preferences.web_mode,
            key_reader: preferences.key_reader,
            voice: self.voice.unwrap_or(preferences.voice),
            speech_rate: preferences.speech_rate,
            onnxruntime: self.onnxruntime.clone(),
            voices: self.voices.clone(),
            navigation_voice: self.navigation_voice.clone(),
            package_daniela: self.package_daniela.clone(),
            block_weights_daniela: self.block_weights_daniela,
            threads_daniela: self.threads_daniela,
            tone_daniela: self.tone_daniela.unwrap_or_default(),
            speed_daniela: self
                .speed_daniela
                .unwrap_or_else(|| preferences.speech_rate.into()),
            threshold_espeak_daniela: self.threshold_espeak_daniela,
            daniela_duration: self.daniela_duration.unwrap_or_default(),
            daniela_own_pace: self.speed_daniela.is_some() || self.daniela_duration.is_some(),
            daniela_device: preferences.daniela_device,
            output_awake: preferences.output_awake,
            without_prewarmed: self.without_prewarmed,
            pause_maximum_ms: Some(
                self.pause_maximum_ms
                    .unwrap_or(preferences.pause_maximum.ms()),
            ),
            pause_final_ms: self.pause_final_ms.unwrap_or(preferences.pause_final.ms()),
            ..ReaderConfig::default()
        }
    }
}

/// interprets `--echo` with the same names as the preferences file.
fn analyzer_threads_daniela() -> impl clap::builder::TypedValueParser<Value = u8> {
    clap::value_parser!(u8).range(0..=16)
}

fn parse_tone_daniela(argument: &str) -> Result<domain::DanielaPitch, String> {
    let value = argument.parse::<u8>().ok();
    let rule = || range_rule("daniela-pitch", 80, 125);
    value.and_then(domain::DanielaPitch::new).ok_or_else(rule)
}

fn parse_speed_daniela(argument: &str) -> Result<domain::DanielaSpeed, String> {
    parse_daniela_percent("daniela-speed", argument)
}

fn parse_daniela_threshold(argument: &str) -> Result<domain::DanielaSpeed, String> {
    parse_daniela_percent("espeak-daniela-threshold", argument)
}

// Read a percentage of the speed of Daniela, or name the option that has a wrong one.
fn parse_daniela_percent(option: &str, text: &str) -> Result<domain::DanielaSpeed, String> {
    let value = text.parse::<u16>().ok();
    value
        .and_then(domain::DanielaSpeed::new)
        .ok_or_else(|| range_rule(option, 50, 300))
}

fn parse_duration_daniela(argument: &str) -> Result<domain::DanielaDuration, String> {
    let value = argument.parse::<u8>().ok();
    let rule = || range_rule("daniela-duration", 55, 150);
    value
        .and_then(domain::DanielaDuration::new)
        .ok_or_else(rule)
}

// The range of an option of Daniela in the language of the session.
fn range_rule(option: &str, minimum: u64, greatest: u64) -> String {
    messages::configuration::SettingMessages(session_language())
        .range_rule(option, minimum, greatest)
}

// The rule of a preference in the language of the session.
fn rule_of(key: domain::PreferenceKey) -> String {
    crate::config::texts::rule(session_language(), key)
}

fn voice_rule(key: domain::VoiceKey) -> String {
    rule_of(domain::PreferenceKey::Speech(key))
}

/// The echo modes with the names of the English help. The ones of the preferences file work too.
const ECHO_MODES: [(&str, EchoMode); 5] = [
    ("immediate", EchoMode::Immediate),
    ("confirmed", EchoMode::ConfirmedItem),
    ("word", EchoMode::Word),
    ("sentence", EchoMode::Sentence),
    ("none", EchoMode::No),
];

fn parse_echo(argument: &str) -> Result<EchoMode, String> {
    let named = ECHO_MODES.iter().find(|(name, _)| *name == argument);
    named
        .map(|(_, mode)| *mode)
        .or_else(|| infrastructure_config::echo_per_name(argument))
        .ok_or_else(|| echo_rule(session_language()))
}

// What `--echo` accepts, with the same names as the help of that language.
fn echo_rule(language: SessionLanguage) -> String {
    let key = domain::PreferenceKey::Echo;
    match language {
        SessionLanguage::Spanish => crate::config::texts::rule(language, key),
        SessionLanguage::English => messages::configuration::SettingMessages(language)
            .names_rule("echo", &ECHO_MODES.map(|(name, _)| name)),
    }
}

/// Reads `--capitals` with the names of the preferences file.
fn parse_capitals(argument: &str) -> Result<domain::StyleUppercase, String> {
    infrastructure_config::capitals_per_name(argument)
        .ok_or_else(|| rule_of(domain::PreferenceKey::Capitals))
}

/// Reads `--daniela-device` with the names of the preferences file.
fn parse_daniela_device(text: &str) -> Result<domain::InferenceDevice, String> {
    infrastructure_config::device_by_name(text)
        .ok_or_else(|| voice_rule(domain::VoiceKey::DanielaDevice))
}

/// interprets `--voice` with the same names as the preferences file.
fn parse_voice(argument: &str) -> Result<ReaderVoice, String> {
    if argument == "mixed" {
        return Ok(ReaderVoice::Mixed);
    }
    infrastructure_config::speech_per_name(argument)
        .ok_or_else(|| voice_rule(domain::VoiceKey::Engine))
}

/// validates a path of the voice options with the `domain` rule.
fn parse_path(argument: &str) -> Result<VoicePath, String> {
    VoicePath::new(argument)
        .map_err(|_| messages::screen_reader::path_rule(session_language()).to_owned())
}

#[cfg(test)]
mod test_suite {
    // The error names the same values that the help does, and each one of them works.
    #[test]
    fn the_error_of_the_echo_names_what_it_accepts() {
        for (language, names) in [
            (
                SessionLanguage::English,
                ["immediate", "confirmed", "word", "sentence", "none"],
            ),
            (
                SessionLanguage::Spanish,
                ["inmediato", "confirmado", "palabra", "oracion", "no"],
            ),
        ] {
            let rule = echo_rule(language);
            for name in names {
                let mut words = rule.split(|letter: char| !letter.is_alphabetic());
                assert!(words.any(|word| word == name), "{rule}");
                assert!(parse_echo(name).is_ok(), "{name}");
            }
        }
        assert!(parse_echo("words").is_err());
    }

    use domain::{PAUSE_MAXIMUM_PER_OMISSION_MS, PreferenceValue, ReaderKey};

    use super::*;

    fn read_from(call_arguments: &[&str]) -> Result<CommandLine, clap::Error> {
        CommandLine::try_parse_from(call_arguments)
    }

    #[test]
    fn english_and_legacy_cli_names_parse_to_the_same_arguments() {
        for (english, legacy) in [
            (
                [
                    "blindtext",
                    "reader",
                    "--affinity",
                    "core",
                    "--maximum-pause-ms",
                    "80",
                ],
                [
                    "blindtext",
                    "lector",
                    "--afinidad",
                    "nucleo",
                    "--pausa-maxima-ms",
                    "80",
                ],
            ),
            (
                ["blindtext", "diagnostics", "tree", "--live", "--depth", "9"],
                [
                    "blindtext",
                    "diagnostico",
                    "arbol",
                    "--vivo",
                    "--profundidad",
                    "9",
                ],
            ),
        ] {
            assert_eq!(
                format!("{:?}", read_from(&english).unwrap()),
                format!("{:?}", read_from(&legacy).unwrap())
            );
        }
        assert!(read_from(&["blindtext", "config", "show"]).is_ok());
        assert!(read_from(&["blindtext", "config", "ver"]).is_ok());
    }

    #[test]
    fn events_accepts_json_and_seconds() {
        let parameters = read_from(&[
            "blindtext",
            "diagnostico",
            "eventos",
            "--json",
            "--segundos",
            "15",
        ])
        .unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::Events(options),
        }) = parameters.order
        else {
            panic!("se esperaba diagnostico eventos");
        };
        assert!(options.json);
        assert_eq!(options.seconds, Some(15));
    }

    #[test]
    fn defaults_to_text_without_limit() {
        let parameters = read_from(&["blindtext", "diagnostico", "eventos"]).unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::Events(options),
        }) = parameters.order
        else {
            panic!("se esperaba diagnostico eventos");
        };
        assert!(!options.json);
        assert_eq!(options.seconds, None);
    }

    #[test]
    fn rejects_seconds_with_text_or_negative_value() {
        assert!(
            read_from(&["blindtext", "diagnostico", "eventos", "--segundos", "mucho"]).is_err()
        );
        assert!(read_from(&["blindtext", "diagnostico", "eventos", "--segundos", "-3"]).is_err());
    }

    #[test]
    fn reregistration_is_optional_and_numeric() {
        let parameters =
            read_from(&["blindtext", "diagnostico", "eventos", "--reregistrar", "8"]).unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::Events(options),
        }) = parameters.order
        else {
            panic!("se esperaba diagnostico eventos");
        };
        assert_eq!(options.reregister, Some(8));
        assert!(read_from(&["blindtext", "diagnostico", "eventos", "--reregistrar", "x"]).is_err());
    }

    // A measurement needs at least one trip, and no more than what fits in memory.
    #[test]
    fn round_trips_have_a_minimum_and_a_maximum() {
        for (trips, is_accepted) in [
            ("0", false),
            ("1", true),
            ("1000000", true),
            ("1000001", false),
            ("18446744073709551615", false),
        ] {
            let command = ["blindtext", "diagnostics", "tree", "--round-trips", trips];
            assert_eq!(read_from(&command).is_ok(), is_accepted, "{trips}");
        }
    }

    // An option of the reader before its subcommand would be forgotten.
    #[test]
    fn options_on_both_sides_of_a_subcommand_are_refused() {
        for option in [&["--echo", "none"][..], &["--replace"]] {
            let alone = [&["blindtext"], option].concat();
            assert!(read_from(&alone).is_ok());
            assert!(read_from(&[&["blindtext", "reader"], option].concat()).is_ok());
            for subcommand in [&["reader"][..], &["config", "list"]] {
                let error = read_from(&[&alone, subcommand].concat()).unwrap_err();
                assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
            }
        }
    }

    // The message names the option that has the wrong value.
    #[test]
    fn a_wrong_percentage_names_its_option() {
        let options = ["--daniela-speed", "--espeak-daniela-threshold"];
        for command in [
            &["blindtext"][..],
            &["blindtext", "diagnostics", "speak-focus"],
        ] {
            for (wrong, right) in [(0, 1), (1, 0)] {
                let arguments = [options[wrong], "301", options[right], "100"];
                let error = read_from(&[command, &arguments].concat()).unwrap_err();
                let error = error.to_string();
                let rule = error.rsplit_once("301").unwrap().1;
                assert!(rule.contains(&options[wrong][2..]), "{error}");
            }
        }
    }

    #[test]
    fn tree_command_uses_defaults_and_accepts_overrides() {
        let parameters = read_from(&["blindtext", "diagnostico", "arbol"]).unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::Tree(options),
        }) = parameters.order
        else {
            panic!("se esperaba diagnostico arbol");
        };
        assert_eq!((options.seconds, options.greatest), (5, 100));
        assert!(
            !options.navigation_target && !options.without_direct && options.round_trips.is_none()
        );
        assert_eq!((options.simular_focus, options.batch_unknowns), (0, 0));
        let parameters = read_from(&[
            "blindtext",
            "diagnostico",
            "arbol",
            "--foco",
            "--viajes",
            "50",
            "--sin-directa",
            "--tope-objetos",
            "64",
            "--maximo",
            "0",
        ])
        .unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::Tree(options),
        }) = parameters.order
        else {
            panic!("se esperaba diagnostico arbol");
        };
        assert!(options.navigation_target && options.without_direct);
        assert_eq!(options.round_trips, Some(50));
        assert_eq!((options.limit_objects, options.greatest), (64, 0));
        assert!(read_from(&["blindtext", "diagnostico", "arbol", "--maximo", "-1"]).is_err());
    }

    #[test]
    fn live_mode_sets_and_enforces_bounds() {
        let parameters = read_from(&["blindtext", "diagnostico", "arbol"]).unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::Tree(options),
        }) = parameters.order
        else {
            panic!("se esperaba diagnostico arbol");
        };
        assert!(!options.live);
        assert_eq!((options.depth, options.limit_nodes), (6, 500));
        let parameters = read_from(&[
            "blindtext",
            "diagnostico",
            "arbol",
            "--vivo",
            "--profundidad",
            "3",
            "--tope-nodos",
            "40",
        ])
        .unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::Tree(options),
        }) = parameters.order
        else {
            panic!("se esperaba diagnostico arbol");
        };
        assert!(options.live);
        assert_eq!((options.depth, options.limit_nodes), (3, 40));
        // without --live the limits make no sense
        assert!(read_from(&["blindtext", "diagnostico", "arbol", "--profundidad", "3"]).is_err());
    }

    #[test]
    fn focus_command_uses_defaults_and_accepts_overrides() {
        let parameters = read_from(&["blindtext", "diagnostico", "foco"]).unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::Focus(options),
        }) = parameters.order
        else {
            panic!("se esperaba diagnostico foco");
        };
        assert!(!options.json);
        assert_eq!(options.seconds, 2);
        let parameters = read_from(&[
            "blindtext",
            "diagnostico",
            "foco",
            "--json",
            "--segundos",
            "7",
        ])
        .unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::Focus(options),
        }) = parameters.order
        else {
            panic!("se esperaba diagnostico foco");
        };
        assert!(options.json);
        assert_eq!(options.seconds, 7);
        assert!(read_from(&["blindtext", "diagnostico", "foco", "--segundos", "-1"]).is_err());
    }

    #[test]
    fn speak_focus_uses_default_values() {
        let parameters = read_from(&["blindtext", "diagnostico", "hablar-foco"]).unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::SpeakFocus(options),
        }) = parameters.order
        else {
            panic!("se esperaba diagnostico hablar-foco");
        };
        assert_eq!(options.events, None);
        assert!(!options.json);
        assert_eq!(options.lead, None);
        assert_eq!((options.latency, options.latency_base), (None, None));
        assert!(!options.without_trim);
        assert_eq!(options.chunk_espeak_ms, 60);
        assert!(!options.without_trim_final);
        assert_eq!(options.pause_final_ms, 0);
        assert_eq!(options.pause_maximum_ms, None);
        assert_eq!(
            options.configuration().pause_maximum_ms,
            Some(PAUSE_MAXIMUM_PER_OMISSION_MS)
        );
    }

    #[test]
    fn speak_focus_accepts_its_options() {
        let parameters = read_from(&[
            "blindtext",
            "diagnostico",
            "hablar-foco",
            "--eventos",
            "20",
            "--json",
            "--adelanto",
            "300",
            "--latencia",
            "256",
            "--latencia-base",
            "48000",
            "--sin-recorte",
            "--trozo-espeak-ms",
            "20",
            "--sin-recorte-final",
            "--pausa-final-ms",
            "80",
            "--pausa-maxima-ms",
            "80",
        ])
        .unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::SpeakFocus(options),
        }) = parameters.order
        else {
            panic!("se esperaba diagnostico hablar-foco");
        };
        assert_eq!(options.events, Some(20));
        assert!(options.json);
        assert_eq!(options.lead, Some(300));
        assert_eq!(
            (options.latency, options.latency_base),
            (Some(256), Some(48_000))
        );
        assert!(options.without_trim);
        assert_eq!(options.chunk_espeak_ms, 20);
        assert!(options.without_trim_final);
        assert_eq!(options.pause_final_ms, 80);
        assert_eq!(options.pause_maximum_ms, Some(80));
    }

    #[test]
    fn speak_focus_rejects_out_of_range_values() {
        assert!(
            read_from(&["blindtext", "diagnostico", "hablar-foco", "--eventos", "-1"]).is_err()
        );
        assert!(
            read_from(&[
                "blindtext",
                "diagnostico",
                "hablar-foco",
                "--pausa-final-ms",
                "2001"
            ])
            .is_err()
        );
        for maximum_limit in ["9", "2001"] {
            assert!(
                read_from(&[
                    "blindtext",
                    "diagnostico",
                    "hablar-foco",
                    "--pausa-maxima-ms",
                    maximum_limit
                ])
                .is_err()
            );
        }
        for audio_chunk in ["9", "61"] {
            assert!(
                read_from(&[
                    "blindtext",
                    "diagnostico",
                    "hablar-foco",
                    "--trozo-espejo-ms",
                    audio_chunk
                ])
                .is_err()
                    && read_from(&[
                        "blindtext",
                        "diagnostico",
                        "hablar-foco",
                        "--trozo-espeak-ms",
                        audio_chunk
                    ])
                    .is_err()
            );
        }
    }

    /// the `speak-focus` options read from the given line.
    fn options_speak_focus(call_arguments: &[&str]) -> SpeakFocusOptions {
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::SpeakFocus(options),
        }) = read_from(call_arguments).unwrap().order
        else {
            panic!("se esperaba diagnostico hablar-foco");
        };
        options
    }

    #[test]
    fn speak_focus_pins_core_with_chunking_and_no_default_rotation() {
        let options = options_speak_focus(&["blindtext", "diagnostico", "hablar-foco"]);
        assert_eq!(options.cpu_core, None);
        assert_eq!(options.affinity, CoreAffinity::Core);
        assert_eq!(options.portion_us, 100);
        assert_eq!((options.rotation_us, options.window_rotation_ms), (0, 50));
    }

    // Zero focuses would end before the first one, with a summary of nothing.
    #[test]
    fn speak_focus_measures_one_focus_at_least() {
        for option in ["--events", "--eventos"] {
            for (events, is_accepted) in [("0", false), ("1", true)] {
                let command = ["blindtext", "diagnostics", "speak-focus", option, events];
                assert_eq!(
                    read_from(&command).is_ok(),
                    is_accepted,
                    "{option} {events}"
                );
            }
        }
        let options = options_speak_focus(&["blindtext", "diagnostics", "speak-focus"]);
        assert_eq!(options.events, None);
        assert_eq!(options.configuration().voice, ReaderVoice::Espeak);
    }

    // A time that no clock can tell is refused, and zero is a question of now.
    #[test]
    fn a_watch_has_a_possible_time() {
        for (command, seconds, is_accepted) in [
            ("focus", "0", true),
            ("focus", "86400", true),
            ("focus", "86401", false),
            ("focus", "18446744073709551615", false),
            ("tree", "18446744073709551615", false),
        ] {
            let command = ["blindtext", "diagnostics", command, "--seconds", seconds];
            assert_eq!(read_from(&command).is_ok(), is_accepted, "{command:?}");
        }
    }

    #[test]
    fn speak_focus_validates_and_sends_daniela_threads() {
        let base = ["blindtext", "diagnostico", "hablar-foco"];
        assert_eq!(
            options_speak_focus(&base).configuration().threads_daniela,
            0
        );
        for argument in ["0", "1", "16"] {
            let call_arguments = [base[0], base[1], base[2], "--hilos-daniela", argument];
            let options = options_speak_focus(&call_arguments);
            assert_eq!(
                options.configuration().threads_daniela,
                argument.parse::<u8>().unwrap()
            );
        }
        for argument in ["17", "-1", "abc"] {
            assert!(read_from(&[base[0], base[1], base[2], "--hilos-daniela", argument]).is_err());
        }
    }

    #[test]
    fn speak_focus_accepts_affinity_quota_and_rotation() {
        let options = options_speak_focus(&[
            "blindtext",
            "diagnostico",
            "hablar-foco",
            "--cpu-nucleo",
            "3",
            "--afinidad",
            "con-voz",
            "--porcion-us",
            "0",
            "--giro-us",
            "200",
            "--ventana-giro-ms",
            "20",
        ]);
        assert_eq!(options.cpu_core, Some(3));
        assert_eq!(options.affinity, CoreAffinity::WithSpeech);
        assert_eq!(options.portion_us, 0);
        assert_eq!((options.rotation_us, options.window_rotation_ms), (200, 20));
        let another_item = [
            "blindtext",
            "diagnostico",
            "hablar-foco",
            "--afinidad",
            "otra",
        ];
        assert!(read_from(&another_item).is_err());
    }

    #[test]
    fn reader_starts_with_defaults_when_no_subcommand_is_given() {
        let parameters = read_from(&["blindtext"]).unwrap();
        assert!(parameters.order.is_none());
        assert_eq!(parameters.screen_reader.compatibility, None);
        let configuration = parameters
            .screen_reader
            .configuration(&Preferences::default());
        assert_eq!(configuration.affinity, CoreAffinity::Core);
        assert_eq!(configuration.portion_us, 100);
        assert_eq!(configuration.reverberation, EchoMode::ConfirmedItem);
        assert!(!configuration.without_prewarmed);
        assert_eq!((configuration.latency, configuration.lead), (None, None));
    }

    #[test]
    fn reader_alias_accepts_same_options() {
        let parameters = read_from(&[
            "blindtext",
            "lector",
            "--afinidad",
            "no",
            "--porcion-us",
            "0",
            "--latencia",
            "256",
            "--adelanto",
            "300",
            "--eco",
            "inmediato",
            "--sin-precalentado",
        ])
        .unwrap();
        let Some(CliCommand::Reader(options)) = parameters.order else {
            panic!("se esperaba lector");
        };
        let configuration = options.configuration(&Preferences::default());
        assert_eq!(configuration.affinity, CoreAffinity::No);
        assert_eq!(configuration.portion_us, 0);
        assert_eq!(
            (configuration.latency, configuration.lead),
            (Some(256), Some(300))
        );
        assert_eq!(configuration.reverberation, EchoMode::Immediate);
        assert!(configuration.without_prewarmed);
    }

    /// the three preferences of the file with values different from the defaults.
    fn preferences_of_file() -> Preferences {
        let mut preferences = Preferences::default();
        preferences.put(PreferenceValue::PauseMaximum(
            PauseMaximum::new(120).unwrap(),
        ));
        preferences.put(PreferenceValue::PauseFinal(PauseFinal::new(30).unwrap()));
        preferences.put(PreferenceValue::Echo(EchoMode::No));
        preferences
    }

    #[test]
    fn command_line_overrides_file_which_overrides_default() {
        let file_item = preferences_of_file();
        let without_options = read_from(&["blindtext"]).unwrap().screen_reader;
        let c = without_options.configuration(&file_item);
        assert_eq!(
            (c.pause_maximum_ms, c.pause_final_ms, c.reverberation),
            (Some(120), 30, EchoMode::No)
        );
        let c = without_options.configuration(&Preferences::default());
        assert_eq!(
            (c.pause_maximum_ms, c.pause_final_ms, c.reverberation),
            (Some(60), 0, EchoMode::ConfirmedItem)
        );
        let with_options = read_from(&[
            "blindtext",
            "lector",
            "--pausa-maxima-ms",
            "80",
            "--pausa-final-ms",
            "0",
            "--eco",
            "inmediato",
        ])
        .unwrap();
        let Some(CliCommand::Reader(options)) = with_options.order else {
            panic!("se esperaba lector");
        };
        let c = options.configuration(&file_item);
        assert_eq!(
            (c.pause_maximum_ms, c.pause_final_ms, c.reverberation),
            (Some(80), 0, EchoMode::Immediate)
        );
    }

    #[test]
    fn speech_uses_file_unless_line_requests_it() {
        let mut file_item = Preferences::default();
        file_item.put(PreferenceValue::Speech(domain::VoiceValue::Engine(
            ReaderVoice::Daniela,
        )));
        let without_options = read_from(&["blindtext"]).unwrap().screen_reader;
        assert_eq!(
            without_options.configuration(&file_item).voice,
            ReaderVoice::Daniela
        );
        assert_eq!(
            without_options.configuration(&Preferences::default()).voice,
            ReaderVoice::Espeak
        );
        let with_options = read_from(&["blindtext", "lector", "--voz", "espeak"]).unwrap();
        let Some(CliCommand::Reader(options)) = with_options.order else {
            panic!("se esperaba lector");
        };
        assert_eq!(options.configuration(&file_item).voice, ReaderVoice::Espeak);
    }

    #[test]
    fn daniela_accepts_its_paths_and_threads() {
        let parameters = read_from(&[
            "blindtext",
            "lector",
            "--voz",
            "daniela",
            "--onnxruntime",
            "/opt/onnx/libonnxruntime.so",
            "--voces",
            "/opt/voces/es_AR-daniela-high",
            "--navigation-voice",
            "/opt/voces/es_MX-ald-medium",
            "--hilos-daniela",
            "1",
        ])
        .unwrap();
        let Some(CliCommand::Reader(options)) = parameters.order else {
            panic!("se esperaba lector");
        };
        let c = options.configuration(&Preferences::default());
        assert_eq!(c.voice, ReaderVoice::Daniela);
        assert_eq!(
            c.onnxruntime.as_ref().map(VoicePath::as_text),
            Some("/opt/onnx/libonnxruntime.so")
        );
        assert_eq!(
            c.voices.as_ref().map(VoicePath::as_text),
            Some("/opt/voces/es_AR-daniela-high")
        );
        assert_eq!(
            c.navigation_voice.as_ref().map(VoicePath::as_text),
            Some("/opt/voces/es_MX-ald-medium")
        );
        assert_eq!(c.threads_daniela, 1);
        // unless requested, the paths are left to the assembly (the package's ones)
        let sin = read_from(&["blindtext"]).unwrap().screen_reader;
        let c = sin.configuration(&Preferences::default());
        assert!(c.onnxruntime.is_none() && c.voices.is_none());
        assert_eq!(c.threads_daniela, 0);
    }

    #[test]
    fn daniela_tone_limits_work_in_reader_and_diagnostics() {
        let parameters = read_from(&["blindtext", "lector", "--tono-daniela", "80"]).unwrap();
        let Some(CliCommand::Reader(options)) = parameters.order else {
            panic!("se esperaba lector");
        };
        let configuration = options.configuration(&Preferences::default());
        assert_eq!(configuration.tone_daniela.percentage(), 80);
        let parameters = read_from(&[
            "blindtext",
            "diagnostico",
            "hablar-foco",
            "--tono-daniela",
            "125",
        ])
        .unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::SpeakFocus(options),
        }) = parameters.order
        else {
            panic!("se esperaba hablar-foco");
        };
        assert_eq!(options.configuration().tone_daniela.percentage(), 125);
        let screen_reader = read_from(&["blindtext"]).unwrap().screen_reader;
        let configured_default = screen_reader.configuration(&Preferences::default());
        assert_eq!(configured_default.tone_daniela.percentage(), 100);
        for invalid_value in ["79", "126", "x"] {
            assert!(read_from(&["blindtext", "lector", "--tono-daniela", invalid_value]).is_err());
        }
    }

    // The speed of the file reaches every voice, and Daniela's own option still wins.
    #[test]
    fn the_speed_of_the_file_reaches_every_voice() {
        let rate = domain::SpeechRate::new(375).unwrap();
        let mut preferences = Preferences::default();
        preferences.put(PreferenceValue::Speech(domain::VoiceValue::Rate(rate)));
        let options = read_from(&["blindtext"]).unwrap().screen_reader;
        let config = options.configuration(&preferences);
        assert_eq!(config.speech_rate, rate);
        assert_eq!(config.speed_daniela.percentage(), 214);
        let options = read_from(&["blindtext", "--daniela-speed", "120"]).unwrap();
        let config = options.screen_reader.configuration(&preferences);
        assert_eq!(config.speed_daniela.percentage(), 120);
    }

    #[test]
    fn daniela_speed_and_duration_validate_both_commands() {
        let parameters = read_from(&[
            "blindtext",
            "lector",
            "--velocidad-daniela",
            "50",
            "--duracion-daniela",
            "55",
        ])
        .unwrap();
        let Some(CliCommand::Reader(options)) = parameters.order else {
            panic!("se esperaba lector");
        };
        let config = options.configuration(&Preferences::default());
        assert_eq!(config.speed_daniela.percentage(), 50);
        assert_eq!(config.daniela_duration.percentage(), 55);
        let parameters = read_from(&[
            "blindtext",
            "diagnostico",
            "hablar-foco",
            "--velocidad-daniela",
            "300",
            "--duracion-daniela",
            "150",
        ])
        .unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::SpeakFocus(options),
        }) = parameters.order
        else {
            panic!("se esperaba hablar-foco");
        };
        let config = options.configuration();
        assert_eq!(config.speed_daniela.percentage(), 300);
        assert_eq!(config.daniela_duration.percentage(), 150);
    }

    #[test]
    fn espeak_threshold_validates_and_transmits_both_commands() {
        for argument in ["50", "300"] {
            let screen_reader =
                read_from(&["blindtext", "lector", "--umbral-espeak-daniela", argument]).unwrap();
            let Some(CliCommand::Reader(options)) = screen_reader.order else {
                panic!("se esperaba lector");
            };
            assert_eq!(
                options
                    .configuration(&Preferences::default())
                    .threshold_espeak_daniela
                    .unwrap()
                    .percentage()
                    .to_string(),
                argument
            );
            let diagnostics = read_from(&[
                "blindtext",
                "diagnostico",
                "hablar-foco",
                "--umbral-espeak-daniela",
                argument,
            ])
            .unwrap();
            let Some(CliCommand::Diagnostic {
                action_event: DiagnosticCommand::SpeakFocus(options),
            }) = diagnostics.order
            else {
                panic!("se esperaba hablar-foco");
            };
            assert_eq!(
                options
                    .configuration()
                    .threshold_espeak_daniela
                    .unwrap()
                    .percentage()
                    .to_string(),
                argument
            );
        }
    }

    #[test]
    fn espeak_threshold_rejects_invalid_values_and_is_optional() {
        assert!(
            read_from(&["blindtext"])
                .unwrap()
                .screen_reader
                .configuration(&Preferences::default())
                .threshold_espeak_daniela
                .is_none()
        );
        for argument in ["49", "301", "x"] {
            assert!(
                read_from(&["blindtext", "lector", "--umbral-espeak-daniela", argument]).is_err()
            );
            assert!(
                read_from(&[
                    "blindtext",
                    "diagnostico",
                    "hablar-foco",
                    "--umbral-espeak-daniela",
                    argument
                ])
                .is_err()
            );
        }
    }

    #[test]
    fn daniela_speed_and_duration_have_bounds_and_neutral_values() {
        let config = read_from(&["blindtext"])
            .unwrap()
            .screen_reader
            .configuration(&Preferences::default());
        assert_eq!(config.speed_daniela.percentage(), 100);
        assert_eq!(config.daniela_duration.percentage(), 100);
        for (selection_option, input_values) in [
            ("--velocidad-daniela", ["49", "301", "x"]),
            ("--duracion-daniela", ["54", "151", "x"]),
        ] {
            for argument in input_values {
                assert!(read_from(&["blindtext", "lector", selection_option, argument]).is_err());
                assert!(
                    read_from(&[
                        "blindtext",
                        "diagnostico",
                        "hablar-foco",
                        selection_option,
                        argument
                    ])
                    .is_err()
                );
            }
        }
    }

    #[test]
    fn weight_lock_is_optional_in_reader_and_diagnostics() {
        let parameters = read_from(&["blindtext", "lector", "--bloquear-pesos-daniela"]).unwrap();
        let Some(CliCommand::Reader(options)) = parameters.order else {
            panic!("se esperaba lector");
        };
        assert!(
            options
                .configuration(&Preferences::default())
                .block_weights_daniela
        );
        let parameters = read_from(&[
            "blindtext",
            "diagnostico",
            "hablar-foco",
            "--bloquear-pesos-daniela",
        ])
        .unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::SpeakFocus(options),
        }) = parameters.order
        else {
            panic!("se esperaba hablar-foco");
        };
        assert!(options.configuration().block_weights_daniela);
        assert!(
            !read_from(&["blindtext"])
                .unwrap()
                .screen_reader
                .configuration(&Preferences::default())
                .block_weights_daniela
        );
        let parameters = read_from(&["blindtext", "diagnostico", "hablar-foco"]).unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::SpeakFocus(options),
        }) = parameters.order
        else {
            panic!("se esperaba hablar-foco");
        };
        assert!(!options.configuration().block_weights_daniela);
    }

    #[test]
    fn daniela_package_reaches_both_configurations() {
        let screen_reader =
            read_from(&["blindtext", "lector", "--paquete-daniela", "/opt/daniela"]).unwrap();
        let Some(CliCommand::Reader(options)) = screen_reader.order else {
            panic!("se esperaba lector");
        };
        assert_eq!(
            options
                .configuration(&Preferences::default())
                .package_daniela
                .as_ref()
                .map(VoicePath::as_text),
            Some("/opt/daniela")
        );
        let diagnostics = options_speak_focus(&[
            "blindtext",
            "diagnostico",
            "hablar-foco",
            "--paquete-daniela",
            "/opt/daniela",
        ]);
        assert_eq!(
            diagnostics
                .configuration()
                .package_daniela
                .as_ref()
                .map(VoicePath::as_text),
            Some("/opt/daniela")
        );
        assert!(
            read_from(&["blindtext"])
                .unwrap()
                .screen_reader
                .configuration(&Preferences::default())
                .package_daniela
                .is_none()
        );
        assert!(
            options_speak_focus(&["blindtext", "diagnostico", "hablar-foco"])
                .configuration()
                .package_daniela
                .is_none()
        );
    }

    #[test]
    fn daniela_package_rejects_invalid_paths() {
        assert!(read_from(&["blindtext", "lector", "--paquete-daniela", "relativa"]).is_err());
        assert!(
            read_from(&[
                "blindtext",
                "diagnostico",
                "hablar-foco",
                "--paquete-daniela",
                ""
            ])
            .is_err()
        );
    }

    #[test]
    fn speech_and_paths_reject_unsupported_values() {
        assert!(read_from(&["blindtext", "lector", "--voz", " rapida"]).is_err());
        assert!(read_from(&["blindtext", "lector", "--onnxruntime", "relativa.so"]).is_err());
        assert!(read_from(&["blindtext", "lector", "--voces", ""]).is_err());
        assert!(read_from(&["blindtext", "lector", "--hilos-daniela", "17"]).is_err());
    }

    #[test]
    fn reader_key_comes_only_from_file() {
        let without_options = read_from(&["blindtext"]).unwrap().screen_reader;
        assert_eq!(
            without_options
                .configuration(&Preferences::default())
                .key_reader,
            ReaderKey::Insert
        );
        let mut preferences = Preferences::default();
        preferences.put(PreferenceValue::ReaderKey(ReaderKey::LockUppercase));
        assert_eq!(
            without_options.configuration(&preferences).key_reader,
            ReaderKey::LockUppercase
        );
    }

    #[test]
    fn diagnostic_does_not_load_file_preferences() {
        let parameters = read_from(&["blindtext", "diagnostico", "hablar-foco"]).unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::SpeakFocus(options),
        }) = parameters.order
        else {
            panic!("se esperaba diagnostico hablar-foco");
        };
        let c = options.configuration();
        assert_eq!(
            (c.pause_maximum_ms, c.pause_final_ms, c.reverberation),
            (Some(60), 0, EchoMode::ConfirmedItem)
        );
    }

    #[test]
    fn preference_options_validate_ranges_and_names() {
        assert!(read_from(&["blindtext", "--pausa-maxima-ms", "9"]).is_err());
        assert!(read_from(&["blindtext", "--pausa-maxima-ms", "2001"]).is_err());
        assert!(read_from(&["blindtext", "--pausa-final-ms", "2001"]).is_err());
        assert!(read_from(&["blindtext", "--eco", "rapido"]).is_err());
        assert!(read_from(&["blindtext", "--eco", "no"]).is_ok());
    }

    #[test]
    fn config_supports_get_set_and_list() {
        let action_event = |call_arguments: &[&str]| match read_from(call_arguments).unwrap().order
        {
            Some(CliCommand::Config { action_event }) => action_event,
            _ => panic!("se esperaba config"),
        };
        assert!(matches!(
            action_event(&["blindtext", "config", "ver"]),
            ConfigCommand::See
        ));
        assert!(matches!(
            action_event(&["blindtext", "config", "lista"]),
            ConfigCommand::List
        ));
        let ConfigCommand::Put(put) = action_event(&["blindtext", "config", "poner", "eco", "no"])
        else {
            panic!("se esperaba poner");
        };
        assert_eq!(
            (put.keycode.as_str(), put.input_value.as_str()),
            ("eco", "no")
        );
        assert!(read_from(&["blindtext", "config", "poner", "eco"]).is_err());
        assert!(read_from(&["blindtext", "config"]).is_err());
    }

    #[test]
    fn compatibility_accepts_orca_and_rejects_other_values() {
        let parameters = read_from(&["blindtext", "--compatibilidad", "orca"]).unwrap();
        assert_eq!(
            parameters.screen_reader.compatibility,
            Some(ReaderCompatibility::Orca)
        );
        assert!(
            read_from(&["blindtext", "lector", "--compatibilidad", "orca"])
                .unwrap()
                .order
                .is_some()
        );
        assert!(read_from(&["blindtext", "--compatibilidad", "chrome"]).is_err());
        assert!(read_from(&["blindtext", "lector", "--compatibilidad", "otra"]).is_err());
    }

    #[test]
    fn test_options_are_diagnostic_only() {
        assert!(read_from(&["blindtext", "--eventos", "5"]).is_err());
        assert!(read_from(&["blindtext", "--json"]).is_err());
        assert!(read_from(&["blindtext", "lector", "--detener-nucleo-ms", "10"]).is_err());
        assert!(read_from(&["blindtext", "diagnostico", "hablar-foco", "--eventos", "5"]).is_ok());
    }

    #[test]
    fn rejects_unknown_action() {
        assert!(read_from(&["blindtext", "diagnostico", "arbolitos"]).is_err());
    }

    #[test]
    fn default_settings_only_read() {
        let parameters = read_from(&["blindtext", "diagnostico", "ajustes"]).unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::UserSettings(options),
        }) = parameters.order
        else {
            panic!("se esperaba diagnostico ajustes");
        };
        assert!(!options.toolkit && !options.screen_reader && !options.preserve_state);
    }

    #[test]
    fn still_requires_reader_when_orca_is_present() {
        assert!(read_from(&["blindtext", "diagnostico", "ajustes", "--aun-con-orca"]).is_err());
        assert!(
            read_from(&[
                "blindtext",
                "diagnostico",
                "ajustes",
                "--lector",
                "--aun-con-orca"
            ])
            .is_ok()
        );
    }

    #[test]
    fn preserving_settings_requires_toolkit_activation() {
        assert!(
            read_from(&["blindtext", "diagnostico", "eventos", "--conservar-ajustes"]).is_err()
        );
        assert!(
            read_from(&[
                "blindtext",
                "diagnostico",
                "eventos",
                "--activar-toolkit",
                "--conservar-ajustes"
            ])
            .is_ok()
        );
    }

    #[test]
    fn latency_accepts_file_and_json() {
        let parameters = read_from(&["blindtext", "diagnostico", "latencia"]).unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::Latency(options),
        }) = parameters.order
        else {
            panic!("se esperaba diagnostico latencia");
        };
        assert!(options.file_item.is_none());
        assert!(!options.json);
        let parameters = read_from(&[
            "blindtext",
            "diagnostico",
            "latencia",
            "marcas.txt",
            "--json",
        ])
        .unwrap();
        let Some(CliCommand::Diagnostic {
            action_event: DiagnosticCommand::Latency(options),
        }) = parameters.order
        else {
            panic!("se esperaba diagnostico latencia");
        };
        assert_eq!(
            options.file_item.as_deref(),
            Some(std::path::Path::new("marcas.txt"))
        );
        assert!(options.json);
    }
}
