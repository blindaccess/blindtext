//! `blindtext diagnostico ajustes` and the support for `--activar-toolkit` in other commands:
//! reading, raising and restoring `toolkit-accessibility` and `screen-reader-enabled` (f04.005,
//! f04.006).
//!
//! the rule for what to write is in `dominio` (d28) and the flow is in `aplicacion`; here only the
//! adapters are assembled and printed. nothing is written unless requested: by default the command
//! only reads.

use std::error::Error;
use std::io::{self, Write};
use std::thread;
use std::time::Duration;

use application_layer::{
    BackupSettings, ResultRestoration, SettingsAccessibility, SettingsSession,
};
use domain::{KeySetting, ReasonOmission, RequestSettings};
use infrastructure_system::{AutostartOrcaXdg, ExecutorProcess, SettingsGsettings};
use messages::settings as texts;

use crate::diagnostics::text_line::{Data, Format, assemble};
use crate::order::AccessibilitySettingsOptions;

type Outcome = Result<(), Box<dyn Error>>;

const KEYS: [KeySetting; 2] = [
    KeySetting::ToolkitAccessibility,
    KeySetting::ScreenReaderEnabled,
];

type Case<'a> = SettingsAccessibility<'a, SettingsGsettings<ExecutorProcess>, AutostartOrcaXdg>;

/// what is needed to work with gsettings and the orca autostart entry.
pub struct Adapters {
    settings: SettingsGsettings<ExecutorProcess>,
    orca: AutostartOrcaXdg,
}

impl Adapters {
    #[must_use]
    pub fn of_environment() -> Self {
        Self {
            settings: SettingsGsettings::default(),
            orca: AutostartOrcaXdg::of_environment(),
        }
    }

    fn use_case(&self) -> Case<'_> {
        SettingsAccessibility::new_item(&self.settings, &self.orca)
    }
}

// Write one line. Whoever reads the output may have left.
fn print_output(
    output: &mut impl Write,
    value_format: Format,
    value_type: &str,
    data_fields: &[(&str, Data)],
) -> io::Result<()> {
    writeln!(
        output,
        "{}",
        assemble(value_format, value_type, data_fields)
    )
}

/// one line per key with its current value and the stage at which it is read. tells whether every
/// one could be read.
fn print_values(adapters: &Adapters, value_format: Format, stage: &str) -> io::Result<bool> {
    let mut is_whole = true;
    for keycode in KEYS {
        let read = adapters.settings.read_from(keycode);
        is_whole &= read.is_ok();
        let input_value = read.map_or_else(|_| Data::from(texts::WITHOUT_VALUE), Data::from);
        print_output(
            &mut io::stdout(),
            value_format,
            texts::TYPE_SETTING,
            &[
                ("etapa", stage.into()),
                ("esquema", keycode.schema().into()),
                ("clave", keycode.keycode().into()),
                ("valor", input_value),
            ],
        )?;
    }
    Ok(is_whole)
}

/// Applies what was asked, tells it, does the work that needs it and gives each key its value
/// back, also when the work or the output fails. Nothing goes back if the user keeps the settings.
///
/// # Errors
/// The first of a write that was refused, the work and the way back.
pub fn with_settings(
    adapters: &Adapters,
    (command_request, preserves): (RequestSettings, bool),
    value_format: Format,
    work: impl FnOnce(&BackupSettings) -> Outcome,
) -> Outcome {
    let reserve = match adapters.use_case().prepare(command_request) {
        Ok(reserve) => reserve,
        Err(failed) => {
            let told = print_restored(&mut io::stdout(), &failed.restored, value_format);
            return Err(told.err().map_or_else(|| failed.error.into(), Into::into));
        }
    };
    let outcome = print_changes(&mut io::stdout(), &reserve, value_format)
        .map_err(Into::into)
        .and_then(|()| work(&reserve));
    if preserves {
        return outcome;
    }
    let restored = adapters.use_case().restore(&reserve);
    let told = print_restored(&mut io::stdout(), &restored, value_format);
    outcome
        .and(first_failure(&restored))
        .and(told.map_err(Into::into))
}

// Say what was written and what was left as it was.
fn print_changes(
    output: &mut impl Write,
    reserve: &BackupSettings,
    value_format: Format,
) -> io::Result<()> {
    for change_event in &reserve.changes {
        print_output(
            output,
            value_format,
            texts::TYPE_SETTING_CHANGE,
            &[
                ("clave", change_event.keycode.keycode().into()),
                ("anterior", change_event.previous.into()),
                ("nuevo", change_event.new_item.into()),
            ],
        )?;
    }
    for (keycode, reason_code) in &reserve.skipped_items {
        print_output(
            output,
            value_format,
            texts::TYPE_SETTING_OMITTED,
            &[
                ("clave", keycode.keycode().into()),
                ("motivo", texts::name_reason_omission(*reason_code).into()),
                ("detalle", texts::text_reason_omission(*reason_code).into()),
            ],
        )?;
    }
    Ok(())
}

// Tell whether no requested setting was left out because it could not be read.
fn could_read(reserve: &BackupSettings) -> bool {
    let mut skipped = reserve.skipped_items.iter();
    !skipped.any(|(_, reason_code)| *reason_code == ReasonOmission::NoCouldRead)
}

// The first setting that could not go back, once all of them were tried.
fn first_failure(restored: &[(KeySetting, ResultRestoration)]) -> Outcome {
    let failure = restored.iter().find_map(|(_, outcome)| match outcome {
        ResultRestoration::Failure(error) => Some(*error),
        _ => None,
    });
    failure.map_or(Ok(()), |error| Err(error.into()))
}

// Say what happened to each key on the way back.
fn print_restored(
    output: &mut impl Write,
    restored: &[(KeySetting, ResultRestoration)],
    value_format: Format,
) -> io::Result<()> {
    for (keycode, outcome) in restored {
        let object_name = match outcome {
            ResultRestoration::Restored => texts::RESTORED,
            ResultRestoration::ChangedPerOther => texts::CHANGED_PER_OTHER,
            ResultRestoration::Failure(_) => texts::FAILURE_TO_THE_RESTORE,
        };
        print_output(
            output,
            value_format,
            texts::TYPE_SETTING_RESTORED,
            &[
                ("clave", keycode.keycode().into()),
                ("resultado", object_name.into()),
            ],
        )?;
    }
    Ok(())
}

/// runs the command.
///
/// # Errors
/// a requested write failed.
pub fn execute(options: &AccessibilitySettingsOptions) -> Outcome {
    let value_format = if options.json {
        Format::Json
    } else {
        Format::TextContent
    };
    let adapters = Adapters::of_environment();
    let mut is_whole = print_values(&adapters, value_format, "antes")?;
    let command_request = RequestSettings {
        toolkit: options.toolkit,
        screen_reader: options.screen_reader,
        even_with_orca: options.even_with_orca,
    };
    let request = (command_request, options.preserve_state);
    let mut has_changes = false;
    with_settings(&adapters, request, value_format, |reserve| {
        has_changes = !reserve.changes.is_empty();
        is_whole &= could_read(reserve);
        if has_changes {
            is_whole &= print_values(&adapters, value_format, "durante")?;
            thread::sleep(Duration::from_secs(options.seconds));
        }
        Ok(())
    })?;
    if has_changes && !options.preserve_state {
        is_whole &= print_values(&adapters, value_format, "despues")?;
    }
    is_whole
        .then_some(())
        .ok_or_else(|| texts::UNREADABLE_SETTINGS.into())
}

#[cfg(test)]
mod tests {
    use domain::ChangeSetting;

    use super::*;

    // An output whose reader has left.
    struct Closed;

    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    // Nothing of it may end the program, because the settings still have to go back.
    #[test]
    fn a_closed_output_is_an_error_and_not_the_end() {
        let keycode = KeySetting::ToolkitAccessibility;
        let reserve = BackupSettings {
            changes: vec![ChangeSetting {
                keycode,
                previous: false,
                new_item: true,
            }],
            skipped_items: vec![(keycode, ReasonOmission::NoCouldRead)],
        };
        let restored = [(keycode, ResultRestoration::Restored)];
        let kind = |outcome: io::Result<()>| outcome.map_err(|error| error.kind());
        let expected = Err(io::ErrorKind::BrokenPipe);
        let format = Format::TextContent;
        assert_eq!(kind(print_changes(&mut Closed, &reserve, format)), expected);
        assert_eq!(
            kind(print_restored(&mut Closed, &restored, format)),
            expected
        );
        let mut written = Vec::new();
        print_changes(&mut written, &reserve, format).unwrap();
        print_restored(&mut written, &restored, format).unwrap();
        assert_eq!(String::from_utf8(written).unwrap().lines().count(), 3);
        // what could not be read was not activated, but what was already active is well
        assert!(!could_read(&reserve));
        let active = BackupSettings {
            skipped_items: vec![(keycode, ReasonOmission::AlreadyActive)],
            ..reserve
        };
        assert!(could_read(&active));
        // a key that did not go back is told as an error too
        assert!(first_failure(&restored).is_ok());
        let failure = ResultRestoration::Failure(application_layer::ErrorSettings::Failure);
        assert!(first_failure(&[(keycode, failure)]).is_err());
    }
}
