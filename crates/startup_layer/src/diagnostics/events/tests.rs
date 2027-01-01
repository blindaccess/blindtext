use super::*;
use crate::diagnostics::text_line::Format;
use infrastructure_atspi::atspi_event::decode_event;
use infrastructure_dbus::{
    DataFields, DirectoryPath, MessageText, MethodSignature, OrderBytes, StringValue, TypeUnique,
    WriterMessage,
};

fn event_of_test(detail: &str, named: bool) -> Vec<u8> {
    let mut buffer_data = vec![0_u8; 1024];
    let data_fields = DataFields {
        sender: Some(StringValue::of_text(":1.7")),
        ..DataFields::event_signal(
            DirectoryPath::new(b"/org/a11y/atspi/accessible/3").unwrap(),
            "org.a11y.atspi.Event.Object",
            "StateChanged",
            MethodSignature::new(b"siiva{sv}").unwrap(),
        )
    };
    let mut correspondence =
        WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 1, &data_fields).unwrap();
    let message_body = correspondence.message_body();
    message_body.write_string(detail).unwrap();
    message_body.write_i32(1).unwrap();
    message_body.write_i32(0).unwrap();
    message_body
        .open_variant(TypeUnique::new(b"i").unwrap())
        .unwrap();
    message_body.write_i32(0).unwrap();
    message_body.close_variant();
    let listing = message_body
        .open_list(TypeUnique::new(b"(sv)").unwrap())
        .unwrap();
    if named {
        message_body.open_structure().unwrap();
        message_body.write_string("Name").unwrap();
        message_body
            .open_variant(TypeUnique::new(b"s").unwrap())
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
    let event = decode_event(&MessageText::decode_message(&bytes).unwrap()).unwrap();
    assert_eq!(
        line_event(Format::TextContent, &event),
        "evento: evento=object:state-changed:focused objeto=:1.7/org/a11y/atspi/accessible/3 \
         dato1=1 dato2=0 valor=0 sistema=no propiedades=1 \
         detalle_propiedades=[\"nombre\"=\"Aceptar todo\"]"
    );
}

#[test]
fn line_reports_zero_without_properties_or_invented_data() {
    let bytes = event_of_test("focused:system", false);
    let event = decode_event(&MessageText::decode_message(&bytes).unwrap()).unwrap();
    let text_line = line_event(Format::TextContent, &event);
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
    let event = decode_event(&MessageText::decode_message(&bytes).unwrap()).unwrap();
    let text_line = line_event(Format::Json, &event);
    assert!(
        text_line.starts_with("{\"tipo\":\"evento\",\"evento\":\"object:state-changed:focused\"")
    );
    assert!(
        text_line.ends_with(
            "\"propiedades\":1,\"detalle_propiedades\":[[\"nombre\",\"Aceptar todo\"]]}"
        ),
        "{text_line}"
    );
    assert!(!text_line.contains('\n'));
}

// Once the loop that fed the channel ends, the monitor cannot go on.
#[cfg(target_os = "linux")]
#[test]
#[allow(clippy::unwrap_used)]
fn a_closed_channel_ends_the_monitor() {
    use infrastructure_atspi::event_channel::create_channel_events;
    use std::time::Instant;

    let (emitter, mut receiver) = create_channel_events(4).unwrap();
    assert!(super::linux::wait_for_more(&receiver, Instant::now()).is_ok());
    drop(emitter);
    assert!(receiver.receive().is_none());
    assert!(super::linux::wait_for_more(&receiver, Instant::now()).is_err());
}

// The signal comes while the first application is asked, so the second one never is.
#[cfg(target_os = "linux")]
#[test]
fn nobody_else_is_asked_after_the_end() {
    use std::cell::{Cell, RefCell};

    for (end_at, asked_until_then, is_whole) in [(1, 1, false), (3, 3, false), (9, 3, true)] {
        let now = Cell::new(0);
        let asked = RefCell::new(Vec::new());
        let taken = linux::each_until_the_end(
            ["first", "second", "third"],
            || Ok(now.get() >= end_at),
            |application| {
                now.set(now.get() + 1);
                asked.borrow_mut().push(application);
                Ok(())
            },
        );
        assert_eq!(taken.unwrap(), is_whole);
        assert_eq!(asked.borrow().len(), asked_until_then);
    }
}
