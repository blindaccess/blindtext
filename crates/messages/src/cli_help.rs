//! English command-line help for the reader.

pub mod diagnostics;

pub const ABOUT: &str = "Screen reader for Linux.";
pub const READER: &str = "Starts the screen reader. It says the name and role of the object that receives focus and stops the previous speech. This is the default mode when `blindtext` has no subcommand.";
pub const CONFIG: &str = "Read and change the screen reader's preferences.";
pub const DIAGNOSTICS: &str = "Inspect accessibility events, keyboard input, speech, and latency.";

// Preferences subcommands.
pub const CONFIG_SHOW: &str = "Show each setting's effective value and whether it came from the configuration file or the default.";
pub const CONFIG_SET: &str =
    "Validate and save one setting. The reader applies it when the service restarts.";
pub const CONFIG_LIST: &str = "List setting keys, accepted values, and defaults.";
pub const CONFIG_KEY: &str = "The preference key, for example pausa-maxima-ms.";
pub const CONFIG_VALUE: &str = "The new value, for example 80.";

// Reader options.
pub const VOICE: &str = "Choose `espeak`, `daniela`, `mixed` (eSpeak for navigation and Daniela for Say All), or `rhvoice` (Mateo). The reader uses the saved preference or eSpeak by default. If the selected voice is unavailable, it announces the fallback to eSpeak.";
pub const ONNX_RUNTIME: &str = "Absolute path to the ONNX Runtime library used by Daniela. The default is ~/.local/lib/blindtext/libonnxruntime.so.";
pub const VOICES: &str = "Absolute path to a Piper voice directory. The default is ~/.local/share/blindtext/voces/es_AR-daniela-high.";
pub const NAVIGATION_VOICE: &str = "Absolute path to a Piper voice directory for navigation with the mixed voice. Without it, eSpeak navigates. The directory and its files share one name.";
pub const DANIELA_PACKAGE: &str =
    "Absolute path to the local Daniela package used for character echo.";
pub const LOCK_DANIELA_WEIGHTS: &str =
    "Keep the Daniela models in memory. The reader falls back to eSpeak if it cannot lock them.";
pub const DANIELA_THREADS: &str = "Number of inference threads for Daniela. Zero uses the default of two threads. Avoid higher values on systems with few cores.";
pub const DANIELA_PITCH: &str = "Daniela's fundamental frequency as a percentage, from 80 to 125. At 100 it uses the original pitch.";
pub const DANIELA_SPEED: &str =
    "Daniela's synthesis speed as a percentage, from 50 to 300. At 100 it uses the original speed.";
pub const ESPEAK_DANIELA_THRESHOLD: &str =
    "Use eSpeak when Daniela's speed exceeds this percentage, from 50 to 300.";
pub const DANIELA_DURATION: &str = "Daniela's audio duration as a percentage, from 55 to 150. At 100 it uses the original duration.";
pub const COMPATIBILITY: &str =
    "Use `orca` as the compatibility name to enable Chromium's screen-reader accessibility.";
pub const AFFINITY: &str = "Threads pinned to the reader's core CPU. `core` pins the reader, bus, and input. `with-voice` also pins the speech worker. `none` disables pinning. The PipeWire audio thread is always unpinned.";
pub const SLICE_US: &str = "CPU time slice in microseconds for the reader, bus, and input threads on Linux 6.12 or later. The default is 100. Zero keeps the system's time slice.";
pub const LATENCY: &str =
    "PipeWire node.latency in frames for speech output. The default is 256 frames at 48 kHz.";
pub const LEAD: &str = "Speech samples that can be queued ahead of the audio callback. Zero removes the limit. The default is about two PipeWire graph cycles.";
pub const ECHO: &str = "Echo typed text in editable fields. Choose `confirmed` (the default), `immediate`, `word`, `sentence`, or `none`. Password fields stay silent.";
pub const NO_WARMUP: &str = "Skip preloading the accessibility cache when a window becomes active. Its first focus loads the data on demand.";
pub const MAXIMUM_PAUSE_MS: &str = "Maximum silence within an announcement, from 10 to 2000 milliseconds. Short pauses between words are preserved. The default is 60.";
pub const FINAL_PAUSE_MS: &str =
    "Milliseconds of silence to keep when trimming the end of each utterance. The default is zero.";
/// Describe the reader handoff option.
pub const REPLACE: &str = "Replace the running BlindText reader in this session.";
