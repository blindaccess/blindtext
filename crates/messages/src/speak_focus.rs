//! Texts of `blindtext diagnostics speak-focus` and the phrase said when focus arrives.

use std::fmt;

use domain::{AccessibleObject, PresentationData, Role, SegmentsPresentation, State, whole_words};

use crate::language::SessionLanguage;
use crate::roles::role_text;
use crate::screen_reader::name_cut;
use crate::text_data_for_role_in;

/// Output line types.
pub const TYPE_SAID: &str = "dicho";
pub const TYPE_MARK: &str = "marca";
pub const TYPE_MARKS_LOST: &str = "marcas_perdidas";
pub const TYPE_SPEAK_END: &str = "hablar_foco_fin";
/// The command has finished mounting and starts listening for focus.
pub const TYPE_READY: &str = "listo";
/// The reader started without its keys, and why.
pub const TYPE_WITHOUT_KEYBOARD: &str = "sin_teclado";
/// How long the core took to take a focus change since the bus thread published it: the core's
/// wake-up over the bus, plus the time it took to drain the channel (f11.029).
pub const TYPE_WAKE_BUS: &str = "despertar_bus";
/// Which CPU the core and the threads that wake it were pinned to, or that they were not pinned.
pub const TYPE_AFFINITY: &str = "afinidad";
/// What the audio callback counted: cycles, copies, drops and cycle sizes.
pub const TYPE_AUDIO_CALLBACK: &str = "audio_callback";
/// The defects the audio callback counted: underruns and late callbacks.
pub const TYPE_AUDIO_CUTS: &str = "audio_cortes";
/// The effective scheduling policy of the audio callback thread and its priority.
pub const TYPE_AUDIO_POLICY: &str = "audio_politica";
/// The notice, at startup, that the audio ran out of real time.
pub const TYPE_NOTICE_TIME_REAL: &str = "aviso_tiempo_real";
/// The latency requested from `PipeWire` and what `PipeWire` reports for the stream.
pub const TYPE_HOW_MUCH_EFFECTIVE: &str = "cuanto_efectivo";
/// The memory reservations of each focus's path, measured with the `count-reservations` feature.
pub const TYPE_RESERVATIONS_FOCUS: &str = "reservas_foco";
/// focus events whose traversal was measured with the reservation counter.
pub const FIELD_FOCUSES_MEASURED: &str = "focos_medidos";
/// focus events whose traversal reserved memory at least once.
pub const FIELD_FOCUSES_WITH_RESERVATIONS: &str = "focos_con_reservas";
/// maximum reservations of a single focus event.
pub const FIELD_MAXIMUM_RESERVATIONS_FOCUS: &str = "maximo_reservas_foco";
/// focus events discarded because the bus name or the path did not fit in their buffer.
pub const CUT_REFERENCES: &str = "referencias_recortadas";
/// mirror prewarms started when a window is activated (f06.035).
pub const WARMED_STARTED: &str = "precalentados_iniciados";
/// mirror prewarms that finished with the complete mirror.
pub const WARMED_COMPLETE: &str = "precalentados_completos";
/// prewarms cancelled because a focus event arrived.
pub const WARMED_CANCELLED: &str = "precalentados_cancelados";
/// focus events that started right after a complete prewarm.
pub const FOCUSES_AFTER_PREWARMED: &str = "focos_tras_precalentado";
/// of those focus events, the ones announced as complete in the first phase, with no second phase.
pub const FOCUSES_AFTER_PREWARMED_FIRST_TIME: &str = "focos_tras_precalentado_primer_tiempo";
/// focus events that started without a complete prewarm before.
pub const FOCUSES_WITHOUT_PREWARMED: &str = "focos_sin_precalentado";
/// of those focus events, the ones announced as complete in the first phase, with no second phase.
pub const FOCUSES_WITHOUT_PREWARMED_FIRST_TIME: &str = "focos_sin_precalentado_primer_tiempo";

/// hit rate of a toolkit's mirror: focus events resolved with zero bus round trips over the total
/// focus events of that toolkit (f06.037). one line per toolkit, at close.
pub const TYPE_HITS_MIRROR: &str = "aciertos_espejo";
/// where the name of the hit-rate line came from: the toolkit the application reported.
pub const SOURCE_TOOLKIT: &str = "toolkit";
/// the name is the application's, because it did not report its toolkit.
pub const SOURCE_APPLICATION: &str = "aplicacion";
/// neither the toolkit nor the application name was known.
pub const SOURCE_NONE: &str = "ninguno";
/// the name of focus events from applications with no known toolkit or name.
pub const NAME_TOOLKIT_UNKNOWN: &str = "desconocido";
/// the name of focus events from toolkits that no longer fit in the run's table.
pub const NAME_OTHERS_TOOLKITS: &str = "otros";

/// names of the command's latency stages, in the order of the path.
pub const STAGE_EVENT_RECEIVED: &str = "evento_recibido";
pub const STAGE_EVENT_FILTERED: &str = "evento_filtrado";
pub const STAGE_DECISION: &str = "decision";
pub const STAGE_FOCUS_RESOLVED: &str = "foco_resuelto";
pub const STAGE_ORDER_TO_SPEECH: &str = "orden_a_voz";
pub const STAGE_FIRST_PCM_WRITTEN: &str = "primer_pcm_escrito";
pub const STAGE_FIRST_FRAME_DELIVERED: &str = "primer_cuadro_entregado";
pub const STAGE_FIRST_FRAME_AUDIBLE: &str = "primer_cuadro_audible";
/// a mark with a stage number that the command does not know.
pub const STAGE_UNKNOWN: &str = "desconocida";

/// stages of the key cut: arrival at the input thread, upload of the generated audio, and the first
/// frame of the callback that no longer delivers the cut phrase. they are numbered apart from the
/// focus ones so that `diagnostics latency` summarizes them separately.
pub const STAGE_KEY_ARRIVAL: &str = "tecla_llegada";
pub const STAGE_GENERATION_INCREASE: &str = "generacion_subida";
pub const STAGE_FIRST_FRAME_AFTER_CUTOFF: &str = "primer_cuadro_tras_corte";
/// stage number from which the marks belong to the cut and not to focus.
pub const FIRST_STAGE_CUTOFF: u8 = 101;
/// stages of the character echo: the key arrived, the inserted text was received (confirmed mode),
/// the order entered the engine, and the first audible frame. they come after the cut ones.
pub const STAGE_ECHO_KEY_ARRIVAL: &str = "tecla_llegada";
pub const STAGE_ECHO_TEXT_INSERTED: &str = "texto_insertado";
pub const STAGE_ECHO_ORDER_TO_SPEECH: &str = "orden_a_voz_eco";
pub const STAGE_ECHO_FIRST_FRAME: &str = "primer_cuadro_audible_eco";
/// stage number from which the marks belong to the character echo.
pub const FIRST_STAGE_ECHO: u8 = 111;

/// stages of a focus continuation: when the second part was queued and when the audio ring accepted
/// its first samples. they come after the echo ones.
pub const STAGE_CONTINUATION_QUEUED: &str = "continuacion_encolada";
pub const STAGE_CONTINUATION_FIRST_PCM: &str = "continuacion_primer_pcm";
/// stage number from which the marks belong to the continuation.
pub const FIRST_STAGE_CONTINUATION: u8 = 121;

/// stages of the voice worker, one per order: when it took it, when it produced the first sample
/// with signal, and when synthesis finished. the cause of the mark is that of the phrase that
/// produced it (the key or the event), not the engine's order number.
pub const STAGE_SPEECH_ORDER_TAKEN: &str = "voz_orden_tomada";
pub const STAGE_SPEECH_FIRST_PCM: &str = "voz_primer_pcm";
pub const STAGE_SPEECH_END: &str = "voz_fin";
/// stage number from which the marks belong to the voice worker.
pub const FIRST_STAGE_SPEECH: u8 = 131;

/// stages of the cursor text (f11.012): the navigation key the input thread saw, the
/// `text-caret-moved` event received, the response from `GetStringAtOffset`, the order to the
/// voice, and its first audible frame. the cause is the cursor movement number.
pub const STAGE_TEXT_KEY: &str = "tecla_navegacion";
pub const STAGE_TEXT_CURSOR: &str = "cursor_recibido";
pub const STAGE_TEXT_TEXT: &str = "texto_recibido";
pub const STAGE_TEXT_ORDER_TO_SPEECH: &str = "orden_a_voz_texto";
pub const STAGE_TEXT_FIRST_FRAME: &str = "primer_cuadro_audible_texto";
/// stage number from which the marks belong to the cursor text.
pub const FIRST_STAGE_TEXT: u8 = 141;

/// help for the `--echo` option.
pub const HELP_SPEAK_FOCUS_ECHO: &str = "eco de los caracteres escritos en un campo editable: `confirmado` espera el evento de texto insertado, `inmediato` dice el carácter apenas llega la tecla, `palabra` dice cada palabra terminada, `oracion` cada oración y `no` no hace eco. por omisión confirmado. nunca en campos de contraseña.";

pub const HELP_SPEAK_FOCUS: &str = "dice con espeak-ng el nombre y el rol de cada objeto que recibe el foco, cortando lo anterior, y al terminar imprime las marcas de latencia de cada evento (esqueleto andante, experimental).";
pub const HELP_SPEAK_FOCUS_EVENTS: &str = "termina después de decir este número de cambios de foco. sin esto corre hasta recibir una señal.";
pub const HELP_SPEAK_FOCUS_JSON: &str = "una línea json por dato, en vez de texto.";
pub const HELP_SPEAK_FOCUS_LATENCY: &str = "cuadros de `node.latency` que se piden a pipewire para el flujo de voz. por omisión 256 a 48 kHz.";
pub const HELP_SPEAK_FOCUS_LATENCY_BASE: &str = "frecuencia en que se expresa `node.latency` (cuadros/frecuencia). por omisión 48000, la del grafo; con `--latencia` y sin esto, la de la voz.";
pub const HELP_SPEAK_FOCUS_LEAD: &str = "muestras de voz vigente que se pueden tener escritas por delante del callback de audio; cero no pone límite. sin esto, unos dos ciclos del grafo (2048 cuadros a 48 kHz, llevados a la frecuencia de la voz).";

/// test notice: the loop starts the deliberate pause of `--stop-core-ms`. it goes to standard
/// error so that a script knows when to send the key.
pub const TYPE_PAUSE_CORE: &str = "pausa_nucleo";
pub const HELP_SPEAK_FOCUS_STOP_CORE: &str = "prueba de f08.050: el lazo duerme estos milisegundos una vez, después de la primera frase, para comprobar que el corte por tecla no depende del núcleo.";
pub const HELP_SPEAK_FOCUS_CPU_CORE: &str =
    "la CPU a la que se fijan los hilos de `--afinidad`. por omisión, la última CPU permitida.";
pub const HELP_SPEAK_FOCUS_AFFINITY: &str = "qué hilos comparten la CPU del núcleo, para despertarse entre ellos sin despertar otra CPU ociosa: `nucleo` fija el núcleo, el bus y la entrada; `con-voz` suma el trabajador de voz; `no` no fija ninguno, como antes de f11.029. el hilo de audio de pipewire nunca se fija.";
pub const HELP_SPEAK_FOCUS_PORTION: &str = "microsegundos de porción de CPU que piden el núcleo, el bus y la entrada (`sched_setattr`, Linux 6.12 o posterior): con una porción corta desalojan al hilo de otro proceso que ocupe su CPU al despertarse. por omisión 100; cero deja la del sistema.";
pub const HELP_SPEAK_FOCUS_ROTATION: &str = "microsegundos que el núcleo gira antes de dormir cuando hay voz en curso o una orden reciente. por omisión cero: duerme directo.";
/// Help for the diagnostic's capital letter style.
pub const HELP_SPEAK_FOCUS_CAPITALS: &str =
    "cómo se marca una mayúscula leída sola: `nada`, `tono` o `palabra`. por omisión nada.";
pub const HELP_SPEAK_FOCUS_WINDOW_ROTATION: &str =
    "milisegundos que una orden cuenta como actividad reciente para el giro. por omisión 50.";
/// The desktop did not raise the priority of the reader threads.
#[must_use]
pub const fn notice_priority_unavailable(language: SessionLanguage) -> &'static str {
    language.text(
        "aviso: el sistema no dio prioridad a los hilos del lector.",
        "warning: the system did not raise the reader's thread priority.",
    )
}
/// the CPU requested for the kernel is not among those allowed for the process.
pub const CPU_CORE_NO_ALLOWED: &str =
    "la CPU pedida para el núcleo no está entre las que el sistema permite a este proceso.";
pub const HELP_SPEAK_FOCUS_WITHOUT_PREWARMED: &str = "no precalienta el espejo al activarse una ventana: cada foco paga su primer lote. sirve para comparar contra el precalentado (f06.035).";
pub const HELP_SPEAK_FOCUS_CHUNK_ESPEAK: &str = "milisegundos del trozo de salida que se le piden a espeak al inicializar (`espeak_ng_InitializeOutput`), de 10 a 60. por omisión 60: un trozo más chico entrega el primer pcm antes pero hace más llamadas de retorno.";
pub const HELP_SPEAK_FOCUS_WITHOUT_TRIM: &str = "no recorta el silencio inicial de cada síntesis: por omisión se omiten en el hilo de voz las muestras exactamente cero del principio (unos 39 ms con espeak) y se conserva todo lo que sigue.";
pub const HELP_SPEAK_FOCUS_WITHOUT_TRIM_FINAL: &str = "no recorta el silencio final de cada síntesis: por omisión se omiten en el hilo de voz las muestras exactamente cero del final y queda solo la pausa de `--pausa-final-ms`. sirve para comparar.";
pub const HELP_SPEAK_FOCUS_PAUSE_FINAL: &str = "milisegundos de silencio que se conservan al final de cada síntesis cuando se recorta el silencio final. por omisión 0: se lleva toda la cola (unos 7 ms del motor) y el hueco de entrega del lazo ya separa las partes. súbelo si un motor futuro entrega una cola más larga.";
pub const HELP_SPEAK_FOCUS_PAUSE_MAXIMUM: &str = "milisegundos máximos de silencio dentro de una presentación, de 10 a 2000: acorta la pausa de cláusula que espeak deja en cada coma entre segmentos (unos 160 ms, por ejemplo entre el nombre, el rol y el estado) sin tocar las pausas cortas entre palabras. por omisión 60; con 2000 queda en la práctica la pausa natural de espeak.";

/// notice that the marks ring filled up and the figures may be skewed.
pub const NOTICE_MARKS_LOST: &str = "aviso: se perdieron marcas de latencia porque el anillo se llenó; las cifras de este recorrido pueden estar sesgadas.";

/// notice of defects in the run's audio. an audio cut is not averaged: it is corrected.
pub const NOTICE_CUTS_AUDIO: &str = "defecto: el callback de audio se quedó sin muestras en medio de una frase o llegó tarde; se oyó un hueco. un corte de audio es un defecto, no un dato estadístico.";

/// spoken notice at startup when the audio thread has no real-time priority.
pub const NOTICE_WITHOUT_TIME_REAL: &str =
    "Aviso: el audio no tiene tiempo real; la latencia puede subir.";

/// names of the scheduling policies of the callback thread, as the kernel reports them.
pub const POLICY_FIFO: &str = "fifo";
pub const POLICY_PER_TURNS: &str = "rr";
pub const POLICY_SHARED: &str = "other";
pub const POLICY_BATCHES: &str = "batch";
pub const POLICY_INACTIVE: &str = "idle";
pub const POLICY_UNKNOWN: &str = "desconocida";

/// the voice reported a null sampling rate.
pub const FREQUENCY_INVALIDATES: &str = "la voz informó una frecuencia de muestreo inválida";
/// the audio stream did not deliver its initial generation mark.
pub const WITHOUT_MARK_AUDIO: &str = "el flujo de audio no tiene una marca de generación vigente";

/// maximum bytes of the name that are spoken: a longer name is cut at a letter boundary.
pub const MAXIMUM_BYTES_NAME: usize = 200;

/// maximum bytes of a focus phrase: the name, the comma, the space, and the longest role. used to
/// reserve the buffer only once.
pub const CAPACITY_PHRASE_FOCUS: usize = 256;

/// bytes of the longest ancestor: the maximum spoken name, its comma, its longest role, the number
/// of children with its word, and the separator with what follows.
pub const MAXIMUM_BYTES_ANCESTOR: usize = MAXIMUM_BYTES_NAME + 64;

/// bytes of the first-phase buffer when it says ancestors before the object. the object's phrase
/// always has reserved at the end what [`CAPACITY_PHRASE_FOCUS`] asks for.
pub const CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS: usize = 1024;

/// separator between an ancestor and what follows in the first phase.
pub const SEPARATOR_ANCESTOR: &str = ". ";

/// the word for the number of children when there is only one.
pub const ELEMENT: &str = "elemento";

/// the word for the number of children when there is more than one.
pub const ELEMENTS: &str = "elementos";

/// writes to `destination` what is said when focus reaches an object: its name and then its role,
/// separated by a comma. without a name only the role is said, and an invalid role is not said.
/// does not clear the destination: the caller clears it beforehand. writes with [`fmt::Write`], so
/// it works with a [`TextFixed`](dominio::TextoFijo) without reserving memory.
///
/// # Errors
/// Propagates the writer's first error; a `TextFixed` never fails.
pub fn write_focus(
    destination: &mut impl fmt::Write,
    object_name: Option<&str>,
    role: Role,
    language: SessionLanguage,
) -> fmt::Result {
    let object_name = object_name.filter(|spoken_text| !spoken_text.is_empty());
    if let Some(spoken_text) = object_name {
        write_name(destination, spoken_text, language)?;
    }
    if role == Role::Invalid {
        return Ok(());
    }
    if object_name.is_some() {
        destination.write_str(", ")?;
    }
    destination.write_str(role_text(language, role))
}

/// Adds the new context of an object that changed parent.
///
/// # Errors
/// Propagates the writer's first error.
pub fn write_context_changed(
    destination: &mut impl fmt::Write,
    parent_node: &AccessibleObject<'_>,
    go_on: bool,
    language: SessionLanguage,
) -> fmt::Result {
    if parent_node.object_name.is_none_or(str::is_empty) && parent_node.role == Role::Invalid {
        return Ok(());
    }
    destination.write_str(if go_on {
        language.text(". En ", ". In ")
    } else {
        language.text("En ", "In ")
    })?;
    write_focus(
        destination,
        parent_node.object_name,
        parent_node.role,
        language,
    )
}

/// Presents the table data that changed in focus.
///
/// # Errors
/// Propagates the writer's first error.
pub fn write_change_table(
    destination: &mut impl fmt::Write,
    data_field: domain::FieldTable,
    spoken_text: &str,
    language: SessionLanguage,
) -> fmt::Result {
    use domain::FieldTable;
    let (spanish, english) = match data_field {
        FieldTable::Title => ("Título de tabla", "Table title"),
        FieldTable::Summary => ("Resumen de tabla", "Table summary"),
        FieldTable::HeaderRow => ("Encabezado de fila", "Row header"),
        FieldTable::HeaderColumn => ("Encabezado de columna", "Column header"),
        FieldTable::DescriptionRow => ("Descripción de fila", "Row description"),
        FieldTable::DescriptionColumn => ("Descripción de columna", "Column description"),
    };
    let name_prefix = language.text(spanish, english);
    write!(destination, "{name_prefix}, {spoken_text}")
}

/// writes an announced ancestor and the separator with what follows: «nombre, rol. ». the caller
/// decides which are announced with [`domain::must_announce_ancestor`].
///
/// # Errors
/// Propagates the writer's first error; a `TextFixed` never fails.
pub fn write_ancestor_focus(
    destination: &mut impl fmt::Write,
    object_name: Option<&str>,
    role: Role,
    language: SessionLanguage,
) -> fmt::Result {
    write_focus(destination, object_name, role, language)?;
    destination.write_str(SEPARATOR_ANCESTOR)
}

/// Writes the name and role of a modal ancestor.
///
/// # Errors
/// Propagates the writer's first error.
pub fn write_modal_ancestor(
    destination: &mut impl fmt::Write,
    object_name: Option<&str>,
    role: Role,
    language: SessionLanguage,
) -> fmt::Result {
    write_focus(destination, object_name, role, language)?;
    if let Some(label) =
        text_data_for_role_in(language, PresentationData::State(State::Modal), role)
    {
        write!(destination, ", {label}")?;
    }
    destination.write_str(SEPARATOR_ANCESTOR)
}

/// writes the number of children of a container with its word: «, un elemento» or «, 3 elementos».
/// without a known count it writes nothing: a number is not invented.
///
/// # Errors
/// Propagates the writer's first error; a `TextFixed` never fails.
fn write_amount_elements(
    destination: &mut impl fmt::Write,
    quantity: Option<u32>,
    language: SessionLanguage,
) -> fmt::Result {
    let Some(quantity) = quantity else {
        return Ok(());
    };
    destination.write_str(", ")?;
    let count = usize::try_from(quantity).map_err(|_| fmt::Error)?;
    crate::numbers::write_count(destination, count, false, language)?;
    destination.write_char(' ')?;
    destination.write_str(if quantity == 1 {
        language.text(ELEMENT, "item")
    } else {
        language.text(ELEMENTS, "items")
    })
}

/// writes an announced ancestor with the number of children, if the role carries it and it is
/// known: «lista, 3 elementos. ». the caller decides which are announced and which carry a count
/// ([`domain::must_announce_ancestor`] and [`domain::carries_amount_of_children`]).
///
/// # Errors
/// Propagates the writer's first error; a `TextFixed` never fails.
pub fn write_ancestor_with_amount(
    destination: &mut impl fmt::Write,
    object_name: Option<&str>,
    role: Role,
    quantity: Option<u32>,
    language: SessionLanguage,
) -> fmt::Result {
    write_focus(destination, object_name, role, language)?;
    write_amount_elements(destination, quantity, language)?;
    destination.write_str(SEPARATOR_ANCESTOR)
}

/// The name and role already announced in the first part of a focus change.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FocusParts {
    pub name: bool,
    pub role: bool,
    /// The states are old, so neither what they say nor what they lack is told.
    pub hides_states: bool,
}

impl FocusParts {
    pub const BOTH: Self = Self {
        name: true,
        role: true,
        hides_states: false,
    };
}

impl FocusParts {
    // What was already said, and what the user must not hear.
    const fn leaves_out(self, data_record: &PresentationData<'_>) -> bool {
        match data_record {
            PresentationData::Name(_) => self.name,
            PresentationData::Role(role) => self.role || matches!(role, Role::Invalid),
            PresentationData::State(_) | PresentationData::StateAbsent(_) => self.hides_states,
            _ => false,
        }
    }
}

/// writes to `destination` what the second phase of a focus adds: the position, the states and the
/// description, in presentation order, consuming the segments already joined. does not repeat the
/// name or the role if they were already said in the first phase. the data items are separated by
/// commas. does not clear the destination: the caller clears it beforehand.
///
/// # Errors
/// Propagates the writer's first error; a `TextFixed` never fails.
pub fn write_focus_continuation<W: fmt::Write, const N: usize>(
    destination: &mut W,
    segment_collection: &SegmentsPresentation<'_, N>,
    accessible_object: AccessibleObject<'_>,
    spoken: FocusParts,
    language: SessionLanguage,
) -> fmt::Result {
    let mut there_is_text = false;
    for data_record in segment_collection.iter() {
        if spoken.leaves_out(&data_record) {
            continue;
        }
        let Some(spoken_text) =
            text_data_for_role_in(language, data_record, accessible_object.role)
        else {
            continue;
        };
        if there_is_text {
            destination.write_str(", ")?;
        }
        write!(destination, "{spoken_text}")?;
        there_is_text = true;
    }
    Ok(())
}

/// Adds the logical level to the focus text.
///
/// # Errors
/// Propagates a writer format error.
pub fn write_level_tree<const N: usize>(
    destination: &mut domain::TextFixed<N>,
    tier: usize,
    language: SessionLanguage,
) -> fmt::Result {
    use fmt::Write as _;
    if !destination.is_empty() {
        destination.write_str(", ")?;
    }
    write!(destination, "{} {tier}", language.text("nivel", "level"))
}

// Spoken labels in the order used for object context.
const RELATIONS_OF_CONTEXT: &[(domain::Relation, &str, &str)] = &[
    (domain::Relation::ControlsTO, "controla", "controls"),
    (
        domain::Relation::ControlledPer,
        "controlado por",
        "controlled by",
    ),
    (
        domain::Relation::HelpPopupOf,
        "ayuda emergente de",
        "popup help for",
    ),
    (domain::Relation::DescriptionOf, "describe a", "describes"),
    (
        domain::Relation::HasDetailsIn,
        "tiene detalles en",
        "has details in",
    ),
    (
        domain::Relation::ProvidesDetailsTo,
        "aporta detalles a",
        "provides details for",
    ),
    (
        domain::Relation::IsMessageOfErrorOf,
        "es el mensaje de error de",
        "error message for",
    ),
    (
        domain::Relation::SubwindowOf,
        "subventana de",
        "subwindow of",
    ),
    (
        domain::Relation::Embeds,
        "contiene como elemento incrustado a",
        "embeds",
    ),
    (
        domain::Relation::EmbeddedPer,
        "incrustado en",
        "embedded in",
    ),
    (
        domain::Relation::PopupOf,
        "ventana emergente de",
        "popup for",
    ),
    (
        domain::Relation::WindowParentOf,
        "ventana principal de",
        "parent window of",
    ),
    (
        domain::Relation::ExtendedForm,
        "relación de la aplicación con",
        "application relation to",
    ),
];

/// Relations that the object report admits, in presentation order.
pub fn relations_of_context() -> impl Iterator<Item = domain::Relation> {
    RELATIONS_OF_CONTEXT
        .iter()
        .map(|&(relation, _, _)| relation)
}

/// Adds a relation to the object report.
///
/// # Errors
/// Propagates a writer format error.
pub fn write_relation_of_context<const N: usize>(
    destination: &mut domain::TextFixed<N>,
    relation: domain::Relation,
    object_name: &str,
    language: SessionLanguage,
) -> fmt::Result {
    use fmt::Write as _;
    let Some(&(_, spanish, english)) = RELATIONS_OF_CONTEXT
        .iter()
        .find(|&&(value_type, _, _)| value_type == relation)
    else {
        return Ok(());
    };
    if !destination.is_empty() {
        destination.write_str(", ")?;
    }
    write!(
        destination,
        "{} {object_name}",
        language.text(spanish, english)
    )
}

/// the name, or its first whole words and that there is more if it exceeds [`MAXIMUM_BYTES_NAME`].
pub(crate) fn write_name(
    destination: &mut impl fmt::Write,
    object_name: &str,
    language: SessionLanguage,
) -> fmt::Result {
    if object_name.len() <= MAXIMUM_BYTES_NAME {
        return destination.write_str(object_name);
    }
    let notice = name_cut(language);
    let end = object_name.floor_char_boundary(MAXIMUM_BYTES_NAME - notice.len());
    destination.write_str(whole_words(&object_name[..end]))?;
    destination.write_str(notice)
}

#[cfg(test)]
mod test_suite {
    use domain::{Attributes, ObjectId, State, StateSet};

    use super::*;

    fn accessible_object<'a>(
        object_name: Option<&'a str>,
        role: Role,
        details: Option<&'a str>,
    ) -> AccessibleObject<'a> {
        let mut states = StateSet::default();
        states.insert_item(State::Marked);
        // the test object is enabled: the absence of `sensible` is tested in estados.rs
        states.insert_item(State::Sensitive);
        AccessibleObject {
            id: ObjectId::new(1).unwrap(),
            role,
            states,
            object_name,
            details,
            parent_node: None,
            amount_children: Some(0),
            size_of_group: Some(10),
            index_in_parent: Some(2),
            attributes: Attributes::default(),
        }
    }

    fn continuation(
        accessible_object: AccessibleObject<'_>,
        said_name: bool,
        said_role: bool,
    ) -> String {
        let segment_collection =
            SegmentsPresentation::<{ domain::CAPACITY_SEGMENTS }>::populate(&[], accessible_object);
        let mut destination = String::new();
        write_focus_continuation(
            &mut destination,
            &segment_collection,
            accessible_object,
            FocusParts {
                name: said_name,
                role: said_role,
                hides_states: false,
            },
            SessionLanguage::Spanish,
        )
        .unwrap();
        destination
    }

    #[test]
    fn english_focus_preserves_app_text_and_localizes_each_segment() {
        let object = accessible_object(Some("Guardar"), Role::ElementOfList, Some("Descripción"));
        let segments = SegmentsPresentation::<{ domain::CAPACITY_SEGMENTS }>::populate(&[], object);
        let mut first = domain::TextFixed::<CAPACITY_PHRASE_FOCUS_WITH_ANCESTORS>::new();
        write_ancestor_with_amount(
            &mut first,
            None,
            Role::List,
            Some(3),
            SessionLanguage::English,
        )
        .unwrap();
        write_focus(
            &mut first,
            object.object_name,
            object.role,
            SessionLanguage::English,
        )
        .unwrap();
        assert_eq!(first.as_str(), "list, 3 items. Guardar, list item");

        let mut second = domain::TextFixed::<CAPACITY_PHRASE_FOCUS>::new();
        write_focus_continuation(
            &mut second,
            &segments,
            object,
            FocusParts::BOTH,
            SessionLanguage::English,
        )
        .unwrap();
        assert_eq!(second.as_str(), "checked, 3 of 10, Descripción");
        // old states say nothing, neither by being there nor by being missing
        for role in [Role::ElementOfList, Role::CheckboxOfVerification] {
            second.clear();
            let object = AccessibleObject { role, ..object };
            let segments =
                SegmentsPresentation::<{ domain::CAPACITY_SEGMENTS }>::populate(&[], object);
            let spoken = FocusParts {
                hides_states: true,
                ..FocusParts::BOTH
            };
            let language = SessionLanguage::English;
            write_focus_continuation(&mut second, &segments, object, spoken, language).unwrap();
            assert!(second.as_str().ends_with("Descripción"));
            assert!(!second.as_str().contains("checked"), "{role:?}");
        }
    }

    #[test]
    fn continuation_adds_position_state_and_description_without_repeating_speech() {
        let spoken_text = continuation(
            accessible_object(
                Some("Guardar"),
                Role::ElementOfList,
                Some("conserva el documento"),
            ),
            true,
            true,
        );
        assert_eq!(spoken_text, "marcado, tres de diez, conserva el documento");
    }

    #[test]
    fn continuation_reports_name_and_role_when_missing() {
        let spoken_text = continuation(
            accessible_object(Some("Guardar"), Role::ControlButton, None),
            false,
            false,
        );
        assert_eq!(spoken_text, "Guardar, botón, marcado");
    }

    #[test]
    fn continuation_without_data_is_empty() {
        let mut blank = accessible_object(None, Role::Invalid, None);
        blank.states = StateSet::default();
        blank.index_in_parent = None;
        blank.size_of_group = None;
        assert_eq!(continuation(blank, true, true), "");
    }

    fn phrase(object_name: Option<&str>, role: Role) -> String {
        let mut destination = String::with_capacity(CAPACITY_PHRASE_FOCUS);
        write_focus(
            &mut destination,
            object_name,
            role,
            SessionLanguage::Spanish,
        )
        .unwrap();
        destination
    }

    #[test]
    fn announces_name_then_role() {
        assert_eq!(
            phrase(Some("Aceptar"), Role::ControlButton),
            "Aceptar, botón"
        );
    }

    #[test]
    fn without_name_announces_only_role() {
        assert_eq!(phrase(None, Role::ControlButton), "botón");
        assert_eq!(phrase(Some(""), Role::ControlButton), "botón");
    }

    #[test]
    fn invalid_role_is_not_announced() {
        assert_eq!(phrase(Some("Aceptar"), Role::Invalid), "Aceptar");
        assert_eq!(phrase(None, Role::Invalid), "");
    }

    #[test]
    fn a_long_name_says_that_there_is_more() {
        let whole = "ñ".repeat(MAXIMUM_BYTES_NAME / 2);
        let role = Role::ControlButton;
        assert_eq!(phrase(Some(&whole), role), format!("{whole}, botón"));
        for (long, letter) in [
            ("ñ".repeat(150), 'ñ'),
            (format!("{} cancelar", "a".repeat(197)), 'a'),
        ] {
            let said = phrase(Some(&long), role);
            let name = said.strip_suffix(", hay más texto, botón").unwrap();
            assert!(name.len() > 150 && name.chars().all(|other| other == letter));
            assert!(said.len() <= CAPACITY_PHRASE_FOCUS);
        }
        // the number crosses the limit of both languages, and is left out whole
        let start = "abcd ".repeat(35);
        let long = format!("{start}1234567890123456 cancelar ahora");
        for (language, end) in [
            (SessionLanguage::Spanish, ", hay más texto, botón"),
            (SessionLanguage::English, ", there is more text, button"),
        ] {
            let mut said = String::new();
            write_focus(&mut said, Some(&long), role, language).unwrap();
            assert_eq!(said, format!("{}{end}", start.trim_end()));
        }
    }

    #[test]
    fn ancestors_are_spoken_before_object_and_separated_by_periods() {
        let mut destination = String::new();
        write_ancestor_focus(
            &mut destination,
            Some("Ventana uno"),
            Role::Pane,
            SessionLanguage::Spanish,
        )
        .unwrap();
        write_ancestor_focus(
            &mut destination,
            Some("Opciones"),
            Role::ObjectGroup,
            SessionLanguage::Spanish,
        )
        .unwrap();
        write_ancestor_focus(&mut destination, None, Role::List, SessionLanguage::Spanish).unwrap();
        write_focus(
            &mut destination,
            Some("Nombre del archivo"),
            Role::ElementOfList,
            SessionLanguage::Spanish,
        )
        .unwrap();
        assert_eq!(
            destination,
            "Ventana uno, ventana. Opciones, grupo. lista. Nombre del archivo, elemento de lista"
        );
    }

    #[test]
    fn ancestor_with_several_children_says_the_plural() {
        let mut destination = String::new();
        write_ancestor_with_amount(
            &mut destination,
            None,
            Role::List,
            Some(3),
            SessionLanguage::Spanish,
        )
        .unwrap();
        write_focus(
            &mut destination,
            Some("primera"),
            Role::ElementOfList,
            SessionLanguage::Spanish,
        )
        .unwrap();
        assert_eq!(
            destination,
            "lista, 3 elementos. primera, elemento de lista"
        );
    }

    #[test]
    fn ancestor_with_one_child_says_the_singular() {
        let mut one = String::new();
        write_ancestor_with_amount(
            &mut one,
            Some("Opciones"),
            Role::Tree,
            Some(1),
            SessionLanguage::Spanish,
        )
        .unwrap();
        assert_eq!(one, "Opciones, árbol, un elemento. ");
    }

    #[test]
    fn ancestor_with_an_unknown_count_says_no_number() {
        let mut bare = String::new();
        write_ancestor_with_amount(&mut bare, None, Role::Grid, None, SessionLanguage::Spanish)
            .unwrap();
        assert_eq!(bare, "tabla. ");
    }

    #[test]
    fn ancestor_without_children_says_zero() {
        let mut blank = String::new();
        write_ancestor_with_amount(
            &mut blank,
            None,
            Role::Menu,
            Some(0),
            SessionLanguage::Spanish,
        )
        .unwrap();
        assert_eq!(blank, "menú, 0 elementos. ");
    }

    #[test]
    fn reusing_destination_does_not_increase_its_capacity() {
        let mut destination = String::with_capacity(CAPACITY_PHRASE_FOCUS);
        let buffer_capacity = destination.capacity();
        let length = "a".repeat(MAXIMUM_BYTES_NAME * 2);
        write_focus(
            &mut destination,
            Some(&length),
            Role::ButtonOfToggle,
            SessionLanguage::Spanish,
        )
        .unwrap();
        destination.clear();
        write_focus(
            &mut destination,
            Some("Aceptar"),
            Role::ControlButton,
            SessionLanguage::Spanish,
        )
        .unwrap();
        assert_eq!(destination.capacity(), buffer_capacity);
        assert_eq!(destination, "Aceptar, botón");
    }
}
