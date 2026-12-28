//! `blindtext diagnostico eventos`: connects to the real accessibility bus, requests the events and
//! prints them, one per line, until the deadline passes or a signal arrives.
//!
//! the signal (control-c or termination) ends the process with the system's default action and
//! deregisters nothing: at-spi removes the listener when its name leaves the bus. only the normal
//! end, by `--segundos`, requests `DeregisterEvent` (point f04.025), as a courtesy and with short
//! deadlines.

use std::error::Error;

use infrastructure_atspi::input_event::AtspiEvent;
use infrastructure_dbus::Amount;

use crate::diagnostics::text_line::{Data, Format, assemble};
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

/// event name as `RegisterEvent` requests it: `object:state-changed:focused`.
fn name_event(input_event: &AtspiEvent<'_>) -> String {
    let mut object_name = input_event.class_kind.to_lowercase();
    object_name.push(':');
    for (item_index, letter) in input_event.value_type.chars().enumerate() {
        if letter.is_uppercase() && item_index > 0 {
            object_name.push('-');
        }
        object_name.extend(letter.to_lowercase());
    }
    if !input_event.detail.is_empty() {
        object_name.push(':');
        object_name.push_str(input_event.detail);
    }
    object_name
}

/// a wire value as short text. types that are not shown come out as `?`.
fn value_to_text(input_value: &Amount<'_>) -> String {
    match input_value {
        Amount::StringValue(spoken_text) => spoken_text.spoken_text().unwrap_or("?").to_owned(),
        Amount::DirectoryPath(file_path) => file_path.spoken_text().to_owned(),
        Amount::Boolean(input_value) => if *input_value { "si" } else { "no" }.to_owned(),
        Amount::Byte(n) => n.to_string(),
        Amount::I16(n) => n.to_string(),
        Amount::U16(n) => n.to_string(),
        Amount::I32(n) => n.to_string(),
        Amount::U32(n) => n.to_string(),
        Amount::I64(n) => n.to_string(),
        Amount::U64(n) => n.to_string(),
        Amount::Alternative(variant) => variant
            .input_value()
            .map_or_else(|_| "?".to_owned(), |internal| value_to_text(&internal)),
        Amount::Structure(data_fields) => {
            // a reference (so) is shown as sender and path stuck together
            let parts: Vec<String> = data_fields
                .clone()
                .map(|data_field| data_field.map_or_else(|_| "?".to_owned(), |c| value_to_text(&c)))
                .collect();
            parts.concat()
        }
        Amount::List(_)
        | Amount::Dictionary(_)
        | Amount::Double(_)
        | Amount::Descriptor(_)
        | Amount::MethodSignature(_) => "?".to_owned(),
    }
}

/// short name of a property requested in `RegisterEvent`.
fn name_property(keycode: &str) -> &str {
    match keycode {
        "Name" => "nombre",
        "Description" => "descripcion",
        "Parent" => "padre",
        another_item => another_item,
    }
}

/// the line of an event, in the requested format.
fn line_event(value_format: Format, input_event: &AtspiEvent<'_>) -> String {
    // The event monitor has no mirror to establish a public role.
    let redact = matches!(input_event.value_type, "TextChanged" | "Announcement");
    let render = |value: &Amount<'_>| {
        if redact {
            "?".to_owned()
        } else {
            value_to_text(value)
        }
    };
    let mut data_fields: Vec<(&str, Data)> = vec![
        ("evento", name_event(input_event).into()),
        ("objeto", input_event.accessible_object.to_string().into()),
        ("dato1", i64::from(input_event.data1).into()),
        ("dato2", i64::from(input_event.data2).into()),
        (
            "valor",
            render(&Amount::Alternative(input_event.input_value)).into(),
        ),
        ("sistema", input_event.operating_system.into()),
    ];
    let properties: Vec<_> = input_event
        .properties()
        .filter_map(|input_entry| match input_entry {
            Ok((Amount::StringValue(keycode), input_value)) => {
                let name = name_property(keycode.spoken_text().unwrap_or("?"));
                Some((name.to_owned(), render(&input_value)))
            }
            _ => None,
        })
        .collect();
    let quantity = i64::try_from(properties.len()).unwrap_or(i64::MAX);
    data_fields.push(("propiedades", quantity.into()));
    // The application chooses their names, so they do not mix with the fields of the event.
    if !properties.is_empty() {
        data_fields.push(("detalle_propiedades", Data::Pairs(properties)));
    }
    assemble(value_format, texts::TYPE_EVENT, &data_fields)
}

#[cfg(target_os = "linux")]
mod linux {
    use std::time::{Duration, Instant};

    use infrastructure_atspi::access_path::{
        AccessibilityConnection, BusEnvironment, TIMEOUT_DEREGISTRATION, connect_bus_accessibility,
        list_applications, read_data_application, register_events, reregister_events,
        unregister_events,
    };
    use infrastructure_atspi::bus_address::SourceDirection;
    use infrastructure_atspi::event_channel::{ReceiverEvents, create_channel_events};
    use infrastructure_atspi::input_event::{ErrorEvent, decode_event};
    use infrastructure_atspi::session::SessionBus;

    use domain::RequestSettings;

    use super::{Format, Outcome, line_event, texts};
    use crate::diagnostics::output_result::{Output, number, write_deregistration};
    use crate::diagnostics::settings;
    use crate::diagnostics::text_line::Data;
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
        // normal end or error: the key is returned to its value; a signal may cut in before that
        // happens.
        let request = (request, options.preserve_settings);
        settings::with_settings(&adapters, request, value_format, |_| {
            execute_with_bus(options, limits)
        })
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

    fn execute_with_bus(options: &EventOptions, limits: Limits) -> Outcome {
        let standard_form = std::io::stdout();
        let mut output_result = Output::new_instance(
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
        prepare(&mut connection, &mut output_result)?;
        let session = &mut connection.accessibility;
        let (printed, illegible) =
            print_events(&mut receiver, &mut output_result, limits, session)?;
        // normal end: the registry is notified, without anything depending on it answering.
        let unregistration =
            unregister_events(&mut connection.accessibility, TIMEOUT_DEREGISTRATION);
        write_deregistration(&mut output_result, unregistration)?;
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

    /// state, applications and event registration, each step with its line.
    fn prepare(
        connection: &mut AccessibilityConnection,
        output_result: &mut Output<'_>,
    ) -> Outcome {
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
        for application_layer in list_applications(&mut connection.accessibility)? {
            let project_data =
                read_data_application(&mut connection.accessibility, &application_layer);
            output_result.text_line(
                texts::TYPE_APPLICATION,
                &[
                    (
                        "objeto",
                        format!(
                            "{}{}",
                            application_layer.sender, application_layer.file_path
                        )
                        .into(),
                    ),
                    (
                        "toolkit",
                        project_data.name_toolkit.unwrap_or_default().into(),
                    ),
                    (
                        "version_toolkit",
                        project_data.version_toolkit.unwrap_or_default().into(),
                    ),
                    ("version", project_data.version.unwrap_or_default().into()),
                    (
                        "version_atspi",
                        project_data.version_atspi.unwrap_or_default().into(),
                    ),
                ],
            )?;
        }
        let summary = register_events(&mut connection.accessibility)?;
        output_result.text_line(
            texts::TYPE_RECORD,
            &[
                ("reglas", number(summary.rules)),
                ("eventos", number(summary.events)),
            ],
        )?;
        Ok(())
    }

    /// prints the events that arrive up to `limite` (or forever). returns how many it printed and
    /// how many could not be read.
    fn print_events(
        receiver: &mut ReceiverEvents,
        output_result: &mut Output<'_>,
        mut limits: Limits,
        session: &mut SessionBus,
    ) -> Result<(i64, i64), Box<dyn std::error::Error>> {
        let (mut printed, mut illegible) = (0_i64, 0_i64);
        loop {
            let has_more = print_received(receiver, output_result, (&mut printed, &mut illegible))?;
            let currently = Instant::now();
            // nobody registers again once the time is over
            if limits.end.is_some_and(|end| currently >= end) {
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
                receiver.wait_until_ready(limits.end.map_or(next, |end| end.min(next)));
            }
        }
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
mod test_suite {
    use super::*;
    use infrastructure_atspi::input_event::decode_event;
    use infrastructure_dbus::{
        DataFields, DirectoryPath, MessageText, MethodSignature, OrderBytes, StringValue,
        TypeUnique, WriterMessage,
    };

    fn event_of_test(detail: &str, named: bool) -> Vec<u8> {
        let mut buffer_data = vec![0_u8; 1024];
        let data_fields = DataFields {
            sender: Some(StringValue::of_text(":1.7")),
            ..DataFields::event_signal(
                DirectoryPath::new_instance(b"/org/a11y/atspi/accessible/3").unwrap(),
                "org.a11y.atspi.Event.Object",
                "StateChanged",
                MethodSignature::new_instance(b"siiva{sv}").unwrap(),
            )
        };
        let mut correspondence =
            WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 1, &data_fields)
                .unwrap();
        let message_body = correspondence.message_body();
        message_body.write_string(detail).unwrap();
        message_body.write_i32(1).unwrap();
        message_body.write_i32(0).unwrap();
        message_body
            .open_variant(TypeUnique::new_item(b"i").unwrap())
            .unwrap();
        message_body.write_i32(0).unwrap();
        message_body.close_variant();
        let listing = message_body
            .open_list(TypeUnique::new_item(b"(sv)").unwrap())
            .unwrap();
        if named {
            message_body.open_structure().unwrap();
            message_body.write_string("Name").unwrap();
            message_body
                .open_variant(TypeUnique::new_item(b"s").unwrap())
                .unwrap();
            message_body.write_string("Aceptar todo").unwrap();
            message_body.close_variant();
            message_body.close_structure();
        }
        message_body.close_list(listing).unwrap();
        correspondence.complete().unwrap().to_vec()
    }

    #[test]
    fn text_line_names_event_and_includes_properties() {
        let bytes = event_of_test("focused", true);
        let input_event = decode_event(&MessageText::decode_message(&bytes).unwrap()).unwrap();
        assert_eq!(
            line_event(Format::TextContent, &input_event),
            "evento: evento=object:state-changed:focused objeto=:1.7/org/a11y/atspi/accessible/3 \
             dato1=1 dato2=0 valor=0 sistema=no propiedades=1 \
             detalle_propiedades=[\"nombre\"=\"Aceptar todo\"]"
        );
    }

    #[test]
    fn line_reports_zero_without_properties_or_invented_data() {
        let bytes = event_of_test("focused:system", false);
        let input_event = decode_event(&MessageText::decode_message(&bytes).unwrap()).unwrap();
        let text_line = line_event(Format::TextContent, &input_event);
        assert!(
            text_line.ends_with("sistema=si propiedades=0"),
            "{text_line}"
        );
        assert!(
            text_line.contains("evento=object:state-changed:focused "),
            "{text_line}"
        );
    }

    // Redact both the variant and extra properties in either output format.
    #[test]
    fn event_monitor_hides_unverified_text() {
        let bytes = event_of_test("insert", true);
        let mut event = decode_event(&MessageText::decode_message(&bytes).unwrap()).unwrap();
        for member in ["TextChanged", "Announcement"] {
            event.value_type = member;
            for format in [Format::TextContent, Format::Json] {
                let line = line_event(format, &event);
                assert!(!line.contains("Aceptar todo"));
                assert_eq!(line.matches('?').count(), 2);
            }
        }
    }

    #[test]
    fn json_line_contains_one_object() {
        let bytes = event_of_test("focused", true);
        let input_event = decode_event(&MessageText::decode_message(&bytes).unwrap()).unwrap();
        let text_line = line_event(Format::Json, &input_event);
        assert!(
            text_line
                .starts_with("{\"tipo\":\"evento\",\"evento\":\"object:state-changed:focused\"")
        );
        assert!(
            text_line.ends_with(
                "\"propiedades\":1,\"detalle_propiedades\":[[\"nombre\",\"Aceptar todo\"]]}"
            ),
            "{text_line}"
        );
        assert!(!text_line.contains('\n'));
    }
}
