//! What the monitor does before the first event: the accessibility, the applications and the registry.

use std::fmt::Display;
use std::io::Write;

use infrastructure_atspi::access_path::{
    AccessibilityConnection, AccessibleObject, DataApplication, RegistrationStep,
    list_applications, read_data_application,
};
use infrastructure_atspi::bus_address::SourceDirection;

use super::super::{Outcome, texts};
use crate::diagnostics::output_result::{Output, number};
use crate::diagnostics::steps::each_until_the_end;

/// How far the preparation went before the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Preparation {
    NotRegistered,
    /// Some of the events were asked, and have to be left.
    Partial,
    Whole,
}

/// state, applications and event registration, each step with its line.
pub(super) fn prepare(
    connection: &mut AccessibilityConnection,
    output_result: &mut Output<'_>,
    mut is_over: impl FnMut() -> Result<bool, Box<dyn std::error::Error>>,
) -> Result<Preparation, Box<dyn std::error::Error>> {
    let origin_state = match connection.origin_state {
        SourceDirection::Environment => texts::SOURCE_ENVIRONMENT,
        SourceDirection::BusSession => texts::SOURCE_SESSION,
    };
    output_result.text_line(
        texts::TYPE_BUS,
        &[
            ("origen", origin_state.into()),
            ("direccion", connection.direction_value.as_str().into()),
            ("nombre", connection.accessibility.name_unique().into()),
        ],
    )?;
    print_activation(connection, output_result)?;
    let applications = list_applications(&mut connection.accessibility)?;
    let is_whole = each_until_the_end(applications, &mut is_over, |application_layer| {
        let project_data = read_data_application(&mut connection.accessibility, &application_layer);
        print_application(output_result, &application_layer, project_data)
    })?;
    if !is_whole {
        return Ok(Preparation::NotRegistered);
    }
    let (mut rules, mut events) = (0, 0);
    let is_whole = each_until_the_end(RegistrationStep::all(), is_over, |step| {
        step.take(&mut connection.accessibility)?;
        let count = match step {
            RegistrationStep::Rule(_) => &mut rules,
            _ => &mut events,
        };
        *count += 1;
        Ok(())
    })?;
    output_result.text_line(
        texts::TYPE_RECORD,
        &[("reglas", number(rules)), ("eventos", number(events))],
    )?;
    Ok(if is_whole {
        Preparation::Whole
    } else {
        Preparation::Partial
    })
}

// Turn the accessibility on, and say how it was.
fn print_activation(
    connection: &mut AccessibilityConnection,
    output_result: &mut Output<'_>,
) -> Outcome {
    match connection.activate() {
        Ok(Some(activation)) => output_result.text_line(
            texts::TYPE_STATE,
            &[
                ("activado_antes", activation.was_enabled.into()),
                ("escrito", activation.was_written.into()),
            ],
        )?,
        Ok(None) => {}
        Err(error) => tell_failed_activation(&mut std::io::stderr(), &error)?,
    }
    Ok(())
}

/// Tells why the accessibility could not be turned on. The settings still have to go back, so an
/// output that fails is an error as any other.
pub(in super::super) fn tell_failed_activation(
    errors: &mut impl Write,
    error: &impl Display,
) -> std::io::Result<()> {
    let language = messages::language::SessionLanguage::Spanish;
    let notice = messages::screen_reader::session_bus_failed(language);
    writeln!(errors, "{notice} {error}")
}

fn print_application(
    output_result: &mut Output<'_>,
    application_layer: &AccessibleObject,
    project_data: DataApplication,
) -> Outcome {
    let text = |value: Option<String>| value.unwrap_or_default().into();
    output_result.text_line(
        texts::TYPE_APPLICATION,
        &[
            (
                "objeto",
                format!("{}{}", application_layer.sender, application_layer.path).into(),
            ),
            ("toolkit", text(project_data.name_toolkit)),
            ("version_toolkit", text(project_data.version_toolkit)),
            ("version", text(project_data.version)),
            ("version_atspi", text(project_data.version_atspi)),
        ],
    )?;
    Ok(())
}
