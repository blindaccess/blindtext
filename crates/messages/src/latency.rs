//! Texts for `blindtext diagnostics latency`: percentiles per stage from the raw marks.

/// line type for the marks of the voice that belong to no cause.
pub const TYPE_UNATTRIBUTED: &str = "marcas_sin_causa";

/// Output line types: the cause summary, a span between stages, and the total.
pub const TYPE_LATENCY: &str = "latencia";
pub const TYPE_LATENCY_STAGE: &str = "etapa";
pub const TYPE_LATENCY_TOTAL: &str = "punta_a_punta";
/// The audio cuts and late callbacks reported by `speak-focus`.
pub const TYPE_CUTS_AUDIO: &str = "cortes_audio";
/// The effective scheduling policy of the audio callback thread.
pub const TYPE_POLICY_AUDIO: &str = "politica_audio";
/// The low-priority announcements the loop discarded due to overload.
pub const TYPE_OVERLOAD: &str = "sobrecarga";

/// The total hits of the mirror across all toolkits (f06.037); each toolkit goes in an
/// `aciertos_espejo` line, which `speak-focus` prints and this command sums and completes with the
/// rate.
pub const TYPE_HITS_MIRROR_TOTAL: &str = "aciertos_espejo_total";

/// Line types of the per-key cut: cause summary, a span and the total.
pub const TYPE_LATENCY_CUTOFF: &str = "latencia_corte";
pub const TYPE_STAGE_CUTOFF: &str = "etapa_corte";
pub const TYPE_CUTOFF_TOTAL: &str = "corte_total";

/// Line types of the character echo.
pub const TYPE_LATENCY_TEXT: &str = "latencia_texto";
/// The total of the cursor text: from the navigation key to the first audible frame.
pub const TYPE_TEXT_TOTAL: &str = "texto_total";
/// A stage of the cursor text.
pub const TYPE_STAGE_TEXT: &str = "etapa_texto";
pub const TYPE_LATENCY_ECHO: &str = "latencia_eco";
pub const TYPE_STAGE_ECHO: &str = "etapa_eco";
pub const TYPE_ECHO_TOTAL: &str = "eco_total";

/// Line types of the focus continuation and of the voice worker.
pub const TYPE_LATENCY_CONTINUATION: &str = "latencia_continuacion";
pub const TYPE_STAGE_CONTINUATION: &str = "etapa_continuacion";
pub const TYPE_CONTINUATION_TOTAL: &str = "continuacion_total";
pub const TYPE_LATENCY_SPEECH: &str = "latencia_voz";
pub const TYPE_STAGE_SPEECH: &str = "etapa_voz";
pub const TYPE_SPEECH_TOTAL: &str = "voz_total";
/// A stage attributed to the key that originated it: how much time passed from when the key arrived
/// to that stage, for all causes that started at a key (f01.027).
pub const TYPE_SOURCE_KEY: &str = "origen_tecla";

pub const HELP_LATENCY: &str = "calcula los percentiles 50, 95, 99 y máximo de cada etapa y de punta a punta a partir de las marcas crudas que imprime `diagnostico hablar-foco`, una línea por etapa.";
pub const HELP_LATENCY_FILE: &str =
    "archivo con la salida de `hablar-foco`. sin esto, o con `-`, se lee la entrada estándar.";
pub const HELP_LATENCY_JSON: &str =
    "una línea json por dato, en vez de texto. acepta también marcas en json.";

/// The entry could not be opened or read.
pub const NO_COULD_READ: &str = "no se pudo leer la entrada de marcas";
/// The entry has no marks.
pub const WITHOUT_MARKS: &str = "la entrada no tiene marcas de latencia";
/// There are marks, but no cause reached all stages.
pub const WITHOUT_CAUSES_COMPLETE: &str =
    "ninguna causa tiene todas las etapas: no hay percentiles de punta a punta";
/// The stages that appear in the marks do not form a valid schema.
pub const SCHEMA_INVALID: &str = "las etapas de las marcas no forman un esquema válido";
