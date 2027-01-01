//! English help for the diagnostic commands.

pub const EVENTS: &str = "Print live accessibility bus events, one per line.";
pub const TREE: &str = "Build and print the local accessibility tree for each application.";
pub const FOCUS: &str = "Print the focused object's application, role, name, states, interfaces, attributes, and ancestors.";
pub const SETTINGS: &str = "Inspect accessibility GSettings keys and optionally set them. Changes are restored by default.";
pub const SPEAK_FOCUS: &str =
    "Announce the name and role of each focused object, then print the latency marks.";
pub const LATENCY: &str = "Calculate the 50th, 95th, and 99th percentiles and the maximum from the marks emitted by `diagnostics speak-focus`.";

// Options shared by diagnostics that emit one record per line.
pub const JSON: &str = "Write one JSON record per line.";
pub const ENABLE_TOOLKIT: &str = "Enable toolkit-accessibility before connecting to the bus.";
pub const KEEP_SETTINGS: &str = "Keep changed accessibility settings after the command exits.";

// Events and focus.
pub const EVENT_SECONDS: &str = "Stop after this many seconds. By default, wait for a signal.";
pub const REREGISTER: &str = "Unsubscribe and subscribe again after this many seconds to test delivery to already-open applications.";
pub const FOCUS_SECONDS: &str =
    "Seconds to wait for a focus update before printing the current focus.";

// Tree inspection and measurement.
pub const TREE_SECONDS: &str =
    "Apply events to the local tree for this many seconds before printing it.";
pub const TREE_MAXIMUM: &str =
    "Maximum objects to print per application. Zero prints summaries only.";
pub const TREE_FOCUS: &str =
    "Load the focus properties for each focused object and count bus round trips.";
pub const SIMULATE_FOCUS: &str = "Load focus properties twice for this many eligible objects per application and compare the round trips.";
pub const UNKNOWN_BATCH: &str = "Load the focus properties of the first N objects mentioned by events that are missing from the cache.";
pub const FOCUS_DELAY: &str =
    "Wait this many seconds while applying events before simulating focus.";
pub const ROUND_TRIPS: &str =
    "Measure this many round trips over both the direct and shared bus connections.";
pub const NO_DIRECT: &str =
    "Use the shared bus for all requests, without opening direct application connections.";
pub const LIVE: &str =
    "Traverse the live accessibility tree with GetChildren and compare it with the cached tree.";
pub const DEPTH: &str = "Maximum depth of the live tree traversal.";
pub const NODE_LIMIT: &str = "Maximum nodes to read per application in the live traversal.";
pub const OBJECT_LIMIT: &str =
    "Maximum cached objects per application before the least used objects are evicted.";
pub const ARENA_LIMIT: &str =
    "Maximum bytes of cached text per application before compaction and eviction.";

// Accessibility settings.
pub const SET_TOOLKIT: &str = "Set toolkit-accessibility to true.";
pub const SET_READER: &str =
    "Set screen-reader-enabled to true. On GNOME this setting may start Orca.";
pub const EVEN_WITH_ORCA: &str =
    "Set screen-reader-enabled even if Orca is configured to start automatically.";
pub const SETTINGS_SECONDS: &str =
    "Hold the requested settings for this many seconds before restoring them.";

// Speech and latency output.
pub const MEASURED_VOICE: &str = "Voice to measure: `espeak`, `daniela`, `mixed` (eSpeak for navigation and Daniela for Say All), or `rhvoice` (Mateo). The default is eSpeak, whatever voice is saved in the preferences.";
pub const SPEECH_EVENTS: &str =
    "Stop after announcing this many focus changes. By default, wait for a signal.";
pub const LATENCY_SAMPLE_RATE: &str = "Use this frequency for the PipeWire node.latency request. The default graph frequency is 48000 Hz.";
pub const NO_TRIMMING: &str = "Keep initial silence in synthesized speech.";
pub const NO_FINAL_TRIMMING: &str = "Keep trailing silence in synthesized speech.";
pub const ESPEAK_CHUNK_MS: &str = "eSpeak output chunk size from 10 to 60 milliseconds. Smaller chunks can deliver audio sooner and increase callback traffic.";
pub const STOP_CORE_MS: &str = "Pause the reader loop after its first announcement to test interruption independently of that loop.";
pub const CAPITALS: &str = "How a capital letter read alone is marked: 'nada' (nothing), 'tono' (tone) or 'palabra' (word). It is not marked by default.";
pub const DANIELA_DEVICE: &str =
    "Where Daniela is computed: cpu, openvino-cpu, openvino-gpu or openvino-npu.";
pub const CORE_CPU: &str =
    "CPU for the threads selected by --affinity. The last available CPU is used by default.";
pub const SPIN_US: &str = "Microseconds to poll for work before sleeping while speech or recent commands indicate activity. Zero disables polling.";
pub const SPIN_WINDOW_MS: &str =
    "Time in milliseconds for which a recent command counts as activity. The default is 50.";
pub const LATENCY_FILE: &str = "File of raw latency marks. If omitted, read from standard input.";
pub const LATENCY_JSON: &str = "Write the latency summary in JSON.";
