//! `blindtext diagnostics events`: connects to the real accessibility bus, requests the events and
//! prints them, one per line, until the deadline passes or a signal arrives.
//!
//! a signal (control-c or termination) ends the process with the system's default action and
//! deregisters nothing: at-spi removes the listener when its name leaves the bus. when a setting has
//! to go back, the signal is received and the run ends as with `--seconds`, which requests
//! `DeregisterEvent` (point f04.025), as a courtesy and with short deadlines.

use std::error::Error;

mod lines;

use infrastructure_dbus::Amount;
#[cfg(any(target_os = "linux", test))]
use lines::line_event;

use crate::diagnostics::texts;
use crate::order::EventOptions;

type Outcome = Result<(), Box<dyn Error>>;

/// runs the command.
///
/// # Errors
/// could not connect to the accessibility bus or the event registration failed.
pub fn execute(options: &EventOptions) -> Outcome {
    #[cfg(target_os = "linux")]
    {
        linux::execute(options)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = options;
        Err(texts::ONLY_LINUX.into())
    }
}

/// a wire value as short text. types that are not shown come out as `?`.
fn value_to_text(value: &Amount<'_>) -> String {
    if let Some(number) = integer_to_text(value) {
        return number;
    }
    match value {
        Amount::StringValue(string) => string.text().unwrap_or("?").to_owned(),
        Amount::DirectoryPath(path) => path.text().to_owned(),
        Amount::Boolean(value) => if *value { "si" } else { "no" }.to_owned(),
        Amount::Alternative(variant) => variant
            .value()
            .map_or_else(|_| "?".to_owned(), |internal| value_to_text(&internal)),
        Amount::Structure(data_fields) => {
            // a reference (so) is shown as sender and path stuck together
            let parts: Vec<String> = data_fields
                .clone()
                .map(|field| field.map_or_else(|_| "?".to_owned(), |c| value_to_text(&c)))
                .collect();
            parts.concat()
        }
        _ => "?".to_owned(),
    }
}

/// an integer of any size as text.
fn integer_to_text(value: &Amount<'_>) -> Option<String> {
    Some(match value {
        Amount::Byte(n) => n.to_string(),
        Amount::I16(n) => n.to_string(),
        Amount::U16(n) => n.to_string(),
        Amount::I32(n) => n.to_string(),
        Amount::U32(n) => n.to_string(),
        Amount::I64(n) => n.to_string(),
        Amount::U64(n) => n.to_string(),
        _ => return None,
    })
}

#[cfg(target_os = "linux")]
mod linux {
    use std::time::{Duration, Instant};

    use ffi_linux::SignalsTermination;
    use infrastructure_atspi::access_path::{
        AccessibilityConnection, AccessibleObject, BusEnvironment, DataApplication,
        TIMEOUT_DEREGISTRATION, connect_bus_accessibility, list_applications,
        read_data_application, register_events, reregister_events, unregister_events,
    };
    use infrastructure_atspi::atspi_event::{ErrorEvent, decode_event};
    use infrastructure_atspi::bus_address::SourceDirection;
    use infrastructure_atspi::event_channel::{ReceiverEvents, create_channel_events};
    use infrastructure_atspi::session::SessionBus;

    use domain::RequestSettings;

    use super::{Outcome, line_event, texts};
    use crate::diagnostics::output_result::{Output, number, write_deregistration};
    use crate::diagnostics::settings;
    use crate::diagnostics::text_line::{Data, Format};
    use crate::order::EventOptions;

    /// deadline of each preparation request.
    const TIMEOUT_REQUEST: Duration = Duration::from_secs(5);
    /// events waiting in the ring while the main thread prints.
    const SLOTS_EVENTS: usize = 1024;
    /// Events that are printed before looking at the clock again.
    const EVENTS_PER_TURN: usize = 64;
    /// how long it sleeps at most between checks, to respect the deadline.
    const WAIT_MAXIMUM: Duration = Duration::from_millis(500);

    pub(super) fn execute(options: &EventOptions) -> Outcome {
        let value_format = if options.json {
            Format::Json
        } else {
            Format::TextContent
        };
        // f04.005: before connecting, so that the applications opened afterwards already see it
        let adapters = settings::Adapters::of_environment();
        let limits = Limits::new(options, Instant::now())?;
        let request = RequestSettings {
            toolkit: options.activate_toolkit,
            ..RequestSettings::default()
        };
        // blocked before any thread and any change, so that the key can still go back
        let signals = (options.activate_toolkit && !options.preserve_settings)
            .then(SignalsTermination::install_project)
            .transpose()?;
        let request = (request, options.preserve_settings);
        settings::with_settings(
            &mut std::io::stdout(),
            &adapters,
            request,
            value_format,
            |_, _| execute_with_bus(options, limits, signals.as_ref()),
        )
    }

    /// When the monitor asks for the events again and when it ends.
    #[derive(Clone, Copy)]
    struct Limits {
        reregistration: Option<Instant>,
        end: Option<Instant>,
    }

    impl Limits {
        /// Fails before anything changes if a time is further than the clock can tell.
        fn new(options: &EventOptions, now: Instant) -> Result<Self, Box<dyn std::error::Error>> {
            let after = |seconds: Option<u64>| {
                seconds
                    .map(|seconds| now.checked_add(Duration::from_secs(seconds)))
                    .map_or(Ok(None), |limit| {
                        limit.map(Some).ok_or(texts::LIMIT_TOO_FAR)
                    })
            };
            Ok(Self {
                reregistration: after(options.reregister)?,
                end: after(options.seconds)?,
            })
        }
    }

    fn execute_with_bus(
        options: &EventOptions,
        limits: Limits,
        signals: Option<&SignalsTermination>,
    ) -> Outcome {
        let standard_form = std::io::stdout();
        let mut output_result = Output::new(
            standard_form.lock(),
            if options.json {
                Format::Json
            } else {
                Format::TextContent
            },
        );
        let (mut emitter, mut receiver) = create_channel_events(SLOTS_EVENTS)
            .map_err(|error| format!("no se pudo crear el canal de eventos: {error:?}"))?;
        let environment = BusEnvironment::of_process();
        let mut connection =
            connect_bus_accessibility(&environment, TIMEOUT_REQUEST, move |event_signal| {
                emitter.publish_value(event_signal);
            })?;
        let is_registered = prepare(&mut connection, &mut output_result, || {
            is_over(limits, signals, Instant::now())
        })?;
        let session = &mut connection.accessibility;
        let (mut printed, mut illegible) = (0, 0);
        if is_registered {
            let ends = (limits, signals);
            (printed, illegible) = print_events(&mut receiver, &mut output_result, ends, session)?;
            // normal end: the registry is notified, without anything depending on it answering.
            let unregistration = unregister_events(session, TIMEOUT_DEREGISTRATION);
            write_deregistration(&mut output_result, unregistration)?;
        }
        output_result.text_line(
            texts::TYPE_END,
            &[
                ("eventos", printed.into()),
                ("ilegibles", illegible.into()),
                (
                    "descartados",
                    Data::Number(i64::try_from(receiver.discarded_items()).unwrap_or(i64::MAX)),
                ),
            ],
        )?;
        Ok(())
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
            Err(error) => {
                let language = messages::language::SessionLanguage::Spanish;
                let notice = messages::screen_reader::session_bus_failed(language);
                eprintln!("{notice} {error}");
            }
        }
        Ok(())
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

    // Whether the time is over or somebody has asked for the end.
    fn is_over(
        limits: Limits,
        signals: Option<&SignalsTermination>,
        now: Instant,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        let signalled = signals.map(SignalsTermination::receive).transpose()?;
        Ok(signalled.flatten().is_some() || limits.end.is_some_and(|end| now >= end))
    }

    /// Takes the steps one after another until one fails or the end comes, and tells whether all of them were
    /// taken. An application that does not answer costs its whole deadline, and the rest are not asked.
    pub(super) fn each_until_the_end<T>(
        steps: impl IntoIterator<Item = T>,
        mut is_over: impl FnMut() -> Result<bool, Box<dyn std::error::Error>>,
        mut take: impl FnMut(T) -> Outcome,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        for step in steps {
            if is_over()? {
                return Ok(false);
            }
            take(step)?;
        }
        Ok(!is_over()?)
    }

    /// state, applications and event registration, each step with its line. Gives `false` if the end came
    /// before the registration.
    fn prepare(
        connection: &mut AccessibilityConnection,
        output_result: &mut Output<'_>,
        is_over: impl FnMut() -> Result<bool, Box<dyn std::error::Error>>,
    ) -> Result<bool, Box<dyn std::error::Error>> {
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
        let is_whole = each_until_the_end(applications, is_over, |application_layer| {
            let project_data =
                read_data_application(&mut connection.accessibility, &application_layer);
            print_application(output_result, &application_layer, project_data)
        })?;
        if !is_whole {
            return Ok(false);
        }
        let summary = register_events(&mut connection.accessibility)?;
        output_result.text_line(
            texts::TYPE_RECORD,
            &[
                ("reglas", number(summary.rules)),
                ("eventos", number(summary.events)),
            ],
        )?;
        Ok(true)
    }

    /// prints the events that arrive up to `upper_bound` (or forever). returns how many it printed and
    /// how many could not be read.
    fn print_events(
        receiver: &mut ReceiverEvents,
        output_result: &mut Output<'_>,
        (mut limits, signals): (Limits, Option<&SignalsTermination>),
        session: &mut SessionBus,
    ) -> Result<(i64, i64), Box<dyn std::error::Error>> {
        let (mut printed, mut illegible) = (0_i64, 0_i64);
        loop {
            let has_more = print_received(receiver, output_result, (&mut printed, &mut illegible))?;
            let currently = Instant::now();
            // nobody registers again once the time is over
            if is_over(limits, signals, currently)? {
                return Ok((printed, illegible));
            }
            if limits
                .reregistration
                .take_if(|when| currently >= *when)
                .is_some()
            {
                let summary = reregister_events(session)?;
                output_result.text_line(
                    texts::TYPE_REREGISTRATION,
                    &[
                        ("eventos", number(summary.events)),
                        ("antes", printed.into()),
                    ],
                )?;
            }
            if !has_more {
                let next = currently + WAIT_MAXIMUM;
                wait_for_more(receiver, limits.end.map_or(next, |end| end.min(next)))?;
            }
        }
    }

    // Sleep until there may be more, unless nothing can arrive any longer.
    pub(super) fn wait_for_more(receiver: &ReceiverEvents, until: Instant) -> Outcome {
        if receiver.disconnected() {
            return Err(texts::TYPE_BUS_LOST.into());
        }
        receiver.wait_until_ready(until);
        Ok(())
    }

    // Print some of the events that have arrived, and tell whether there may be more. An application
    // that never stops talking does not hide the end.
    fn print_received(
        receiver: &mut ReceiverEvents,
        output_result: &mut Output<'_>,
        (printed, illegible): (&mut i64, &mut i64),
    ) -> Result<bool, Box<dyn std::error::Error>> {
        for _ in 0..EVENTS_PER_TURN {
            let Some(raw_bytes) = receiver.receive() else {
                return Ok(false);
            };
            match raw_bytes
                .correspondence()
                .map(|m| decode_event(&m).map(|e| line_event(output_result.value_format(), &e)))
            {
                Ok(Ok(text_line)) => {
                    output_result.unprocessed(&text_line)?;
                    *printed += 1;
                }
                // the cache signals and the owner changes also arrive through the channel.
                Ok(Err(ErrorEvent::InterfaceForeign)) => {}
                Ok(Err(_)) | Err(_) => *illegible += 1,
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
