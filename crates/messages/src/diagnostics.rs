//! Texts for the diagnostic command.

#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::error::Error;

use domain::State;

pub mod help;

/// Warn that the desktop did not let the reader receive its shortcuts, or that it was updated.
#[must_use]
pub const fn shortcuts_unavailable(
    desktop_updated: bool,
    language: crate::language::SessionLanguage,
) -> &'static str {
    if desktop_updated {
        return language.text(
            "El escritorio se actualizó. Cerrá la sesión para recuperar los atajos del lector.",
            "The desktop was updated. Log out to get the reader shortcuts back.",
        );
    }
    language.text(
        "Los atajos del lector no están disponibles en este escritorio.",
        "The reader shortcuts are not available on this desktop.",
    )
}

/// Warn before diagnostic speech can expose private text.
#[must_use]
pub const fn recording_notice(language: crate::language::SessionLanguage) -> &'static str {
    language.text(
        "Modo de depuración. Se registran las frases.",
        "Debug mode. Spoken phrases are being logged.",
    )
}

pub const TYPE_BUS: &str = "bus";
pub const TYPE_STATE: &str = "estado";
pub const TYPE_APPLICATION: &str = "aplicacion";
pub const TYPE_RECORD: &str = "registro";
pub const TYPE_EVENT: &str = "evento";
pub const TYPE_REREGISTRATION: &str = "reregistro";
pub const TYPE_END: &str = "fin";
pub const TYPE_MIRROR: &str = "espejo";
pub const TYPE_TIME_HANDLER: &str = "tiempo_manejador";
pub const HANDLER_ADDITION: &str = "alta_aplicacion";
pub const HANDLER_REMOVAL: &str = "baja_aplicacion";
pub const HANDLER_RECORD: &str = "recuperar_registro";
pub const HANDLER_CACHE_LIST: &str = "cache_lista";
pub const HANDLER_MIRROR: &str = "aplicar_al_espejo";
pub const HANDLER_FILTER: &str = "filtrar_senal";
pub const HANDLER_INCORPORATION: &str = "incorporar_aplicacion";
pub const HANDLER_RELOAD: &str = "recargar_cache";
pub const HANDLER_RECOVERY: &str = "avanzar_registro";
pub const TYPE_MIRROR_APPLICATION: &str = "espejo_aplicacion";
pub const TYPE_OBJECT: &str = "objeto";
pub const TYPE_BATCH: &str = "lote";
pub const NO_BATCH_ANSWERED: &str = "ningún lote tuvo respuesta";
pub const TYPE_ROUND_TRIPS: &str = "viajes";
pub const TYPE_SLOW: &str = "aplicacion_lenta";
pub const TYPE_SERVICE: &str = "servicio";
pub const TYPE_BUS_LOST: &str = "bus_perdido";
pub const TYPE_BUS_RECONNECTED: &str = "bus_reconectado";
pub const TYPE_PROCESS: &str = "proceso";
pub const TYPE_DEREGISTRATION: &str = "desregistro";
pub const TYPE_NODE: &str = "nodo";
pub const TYPE_TRAVERSAL: &str = "recorrido";
pub const TYPE_COMPARISON: &str = "comparacion";
pub const TYPE_FOCUS: &str = "foco";
pub const TYPE_FOCUS_ROLE: &str = "rol";
pub const TYPE_FOCUS_NAME: &str = "nombre";
pub const TYPE_FOCUS_DESCRIPTION: &str = "descripcion";
pub const TYPE_FOCUS_POSITION: &str = "posicion";
pub const TYPE_FOCUS_SIZE_WINDOW: &str = "tamano_ventana";
pub const TYPE_FOCUS_CENTER_COVERED: &str = "centro_foco_cubierto";
pub const TYPE_FOCUS_STATE: &str = "estado";
pub const TYPE_FOCUS_INTERFACE: &str = "interfaz";
pub const TYPE_FOCUS_ATTRIBUTE: &str = "atributo";
pub const TYPE_FOCUS_ANCESTOR: &str = "ancestro";

pub const SOURCE_ENVIRONMENT: &str = "entorno";
pub const SOURCE_SESSION: &str = "bus de sesion";

/// Help for `blindtext diagnostics focus`.
pub const HELP_FOCUS: &str = "imprime el objeto que tiene el foco: aplicación, rol, nombre, descripción, estados, interfaces, atributos y los ancestros hasta la aplicación, un dato por línea.";
/// Help for `--seconds` in `diagnostics focus`.
pub const HELP_FOCUS_SECONDS: &str =
    "segundos que se aplican eventos al espejo antes de buscar el foco.";
/// Help for `--json` in `diagnostics focus`.
pub const HELP_FOCUS_JSON: &str = "una línea json por dato, en vez de texto.";

/// Help for `--live` in `diagnostics tree`.
pub const HELP_LIVE: &str = "recorre además el árbol vivo de cada aplicación con GetChildren, un nodo por línea con su nivel, y lo compara con el espejo.";
/// Help for `--depth` in `diagnostics tree`.
pub const HELP_DEPTH: &str = "nivel más profundo que se lee con --vivo; la raíz es el nivel cero.";
/// Help for `--node-limit` in `diagnostics tree`.
pub const HELP_LIMIT_NODES: &str = "nodos que se leen como máximo por aplicación con --vivo.";

/// The mirror has no object with focus.
pub const WITHOUT_FOCUS: &str = "ningún objeto tiene el foco; poné el foco en una aplicación y repetí el comando, o subí --segundos si la aplicación abrió hace poco";

/// Name of a state bit this version does not yet know.
#[must_use]
pub fn state_unknown(item_index: u32) -> String {
    format!("desconocido_{item_index}")
}

/// States that at-spi defines today.
const STATE_COUNT: usize = State::OnlyReading.item_index() as usize + 1;

/// One lowercase word for each state, without spaces.
const STATE_WORDS: [(State, &str); STATE_COUNT] = [
    (State::Invalid, "invalido"),
    (State::ActiveState, "activo"),
    (State::Armed, "armado"),
    (State::Busy, "ocupado"),
    (State::Marked, "marcado"),
    (State::Collapsed, "contraido"),
    (State::Obsolete, "obsoleto"),
    (State::Editable, "editable"),
    (State::EnabledState, "habilitado"),
    (State::Expandable, "expandible"),
    (State::ExpandedState, "expandido"),
    (State::Focusable, "enfocable"),
    (State::Focused, "enfocado"),
    (State::HasHelpPopup, "tiene_ayuda_emergente"),
    (State::Horizontal, "horizontal"),
    (State::Minimized, "minimizado"),
    (State::Modal, "modal"),
    (State::SeveralLines, "varias_lineas"),
    (State::SelectionMultiple, "seleccion_multiple"),
    (State::Opaque, "opaco"),
    (State::Pressed, "presionado"),
    (State::Resizable, "redimensionable"),
    (State::Selectable, "seleccionable"),
    (State::Picked, "seleccionado"),
    (State::Sensitive, "sensible"),
    (State::VisibleInScreen, "visible_en_pantalla"),
    (State::ALine, "una_linea"),
    (State::Stale, "desactualizado"),
    (State::Transient, "transitorio"),
    (State::Vertical, "vertical"),
    (State::Visible, "visible"),
    (State::ManagesDescendants, "gestiona_descendientes"),
    (State::Indeterminate, "indeterminado"),
    (State::Mandatory, "obligatorio"),
    (State::Truncated, "truncado"),
    (State::Animated, "animado"),
    (State::InputInvalidates, "entrada_invalida"),
    (State::AllowsAutocomplete, "admite_autocompletado"),
    (State::TextSelectable, "texto_seleccionable"),
    (State::Defaulted, "predeterminado"),
    (State::Visited, "visitado"),
    (State::Verifiable, "verificable"),
    (State::HasMenuPopup, "tiene_menu_emergente"),
    (State::OnlyReading, "solo_lectura"),
];

/// The words by state number. A state without one, or with two, does not compile.
const WORD_BY_NUMBER: [&str; STATE_COUNT] = {
    let mut words = [""; STATE_COUNT];
    let mut entry = 0;
    while entry < STATE_COUNT {
        let (state, word) = STATE_WORDS[entry];
        let number = state.item_index() as usize;
        assert!(words[number].is_empty() && !word.is_empty());
        words[number] = word;
        entry += 1;
    }
    words
};

/// Name of a state for the diagnostic dumps: one lowercase word, no spaces.
#[must_use]
pub const fn name_state(state: State) -> &'static str {
    WORD_BY_NUMBER[state.item_index() as usize]
}

/// Error that stops the command.
#[must_use]
pub fn error_fatal(error: &dyn Error) -> String {
    format!("error: {error}")
}

/// A figure of the memory that the system did not give.
#[must_use]
pub fn unreadable_memory(field: &str) -> String {
    format!("no se pudo leer la memoria del proceso: falta {field}")
}

/// A time in seconds that the clock cannot tell.
#[cfg(target_os = "linux")]
pub const LIMIT_TOO_FAR: &str = "los segundos pedidos son demasiados";

#[cfg(not(target_os = "linux"))]
pub const ONLY_LINUX: &str = "este comando solo funciona en linux";

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn all_states_have_unique_names_without_spaces() {
        let mut seen_items: Vec<&str> = Vec::new();
        for number in 0..64 {
            let Some(current_status) = State::from_value(number) else {
                continue;
            };
            let object_name = name_state(current_status);
            assert!(
                !object_name.is_empty() && !object_name.contains(' '),
                "{object_name}"
            );
            assert!(
                !seen_items.contains(&object_name),
                "repetido: {object_name}"
            );
            seen_items.push(object_name);
        }
        assert_eq!(seen_items.len(), 44);
        assert_eq!(name_state(State::Focused), "enfocado");
    }
}
