//! joins the file names with the phrases of `mensajes::configuracion`.

use domain::{PreferenceKey, Preferences};
use infrastructure_config::{
    AcceptedValues, NoticeConfiguration, Origin, PreferencesRead, admitted_items, key_name,
    text_value,
};
use messages::{
    configuration::{ConfigIssues, ConfigMessages, SettingMessages},
    language::SessionLanguage,
};

/// which values the key accepts, as a phrase without a final full stop.
#[must_use]
pub fn rule(language: SessionLanguage, keycode: PreferenceKey) -> String {
    let messages = SettingMessages(language);
    let object_name = key_name(keycode);
    match admitted_items(keycode) {
        AcceptedValues::ValueRange { minimum, greatest } => {
            messages.range_rule(object_name, minimum, greatest)
        }
        AcceptedValues::Names(names) => messages.names_rule(object_name, names),
        AcceptedValues::NamesOrVoice(names) => {
            messages.names_rule(object_name, &with_voice(language, names))
        }
    }
}

/// the phrase of a file notice.
#[must_use]
pub fn warning(language: SessionLanguage, notice: &NoticeConfiguration) -> String {
    let messages = ConfigIssues(language);
    match notice {
        NoticeConfiguration::NoRead(error) => messages.read_warning(*error),
        NoticeConfiguration::Syntax { text_line } => messages.syntax_warning(*text_line),
        NoticeConfiguration::KeyUnknown(object_name) => messages.unknown_key_warning(object_name),
        NoticeConfiguration::ValueInvalid(keycode) => {
            messages.invalid_value_warning(&rule(language, *keycode))
        }
    }
}

/// the `config ver` line of a key.
#[must_use]
pub fn show_line(
    language: SessionLanguage,
    read_items: &PreferencesRead,
    keycode: PreferenceKey,
) -> String {
    let messages = ConfigMessages::new(language);
    let object_name = key_name(keycode);
    let input_value = text_value(read_items.preferences().input_value(keycode));
    match read_items.origin_state(keycode) {
        Origin::FileRecord => messages.file_value(object_name, &input_value),
        Origin::PerOmission => messages.default_value(object_name, &input_value),
    }
}

/// the `config lista` line of a key.
#[must_use]
pub fn list_line(language: SessionLanguage, keycode: PreferenceKey) -> String {
    let messages = SettingMessages(language);
    let object_name = key_name(keycode);
    let omission = text_value(Preferences::default().input_value(keycode));
    match admitted_items(keycode) {
        AcceptedValues::ValueRange { minimum, greatest } => {
            messages.key_with_range(keycode, object_name, (minimum, greatest), &omission)
        }
        AcceptedValues::Names(names) => {
            messages.key_with_names(keycode, object_name, names, &omission)
        }
        AcceptedValues::NamesOrVoice(names) => messages.key_with_names(
            keycode,
            object_name,
            &with_voice(language, names),
            &omission,
        ),
    }
}

// The names and, at the end, how to name any other voice.
fn with_voice(language: SessionLanguage, names: &[&'static str]) -> Vec<&'static str> {
    let another = messages::voices::name_of_another(language);
    names.iter().copied().chain([another]).collect()
}

#[cfg(test)]
mod test_suite {
    use infrastructure_config::extract_text;

    use super::*;

    const SPANISH: SessionLanguage = SessionLanguage::Spanish;
    const ENGLISH: SessionLanguage = SessionLanguage::English;

    #[test]
    fn show_reports_value_and_source() {
        let read_items = extract_text("pausa-maxima-ms = 80\n");
        assert_eq!(
            show_line(SPANISH, &read_items, PreferenceKey::PauseMaximum),
            "maximum-pause-ms vale 80, del archivo."
        );
        assert_eq!(
            show_line(SPANISH, &read_items, PreferenceKey::Echo),
            "echo vale confirmado, por omisión."
        );
    }

    #[test]
    fn english_preserves_setting_keys_and_names_in_show_and_list() {
        let read_items = extract_text("pausa-maxima-ms = 80\n");
        assert_eq!(
            show_line(ENGLISH, &read_items, PreferenceKey::PauseMaximum),
            "maximum-pause-ms is 80, from the file."
        );
        assert!(list_line(ENGLISH, PreferenceKey::Echo).ends_with(
            "Accepts inmediato, confirmado, palabra, oracion or no. Default confirmado."
        ));
    }

    #[test]
    fn list_reports_range_and_default() {
        assert_eq!(
            list_line(SPANISH, PreferenceKey::PauseFinal),
            "final-pause-ms. Silencio que queda al final de cada frase, en milisegundos. De 0 a 2000. Por omisión 0."
        );
        assert!(list_line(SPANISH, PreferenceKey::Echo).ends_with(
            "Puede ser inmediato, confirmado, palabra, oracion o no. Por omisión confirmado."
        ));
    }

    #[test]
    fn invalid_value_reports_which_rule_failed() {
        let read_items = extract_text("pausa-maxima-ms = 3\n");
        let texts: Vec<String> = read_items
            .alerts()
            .iter()
            .map(|issue| warning(SPANISH, issue))
            .collect();
        assert_eq!(
            texts,
            [
                "maximum-pause-ms tiene que ser un número entero de 10 a 2000. Se usa el valor por omisión."
            ]
        );
    }
}
