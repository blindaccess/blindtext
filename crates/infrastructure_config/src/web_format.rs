//! File values of the web settings.

use domain::{WebKey, WebModeNotice, WebValue};

use crate::value_format::{AcceptedValues, NAMES_ACTIVATION, name_activation};

/// The names of the notices of the mode, in the order of [`WebModeNotice::ALL`].
const NAMES_NOTICE: [&str; 3] = [
    notice_name(WebModeNotice::ALL[0]),
    notice_name(WebModeNotice::ALL[1]),
    notice_name(WebModeNotice::ALL[2]),
];

// The file name of a notice of the mode.
const fn notice_name(notice: WebModeNotice) -> &'static str {
    match notice {
        WebModeNotice::Nothing => "nada",
        WebModeNotice::Tone => "tono",
        WebModeNotice::Word => "palabra",
    }
}

// The values that a setting accepts.
pub(crate) const fn web_accepted(key: WebKey) -> AcceptedValues {
    match key {
        WebKey::SayAllOnLoad => AcceptedValues::Names(&NAMES_ACTIVATION),
        WebKey::ModeNotice => AcceptedValues::Names(&NAMES_NOTICE),
    }
}

// The value of a name, or `None` if the setting does not accept it.
pub(crate) fn web_by_name(key: WebKey, name: &str) -> Option<WebValue> {
    match key {
        WebKey::SayAllOnLoad => [true, false]
            .into_iter()
            .find(|activate| name_activation(*activate) == name)
            .map(WebValue::SayAllOnLoad),
        WebKey::ModeNotice => WebModeNotice::ALL
            .into_iter()
            .find(|notice| notice_name(*notice) == name)
            .map(WebValue::ModeNotice),
    }
}

// The name of a value.
pub(crate) const fn web_name(value: WebValue) -> &'static str {
    match value {
        WebValue::SayAllOnLoad(activate) => name_activation(activate),
        WebValue::ModeNotice(notice) => notice_name(notice),
    }
}
