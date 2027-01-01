//! Spanish help of `blindtext diagnostics` and of the options of its `events` and `tree`.

pub const HELP_DIAGNOSTICS: &str = "herramientas para ver qué pasa por dentro.";
/// Help for `--json` in the commands that print a line for each datum.
pub const HELP_JSON: &str = "una línea json por dato, en vez de texto.";

pub const HELP_EVENTS: &str = "imprime los eventos reales del bus de accesibilidad, uno por línea.";
pub const HELP_EVENTS_JSON: &str = "una línea json por evento, en vez de texto.";
pub const HELP_EVENTS_SECONDS: &str =
    "termina solo después de estos segundos; sin esta opción sigue hasta recibir una señal.";
pub const HELP_REREGISTER: &str = "vuelve a registrar los eventos N segundos después de empezar, para probar si at-spi entrega las propiedades a las aplicaciones que ya estaban abiertas.";

pub const HELP_TREE: &str =
    "arma el espejo local del árbol de cada aplicación y lo vuelca al terminar.";
pub const HELP_TREE_SECONDS: &str =
    "segundos durante los que se aplican eventos al espejo antes de volcarlo.";
pub const HELP_TREE_MAXIMUM: &str =
    "objetos que se vuelcan por aplicación; con cero se vuelcan solo los resúmenes.";
pub const HELP_TREE_FOCUS: &str =
    "hace el lote de foco de cada objeto que recibe el foco y cuenta los viajes.";
pub const HELP_SIMULATE_FOCUS: &str = "hace el lote de foco de N objetos enfocables, habilitados y en pantalla por aplicación, como si recibieran el foco dos veces: la primera cuesta viajes y la segunda debería costar cero.";
pub const HELP_UNKNOWN_BATCH: &str = "hace el lote de foco de los primeros N objetos que nombra un evento y que el espejo no conoce, como un primer foco en algo que la caché no trajo.";
pub const HELP_FOCUS_DELAY: &str = "espera estos segundos aplicando eventos antes de simular el foco, para poder congelar una aplicación desde afuera y comprobar que el lote vence sin frenar al lector.";
pub const HELP_ROUND_TRIPS: &str = "mide N viajes de ida y vuelta a una aplicación con conexión directa, por la directa y por el bus.";
pub const HELP_NO_DIRECT: &str = "no abre conexiones directas, igual que ATSPI_DISABLE_P2P=1.";
pub const HELP_OBJECT_LIMIT: &str =
    "objetos por aplicación que guarda el espejo antes de expulsar los menos usados.";
pub const HELP_ARENA_LIMIT: &str =
    "bytes de texto por aplicación que guarda el espejo antes de compactar y expulsar.";

/// The voice of `diagnostics speak-focus`, which does not look at the preferences.
pub const HELP_MEASURED_VOICE: &str = "Voz que se mide: `espeak`, `daniela`, `mixta` (eSpeak al navegar y Daniela en Decir todo) o `rhvoice` (Mateo). Sin esta opción se mide eSpeak, aunque haya otra guardada en las preferencias.";
