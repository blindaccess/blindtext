//! Selects command help from the session language.

use clap::{Arg, Command, CommandFactory, FromArgMatches};
use messages::{
    cli_help,
    language::{SessionLanguage, of_values},
};

use super::CommandLine;

mod diagnostics;

/// The language that the environment of the session asks for.
pub(crate) fn session_language() -> SessionLanguage {
    let [all, messages, lang] =
        ["LC_ALL", "LC_MESSAGES", "LANG"].map(|name| std::env::var(name).ok());
    of_values(all.as_deref(), messages.as_deref(), lang.as_deref())
}

pub(crate) fn parse_localized(language: SessionLanguage) -> CommandLine {
    let mut command = command_in(language);
    let mut matches = command.get_matches_mut();
    CommandLine::from_arg_matches_mut(&mut matches)
        .unwrap_or_else(|error| error.format(&mut command).exit())
}

fn command_in(language: SessionLanguage) -> Command {
    let command = CommandLine::command();
    match language {
        SessionLanguage::Spanish => command,
        SessionLanguage::English => {
            let command = apply_options(command.about(cli_help::ABOUT), READER_OPTIONS);
            command
                .mut_subcommand("reader", |reader| {
                    apply_options(reader.about(cli_help::READER), READER_OPTIONS)
                })
                .mut_subcommand("config", config_in_english)
                .mut_subcommand("diagnostics", diagnostics::english)
        }
    }
}

// Use canonical flags as keys so Rust field renames preserve the help.
type OptionsHelp = &'static [(&'static str, &'static str, Option<&'static str>)];

const READER_OPTIONS: OptionsHelp = &[
    ("replace", cli_help::REPLACE, None),
    ("voice", cli_help::VOICE, Some("VOICE")),
    ("onnxruntime", cli_help::ONNX_RUNTIME, Some("PATH")),
    ("voices", cli_help::VOICES, Some("PATH")),
    ("navigation-voice", cli_help::NAVIGATION_VOICE, Some("PATH")),
    ("daniela-package", cli_help::DANIELA_PACKAGE, Some("PATH")),
    ("lock-daniela-weights", cli_help::LOCK_DANIELA_WEIGHTS, None),
    ("daniela-threads", cli_help::DANIELA_THREADS, Some("N")),
    ("daniela-pitch", cli_help::DANIELA_PITCH, Some("PERCENT")),
    ("daniela-speed", cli_help::DANIELA_SPEED, Some("PERCENT")),
    (
        "espeak-daniela-threshold",
        cli_help::ESPEAK_DANIELA_THRESHOLD,
        Some("PERCENT"),
    ),
    (
        "daniela-duration",
        cli_help::DANIELA_DURATION,
        Some("PERCENT"),
    ),
    ("compatibility", cli_help::COMPATIBILITY, Some("PROGRAM")),
    ("affinity", cli_help::AFFINITY, Some("MODE")),
    ("slice-us", cli_help::SLICE_US, Some("MICROSECONDS")),
    ("latency", cli_help::LATENCY, Some("FRAMES")),
    ("lead", cli_help::LEAD, Some("SAMPLES")),
    ("echo", cli_help::ECHO, Some("MODE")),
    ("no-warmup", cli_help::NO_WARMUP, None),
    ("maximum-pause-ms", cli_help::MAXIMUM_PAUSE_MS, Some("MS")),
    ("final-pause-ms", cli_help::FINAL_PAUSE_MS, Some("MS")),
];

fn config_in_english(command: Command) -> Command {
    const SET_OPTIONS: OptionsHelp = &[
        ("keycode", cli_help::CONFIG_KEY, Some("KEY")),
        ("input_value", cli_help::CONFIG_VALUE, Some("VALUE")),
    ];
    command
        .about(cli_help::CONFIG)
        .mut_subcommand("show", |show| show.about(cli_help::CONFIG_SHOW))
        .mut_subcommand("set", |set| {
            apply_options(set.about(cli_help::CONFIG_SET), SET_OPTIONS)
        })
        .mut_subcommand("list", |list| list.about(cli_help::CONFIG_LIST))
        .mut_subcommand("import-orca", |import| {
            use messages::orca_import::{HELP_IMPORT_ORCA_ENGLISH, HELP_ORCA_PROFILE_ENGLISH};
            apply_options(
                import.about(HELP_IMPORT_ORCA_ENGLISH),
                &[("profile", HELP_ORCA_PROFILE_ENGLISH, None)],
            )
        })
}

fn apply_options(command: Command, options: OptionsHelp) -> Command {
    command.mut_args(|arg| translate_option(arg, options))
}

fn translate_option(arg: Arg, options: OptionsHelp) -> Arg {
    let key = arg.get_long().unwrap_or_else(|| arg.get_id().as_str());
    let Some((_, text, value_name)) = options.iter().find(|(name, _, _)| *name == key) else {
        return arg;
    };
    // English descriptions already list the typed choices.
    let hide_choices = matches!(key, "affinity" | "compatibility");
    let arg = arg.help(*text).hide_possible_values(hide_choices);
    match value_name {
        Some(name) => arg.value_name(*name),
        None => arg,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::order::CliCommand;

    #[test]
    fn reader_options_have_help_in_both_languages() {
        let english = command_in(SessionLanguage::English);
        let spanish = command_in(SessionLanguage::Spanish);
        assert_eq!(english.get_about().unwrap().to_string(), cli_help::ABOUT);

        for command in [&english, english.find_subcommand("reader").unwrap()] {
            let options: Vec<_> = command.get_arguments().collect();
            assert_eq!(options.len(), READER_OPTIONS.len());
            for (flag, expected, _) in READER_OPTIONS {
                let option = options
                    .iter()
                    .find(|arg| arg.get_long() == Some(*flag))
                    .unwrap();
                assert_eq!(option.get_help().unwrap().to_string(), *expected);
            }
        }

        let help = spanish
            .try_get_matches_from(["blindtext", "reader", "--help"])
            .unwrap_err();
        assert_eq!(help.kind(), clap::error::ErrorKind::DisplayHelp);
        assert!(help.to_string().contains("Arranca el lector de pantalla"));
    }

    // Nothing of the Spanish help is the comment of a programmer, which is in English.
    #[test]
    fn the_spanish_help_is_all_in_spanish() {
        fn check(command: &Command) {
            let about = command.get_about().into_iter();
            let long = command.get_long_about().into_iter();
            let options = command.get_arguments();
            let texts =
                options.flat_map(|arg| arg.get_help().into_iter().chain(arg.get_long_help()));
            // the comment of each value is shown too, in the long help
            let values: Vec<_> = command
                .get_arguments()
                .flat_map(Arg::get_possible_values)
                .filter_map(|value| value.get_help().map(ToString::to_string))
                .collect();
            let texts = about.chain(long).chain(texts).map(ToString::to_string);
            for text in texts.chain(values) {
                let mut words = text.split(|letter: char| !letter.is_alphabetic());
                let english = ["the", "of", "and", "each", "this", "for", "prints", "makes"];
                assert!(!words.any(|word| english.contains(&word)), "{text}");
            }
            command.get_subcommands().for_each(check);
        }
        let spanish = command_in(SessionLanguage::Spanish);
        check(&spanish);
        for (name, expected) in [
            ("events", "imprime los eventos reales"),
            ("tree", "arma el espejo local"),
            ("speak-focus", "Sin esta opción se mide eSpeak"),
        ] {
            let args = ["blindtext", "diagnostics", name, "--help"];
            let help = spanish.clone().try_get_matches_from(args).unwrap_err();
            assert!(help.to_string().contains(expected), "{help}");
        }
        for args in [
            &["blindtext", "reader", "--help"][..],
            &["blindtext", "diagnostics", "speak-focus", "--help"],
        ] {
            let help = spanish.clone().try_get_matches_from(args).unwrap_err();
            let help = help.to_string();
            assert!(!help.contains("the kernel") && !help.contains("the exact argument"));
            assert!(help.contains("con-voz"), "{help}");
        }
    }

    // Every option of the diagnostics is told in English in an English session.
    #[test]
    fn every_diagnostic_option_is_translated() {
        let find = |language, name: &str| {
            let command = command_in(language);
            let diagnostics = command.find_subcommand("diagnostics").unwrap().clone();
            diagnostics.find_subcommand(name).unwrap().clone()
        };
        let help = |arg: &Arg| arg.get_help().map_or_default(ToString::to_string);
        for name in [
            "events",
            "tree",
            "focus",
            "settings",
            "speak-focus",
            "latency",
        ] {
            let english = find(SessionLanguage::English, name);
            for arg in find(SessionLanguage::Spanish, name).get_arguments() {
                let id = arg.get_id();
                let other = english.get_arguments().find(|other| other.get_id() == id);
                let (translated, own) = (help(other.unwrap()), help(arg));
                assert!(!translated.is_empty() && !own.is_empty(), "{name} {id}");
                assert_ne!(translated, own, "{name} {id}");
            }
        }
    }

    #[test]
    fn localizes_help_for_preferences_and_diagnostics() {
        let command = command_in(SessionLanguage::English);
        for (args, expected) in [
            (
                ["blindtext", "config", "set", "--help"],
                "Validate and save one setting.",
            ),
            (
                ["blindtext", "diagnostics", "events", "--help"],
                "Print live accessibility bus events",
            ),
            (
                ["blindtext", "diagnostics", "tree", "--help"],
                "Maximum nodes to read per application",
            ),
            (
                ["blindtext", "diagnostics", "focus", "--help"],
                "Seconds to wait for a focus update",
            ),
            (
                ["blindtext", "diagnostics", "settings", "--help"],
                "Set toolkit-accessibility to true.",
            ),
            (
                ["blindtext", "diagnostics", "speak-focus", "--help"],
                "Keep initial silence in synthesized speech.",
            ),
            (
                ["blindtext", "diagnostics", "speak-focus", "--help"],
                "The default is eSpeak, whatever voice is saved",
            ),
            (
                ["blindtext", "diagnostics", "latency", "--help"],
                "File of raw latency marks.",
            ),
        ] {
            let help = command.clone().try_get_matches_from(args).unwrap_err();
            assert_eq!(help.kind(), clap::error::ErrorKind::DisplayHelp);
            assert!(help.to_string().contains(expected));
        }
    }

    #[test]
    fn accepts_the_modes_named_in_english_help() {
        let mut matches = command_in(SessionLanguage::English)
            .try_get_matches_from(["blindtext", "reader", "--voice", "mixed", "--echo", "word"])
            .unwrap();
        let params = CommandLine::from_arg_matches_mut(&mut matches).unwrap();
        assert!(matches!(params.order, Some(CliCommand::Reader(options))
            if options.voice == Some(domain::ReaderVoice::Mixed) && options.reverberation == Some(domain::EchoMode::Word)));
    }

    #[test]
    fn localized_help_keeps_the_legacy_reader_aliases() {
        let mut matches = command_in(SessionLanguage::English)
            .try_get_matches_from(["blindtext", "lector", "--voz", "espeak"])
            .unwrap();
        let params = CommandLine::from_arg_matches_mut(&mut matches).unwrap();
        assert!(matches!(params.order, Some(CliCommand::Reader(options))
            if options.voice == Some(domain::ReaderVoice::Espeak)));
    }
}
