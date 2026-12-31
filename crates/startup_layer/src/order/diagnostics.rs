//! the `blindtext diagnostics` commands: syntax only, no logic. Kept apart from `order.rs` so that
//! the reader's command line does not exceed the file's line limit.

mod events;

use std::path::PathBuf;

use clap::{Args, Subcommand};

use domain::{
    EchoMode, PAUSE_MAXIMUM_PER_OMISSION_MS, PauseFinal, PauseMaximum, ReaderKey, ReaderVoice,
    VoicePath,
};

pub use events::EventOptions;

use super::{
    analyzer_threads_daniela, parse_capitals, parse_daniela_threshold, parse_duration_daniela,
    parse_echo, parse_path, parse_speed_daniela, parse_tone_daniela, parse_voice,
};
use crate::screen_reader::configuration::{CoreAffinity, ReaderConfig};

/// More trips than any measurement needs.
const MAXIMUM_ROUND_TRIPS: u64 = 1_000_000;

#[derive(Debug, Subcommand)]
pub enum DiagnosticCommand {
    /// prints the real accessibility bus events, one per line.
    #[command(name = "events", alias = "eventos")]
    Events(EventOptions),
    /// builds the local mirror of each application's tree and dumps it.
    #[command(name = "tree", alias = "arbol")]
    Tree(TreeOptions),
    /// prints the object that has focus.
    #[command(name = "focus", alias = "foco", about = messages::diagnostics::HELP_FOCUS)]
    Focus(FocusOptions),
    /// reads and, if requested, writes the accessibility gsettings keys.
    #[command(name = "settings", alias = "ajustes", about = messages::settings::HELP_SETTINGS)]
    UserSettings(AccessibilitySettingsOptions),
    /// says the name and role of each object that receives focus and measures its latency.
    #[command(name = "speak-focus", alias = "hablar-foco", about = messages::speak_focus::HELP_SPEAK_FOCUS)]
    SpeakFocus(SpeakFocusOptions),
    /// latency percentiles per stage from the `speak-focus` marks.
    #[command(name = "latency", alias = "latencia", about = messages::latency::HELP_LATENCY)]
    Latency(LatencyOptions),
}

#[derive(Clone, Debug, Args)]
pub struct LatencyOptions {
    #[arg(value_name = "ARCHIVO", help = messages::latency::HELP_LATENCY_FILE)]
    pub file_item: Option<PathBuf>,
    #[arg(long, help = messages::latency::HELP_LATENCY_JSON)]
    pub json: bool,
}

// each boolean is a command-line option: there is no state to model with enums
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Args)]
pub struct SpeakFocusOptions {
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
    #[arg(
        long = "daniela-device",
        value_name = "DISPOSITIVO",
        value_parser = super::parse_daniela_device,
        help = messages::screen_reader::DANIELA_DEVICE
    )]
    pub daniela_device: Option<domain::InferenceDevice>,
    #[arg(long = "events", alias = "eventos", value_name = "N", help = messages::speak_focus::HELP_SPEAK_FOCUS_EVENTS)]
    pub events: Option<u32>,
    #[arg(long, help = messages::speak_focus::HELP_SPEAK_FOCUS_JSON)]
    pub json: bool,
    #[arg(long = "lead", alias = "adelanto", value_name = "MUESTRAS", help = messages::speak_focus::HELP_SPEAK_FOCUS_LEAD)]
    pub lead: Option<usize>,
    #[arg(long = "latency", alias = "latencia", value_name = "CUADROS", help = messages::speak_focus::HELP_SPEAK_FOCUS_LATENCY)]
    pub latency: Option<u32>,
    #[arg(long = "latency-sample-rate", alias = "latencia-base", value_name = "HZ", help = messages::speak_focus::HELP_SPEAK_FOCUS_LATENCY_BASE)]
    pub latency_base: Option<u32>,
    #[arg(long = "no-trimming", alias = "sin-recorte", help = messages::speak_focus::HELP_SPEAK_FOCUS_WITHOUT_TRIM)]
    pub without_trim: bool,
    #[arg(
        long = "espeak-chunk-ms", alias = "trozo-espeak-ms",
        value_name = "MS",
        default_value_t = 60,
        value_parser = clap::value_parser!(u64).range(10..=60),
        help = messages::speak_focus::HELP_SPEAK_FOCUS_CHUNK_ESPEAK
    )]
    pub chunk_espeak_ms: u64,
    #[arg(long = "no-final-trimming", alias = "sin-recorte-final", help = messages::speak_focus::HELP_SPEAK_FOCUS_WITHOUT_TRIM_FINAL)]
    pub without_trim_final: bool,
    #[arg(
        long = "final-pause-ms", alias = "pausa-final-ms",
        value_name = "MS",
        default_value_t = 0,
        value_parser = clap::value_parser!(u64).range(PauseFinal::MINIMUM_MS..=PauseFinal::MAXIMUM_MS),
        help = messages::speak_focus::HELP_SPEAK_FOCUS_PAUSE_FINAL
    )]
    pub pause_final_ms: u64,
    #[arg(
        long = "maximum-pause-ms", alias = "pausa-maxima-ms",
        value_name = "MS",
        value_parser = clap::value_parser!(u64).range(PauseMaximum::MINIMUM_MS..=PauseMaximum::MAXIMUM_MS),
        help = messages::speak_focus::HELP_SPEAK_FOCUS_PAUSE_MAXIMUM
    )]
    pub pause_maximum_ms: Option<u64>,
    #[arg(
        long = "stop-core-ms", alias = "detener-nucleo-ms",
        value_name = "MS",
        help = messages::speak_focus::HELP_SPEAK_FOCUS_STOP_CORE
    )]
    pub stop_core_ms: Option<u64>,
    #[arg(
        long = "echo", alias = "eco",
        value_name = "MODO",
        value_parser = parse_echo,
        help = messages::speak_focus::HELP_SPEAK_FOCUS_ECHO
    )]
    pub reverberation: Option<EchoMode>,
    #[arg(
        long = "capitals", alias = "mayusculas",
        value_name = "ESTILO",
        value_parser = parse_capitals,
        help = messages::speak_focus::HELP_SPEAK_FOCUS_CAPITALS
    )]
    pub capitals: Option<domain::StyleUppercase>,
    #[arg(long = "no-warmup", alias = "sin-precalentado", help = messages::speak_focus::HELP_SPEAK_FOCUS_WITHOUT_PREWARMED)]
    pub without_prewarmed: bool,
    #[arg(long = "core-cpu", alias = "cpu-nucleo", value_name = "CPU", help = messages::speak_focus::HELP_SPEAK_FOCUS_CPU_CORE)]
    pub cpu_core: Option<u32>,
    #[arg(
        long = "affinity", alias = "afinidad",
        value_name = "MODO",
        value_enum,
        default_value_t,
        help = messages::speak_focus::HELP_SPEAK_FOCUS_AFFINITY
    )]
    pub affinity: CoreAffinity,
    #[arg(
        long = "spin-us", alias = "giro-us",
        value_name = "MICROSEGUNDOS",
        default_value_t = 0,
        help = messages::speak_focus::HELP_SPEAK_FOCUS_ROTATION
    )]
    pub rotation_us: u64,
    #[arg(
        long = "slice-us", alias = "porcion-us",
        value_name = "MICROSEGUNDOS",
        default_value_t = 100,
        help = messages::speak_focus::HELP_SPEAK_FOCUS_PORTION
    )]
    pub portion_us: u64,
    #[arg(
        long = "spin-window-ms", alias = "ventana-giro-ms",
        value_name = "MS",
        default_value_t = 50,
        help = messages::speak_focus::HELP_SPEAK_FOCUS_WINDOW_ROTATION
    )]
    pub window_rotation_ms: u64,
}

impl SpeakFocusOptions {
    /// the reader's configuration for the diagnostic run: all the command's options, including the
    /// test ones.
    #[must_use]
    pub fn configuration(&self) -> ReaderConfig {
        ReaderConfig {
            affinity: self.affinity,
            cpu_core: self.cpu_core,
            portion_us: self.portion_us,
            rotation_us: self.rotation_us,
            window_rotation_ms: self.window_rotation_ms,
            latency: self.latency,
            latency_base: self.latency_base,
            lead: self.lead,
            reverberation: self.reverberation.unwrap_or_default(),
            indentation: false,
            programming_profile: false,
            format_to_the_navigate: false,
            adaptive_terminal_output: domain::Preferences::default().adaptive_terminal_output,
            say_all_on_page_load: false,
            capitals: self.capitals.unwrap_or_default(),
            web_mode: domain::WebModeNotice::default(),
            key_reader: ReaderKey::default(),
            without_prewarmed: self.without_prewarmed,
            chunk_espeak_ms: self.chunk_espeak_ms,
            without_trim: self.without_trim,
            without_trim_final: self.without_trim_final,
            pause_final_ms: self.pause_final_ms,
            pause_maximum_ms: self
                .pause_maximum_ms
                .or(Some(PAUSE_MAXIMUM_PER_OMISSION_MS)),
            voice: self.voice.unwrap_or_default(),
            speech_rate: domain::SpeechRate::default(),
            onnxruntime: self.onnxruntime.clone(),
            voices: self.voices.clone(),
            navigation_voice: None,
            package_daniela: self.package_daniela.clone(),
            block_weights_daniela: self.block_weights_daniela,
            threads_daniela: self.threads_daniela,
            tone_daniela: self.tone_daniela.unwrap_or_default(),
            speed_daniela: self.speed_daniela.unwrap_or_default(),
            threshold_espeak_daniela: self.threshold_espeak_daniela,
            daniela_duration: self.daniela_duration.unwrap_or_default(),
            daniela_own_pace: self.speed_daniela.is_some() || self.daniela_duration.is_some(),
            daniela_device: self.daniela_device.unwrap_or_default(),
            output_awake: domain::PolicyOutputAwake::default(),
            events: self.events,
            stop_core_ms: self.stop_core_ms,
        }
    }
}

// each boolean is a command line option
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Args)]
pub struct AccessibilitySettingsOptions {
    #[arg(long, help = messages::settings::HELP_TOOLKIT)]
    pub toolkit: bool,
    #[arg(long = "reader", alias = "lector", help = messages::settings::HELP_READER)]
    pub screen_reader: bool,
    #[arg(long = "even-with-orca", alias = "aun-con-orca", requires = "screen_reader", help = messages::settings::HELP_EVEN_WITH_ORCA)]
    pub even_with_orca: bool,
    #[arg(long = "preserve", alias = "conservar", help = messages::settings::HELP_PRESERVE)]
    pub preserve_state: bool,
    #[arg(long = "seconds", alias = "segundos", value_name = "N", default_value_t = 0, help = messages::settings::HELP_SECONDS_SETTINGS)]
    pub seconds: u64,
    /// one json line per datum, instead of text.
    #[arg(long)]
    pub json: bool,
}

// Read the seconds of a diagnostic, up to a day: the clock could not tell a much longer time.
fn seconds_of_watch() -> clap::builder::RangedU64ValueParser<u64> {
    clap::builder::RangedU64ValueParser::new().range(..=86_400)
}

#[derive(Clone, Copy, Debug, Args)]
pub struct FocusOptions {
    #[arg(long, help = messages::diagnostics::HELP_FOCUS_JSON)]
    pub json: bool,
    #[arg(long = "seconds", alias = "segundos", value_name = "N", default_value_t = 2, value_parser = seconds_of_watch(), help = messages::diagnostics::HELP_FOCUS_SECONDS)]
    pub seconds: u64,
}

// each boolean is a command-line option: there is no state to model with enums
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Args)]
pub struct TreeOptions {
    /// one json line per datum, instead of text.
    #[arg(long)]
    pub json: bool,
    /// seconds during which events are applied to the mirror before it is dumped.
    #[arg(
        long = "seconds",
        alias = "segundos",
        value_name = "N",
        default_value_t = 5,
        value_parser = seconds_of_watch()
    )]
    pub seconds: u64,
    /// objects dumped per application; zero dumps only the summaries.
    #[arg(
        long = "maximum",
        alias = "maximo",
        value_name = "N",
        default_value_t = 100
    )]
    pub greatest: usize,
    /// makes the focus batch of each object that receives focus and counts the round trips.
    #[arg(long = "focus", alias = "foco")]
    pub navigation_target: bool,
    /// makes the focus batch of N focusable, enabled, on-screen objects per application, as if they
    /// received focus twice: the first costs round trips and the second should cost zero.
    #[arg(
        long = "simulate-focus",
        alias = "simular-foco",
        value_name = "N",
        default_value_t = 0
    )]
    pub simular_focus: usize,
    /// makes the focus batch of the first N objects that an event names and the mirror does not
    /// know, like a first focus on something the cache did not fetch (gtk4 exposes its children
    /// gradually).
    #[arg(
        long = "unknown-batch",
        alias = "lote-desconocidos",
        value_name = "N",
        default_value_t = 0
    )]
    pub batch_unknowns: usize,
    /// waits these seconds applying events before simulating focus: gives time to freeze an
    /// application from outside and check that a batch expires without blocking the reader.
    #[arg(
        long = "focus-delay",
        alias = "demora-foco",
        value_name = "N",
        default_value_t = 0,
        value_parser = seconds_of_watch()
    )]
    pub delay_focus: u64,
    /// measures N round trips to an application with a direct connection, over the direct one and
    /// over the bus.
    #[arg(
        long = "round-trips",
        alias = "viajes",
        value_name = "N",
        value_parser = clap::builder::RangedU64ValueParser::<usize>::new().range(1..=MAXIMUM_ROUND_TRIPS)
    )]
    pub round_trips: Option<usize>,
    /// does not open direct connections, like `ATSPI_DISABLE_P2P=1`.
    #[arg(long = "no-direct", alias = "sin-directa")]
    pub without_direct: bool,
    #[arg(long = "live", alias = "vivo", help = messages::diagnostics::HELP_LIVE)]
    pub live: bool,
    #[arg(long = "depth", alias = "profundidad", value_name = "N", default_value_t = 6, requires = "live", help = messages::diagnostics::HELP_DEPTH)]
    pub depth: usize,
    #[arg(long = "node-limit", alias = "tope-nodos", value_name = "N", default_value_t = 500, requires = "live", help = messages::diagnostics::HELP_LIMIT_NODES)]
    pub limit_nodes: usize,
    /// objects per application that the mirror keeps before evicting the least used.
    #[arg(
        long = "object-limit",
        alias = "tope-objetos",
        value_name = "N",
        default_value_t = 16_384
    )]
    pub limit_objects: usize,
    /// bytes of texts per application that the mirror keeps before compacting and evicting.
    #[arg(
        long = "arena-limit",
        alias = "tope-arena",
        value_name = "N",
        default_value_t = 8_388_608
    )]
    pub limit_arena: usize,
}
