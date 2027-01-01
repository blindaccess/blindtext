//! English help for the diagnostic command tree.

use clap::Command;
use messages::cli_help::{self, diagnostics as text};

use super::{OptionsHelp, READER_OPTIONS, apply_options};

pub(super) fn english(command: Command) -> Command {
    command
        .about(cli_help::DIAGNOSTICS)
        .mut_subcommands(|child| match child.get_name() {
            "events" => apply_options(child.about(text::EVENTS), EVENTS),
            "tree" => apply_options(child.about(text::TREE), TREE),
            "focus" => apply_options(child.about(text::FOCUS), FOCUS),
            "settings" => apply_options(child.about(text::SETTINGS), SETTINGS),
            "speak-focus" => apply_options(
                apply_options(child.about(text::SPEAK_FOCUS), READER_OPTIONS),
                SPEECH,
            ),
            "latency" => apply_options(child.about(text::LATENCY), LATENCY),
            _ => child,
        })
}

const EVENTS: OptionsHelp = &[
    ("json", text::JSON, None),
    ("seconds", text::EVENT_SECONDS, Some("SECONDS")),
    ("reregister", text::REREGISTER, Some("SECONDS")),
    ("enable-toolkit", text::ENABLE_TOOLKIT, None),
    ("preserve-settings", text::KEEP_SETTINGS, None),
];

const TREE: OptionsHelp = &[
    ("json", text::JSON, None),
    ("seconds", text::TREE_SECONDS, Some("SECONDS")),
    ("maximum", text::TREE_MAXIMUM, Some("N")),
    ("focus", text::TREE_FOCUS, None),
    ("simulate-focus", text::SIMULATE_FOCUS, Some("N")),
    ("unknown-batch", text::UNKNOWN_BATCH, Some("N")),
    ("focus-delay", text::FOCUS_DELAY, Some("SECONDS")),
    ("round-trips", text::ROUND_TRIPS, Some("N")),
    ("no-direct", text::NO_DIRECT, None),
    ("live", text::LIVE, None),
    ("depth", text::DEPTH, Some("N")),
    ("node-limit", text::NODE_LIMIT, Some("N")),
    ("object-limit", text::OBJECT_LIMIT, Some("N")),
    ("arena-limit", text::ARENA_LIMIT, Some("BYTES")),
];

const FOCUS: OptionsHelp = &[
    ("json", text::JSON, None),
    ("seconds", text::FOCUS_SECONDS, Some("SECONDS")),
];

const SETTINGS: OptionsHelp = &[
    ("toolkit", text::SET_TOOLKIT, None),
    ("reader", text::SET_READER, None),
    ("even-with-orca", text::EVEN_WITH_ORCA, None),
    ("preserve", text::KEEP_SETTINGS, None),
    ("seconds", text::SETTINGS_SECONDS, Some("SECONDS")),
    ("json", text::JSON, None),
];

const SPEECH: OptionsHelp = &[
    ("voice", text::MEASURED_VOICE, Some("VOICE")),
    ("events", text::SPEECH_EVENTS, Some("N")),
    ("json", text::JSON, None),
    ("capitals", text::CAPITALS, Some("STYLE")),
    ("daniela-device", text::DANIELA_DEVICE, Some("DEVICE")),
    ("latency-sample-rate", text::LATENCY_SAMPLE_RATE, Some("HZ")),
    ("no-trimming", text::NO_TRIMMING, None),
    ("espeak-chunk-ms", text::ESPEAK_CHUNK_MS, Some("MS")),
    ("no-final-trimming", text::NO_FINAL_TRIMMING, None),
    ("stop-core-ms", text::STOP_CORE_MS, Some("MS")),
    ("core-cpu", text::CORE_CPU, Some("CPU")),
    ("spin-us", text::SPIN_US, Some("MICROSECONDS")),
    ("spin-window-ms", text::SPIN_WINDOW_MS, Some("MS")),
];

const LATENCY: OptionsHelp = &[
    ("file_item", text::LATENCY_FILE, Some("FILE")),
    ("json", text::LATENCY_JSON, None),
];
