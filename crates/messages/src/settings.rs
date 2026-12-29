//! Texts of `blindtext diagnostics settings` and of the options that touch gsettings.

use domain::ReasonOmission;

/// Output line types.
pub const TYPE_SETTING: &str = "ajuste";
pub const TYPE_SETTING_CHANGE: &str = "ajuste_cambio";
pub const TYPE_SETTING_OMITTED: &str = "ajuste_omitido";
pub const TYPE_SETTING_RESTORED: &str = "ajuste_restaurado";

/// Results of restoring a key.
pub const RESTORED: &str = "restaurada";
pub const CHANGED_PER_OTHER: &str = "cambiada_por_otro";
pub const FAILURE_TO_THE_RESTORE: &str = "fallo";

/// Value of a key that could not be read.
pub const WITHOUT_VALUE: &str = "ilegible";

/// End of a query that could not read every key.
pub const UNREADABLE_SETTINGS: &str = "no se pudieron leer todas las claves de accesibilidad";

pub const HELP_SETTINGS: &str = "lee y, si se pide, escribe las claves de gsettings que anuncian la accesibilidad (toolkit-accessibility y screen-reader-enabled); al terminar las devuelve a su valor anterior.";
pub const HELP_TOOLKIT: &str = "pone en verdadero toolkit-accessibility (sistemas viejos: sin esta clave los toolkits no activan su puente).";
pub const HELP_READER: &str = "pone en verdadero screen-reader-enabled. GNOME arranca orca con esta clave: no se escribe si orca tiene autoarranque activo, salvo con --aun-con-orca.";
pub const HELP_EVEN_WITH_ORCA: &str =
    "permite escribir screen-reader-enabled aunque orca arranque solo con esa clave.";
pub const HELP_PRESERVE: &str = "deja las claves escritas al terminar, en vez de restaurarlas.";
pub const HELP_SECONDS_SETTINGS: &str =
    "segundos que se mantienen las claves escritas antes de restaurarlas.";
pub const HELP_ACTIVATE_TOOLKIT: &str = "antes de conectar, pone en verdadero toolkit-accessibility; al terminar normalmente lo restaura, salvo con --conservar-ajustes.";
pub const HELP_PRESERVE_SETTINGS: &str =
    "no restaura al terminar las claves que escribió --activar-toolkit.";

/// Stable identifier of the reason, for machine output.
#[must_use]
pub const fn name_reason_omission(reason_code: ReasonOmission) -> &'static str {
    match reason_code {
        ReasonOmission::AlreadyActive => "ya_activo",
        ReasonOmission::NoCouldRead => "no_se_pudo_leer",
        ReasonOmission::OrcaWouldLaunch => "orca_se_lanzaria",
    }
}

/// Phrase for the person reading the output.
#[must_use]
pub const fn text_reason_omission(reason_code: ReasonOmission) -> &'static str {
    match reason_code {
        ReasonOmission::AlreadyActive => "ya estaba activa",
        ReasonOmission::NoCouldRead => "no se pudo leer la clave, no se escribe",
        ReasonOmission::OrcaWouldLaunch => {
            "orca arrancaría con esta clave; use --aun-con-orca para escribirla igual"
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn each_reason_has_distinct_name_and_phrase() {
        let reasons = [
            ReasonOmission::AlreadyActive,
            ReasonOmission::NoCouldRead,
            ReasonOmission::OrcaWouldLaunch,
        ];
        for (i, a) in reasons.iter().enumerate() {
            assert!(!name_reason_omission(*a).contains(' '));
            for b in &reasons[i + 1..] {
                assert_ne!(name_reason_omission(*a), name_reason_omission(*b));
                assert_ne!(text_reason_omission(*a), text_reason_omission(*b));
            }
        }
    }
}
