//! Differential decoding against zbus on recorded provider messages and built test messages.

#![allow(clippy::unwrap_used)]

mod common;

use common::generators::{Data, Kind, Simple, author, data_record, signature_of, value_type};
use infrastructure_dbus::{
    Amount, DataFields, DirectoryPath, MessageText, MethodSignature, OrderBytes, TypeMessage,
    WriterMessage,
};
use proptest::prelude::*;
use zbus::message::Type;
use zbus::{Message, Signature, Structure, Variant};

const RECORDED: [(&str, &[u8]); 6] = [
    (
        "gtk4 registration",
        include_bytes!("recorded/gtk4/registration.dbus"),
    ),
    ("gtk4 focus", include_bytes!("recorded/gtk4/focus.dbus")),
    (
        "firefox registration",
        include_bytes!("recorded/firefox/registration.dbus"),
    ),
    (
        "firefox focus",
        include_bytes!("recorded/firefox/focus.dbus"),
    ),
    (
        "chromium registration",
        include_bytes!("recorded/chromium/registration.dbus"),
    ),
    (
        "chromium focus",
        include_bytes!("recorded/chromium/focus.dbus"),
    ),
];

// Marks a dictionary with a repeated key: valid on the wire, but zbus keeps one entry per key.
const DUPLICATE_KEYS: &str = "!duplicate-keys";

// The key part of a rendered entry: a quoted text key ends at its closing quote.
fn key_of(pair: &str) -> &str {
    let quoted = if pair.as_bytes().get(1) == Some(&b'"') {
        pair[2..].find('"').map_or(0, |end| end + 3)
    } else {
        0
    };
    pair[quoted..]
        .find(':')
        .map_or(pair, |colon| &pair[..quoted + colon])
}

// Dictionary entries in sorted order: zbus keeps a dictionary sorted, the wire keeps it as sent.
fn sorted_entries(rendered: &mut [String]) -> String {
    rendered.sort();
    format!("{{{}}}", rendered.join(","))
}

// Writes one of our decoded values in the shared canonical text.
fn ours(value: Amount<'_>, text: &mut String) {
    match value {
        Amount::Alternative(v) => {
            // the type of an empty list is only in the signature
            text.push('<');
            text.push_str(std::str::from_utf8(v.value_type().bytes()).unwrap());
            text.push('|');
            ours(v.value().unwrap(), text);
            text.push('>');
        }
        Amount::List(items) => ours_sequence('[', items.map(Result::unwrap), ']', text),
        Amount::Structure(fields) => ours_sequence('(', fields.map(Result::unwrap), ')', text),
        Amount::Dictionary(entries) => ours_dictionary(entries.map(Result::unwrap), text),
        scalar => text.push_str(&ours_scalar(&scalar)),
    }
}

// Our numbers and booleans, tagged with their signature code.
fn ours_number(value: &Amount<'_>) -> Option<String> {
    Some(match value {
        Amount::Byte(v) => format!("y{v}"),
        Amount::Boolean(v) => format!("b{v}"),
        Amount::I16(v) => format!("n{v}"),
        Amount::U16(v) => format!("q{v}"),
        Amount::I32(v) => format!("i{v}"),
        Amount::U32(v) => format!("u{v}"),
        Amount::I64(v) => format!("x{v}"),
        Amount::U64(v) => format!("t{v}"),
        Amount::Double(v) => format!("d{v}"),
        _ => return None,
    })
}

// Our basic values: numbers, descriptors and the three text types.
fn ours_scalar(value: &Amount<'_>) -> String {
    if let Some(number) = ours_number(value) {
        return number;
    }
    match value {
        Amount::Descriptor(v) => format!("h{v}"),
        Amount::StringValue(v) => format!("s{:?}", v.text().unwrap()),
        Amount::DirectoryPath(v) => format!("o{:?}", v.text()),
        Amount::MethodSignature(v) => format!("g{:?}", v.text()),
        _ => panic!("containers are written by ours"),
    }
}

// Writes a list or a structure with its delimiters.
fn ours_sequence<'a>(
    open: char,
    items: impl Iterator<Item = Amount<'a>>,
    close: char,
    text: &mut String,
) {
    text.push(open);
    for item in items {
        ours(item, text);
        text.push(',');
    }
    text.push(close);
}

// Writes a dictionary sorted, and marks it when two keys are the same for zbus.
fn ours_dictionary<'a>(entries: impl Iterator<Item = (Amount<'a>, Amount<'a>)>, text: &mut String) {
    let mut rendered: Vec<String> = entries
        .map(|(key, entry_value)| {
            let mut pair = String::new();
            ours(key, &mut pair);
            pair.push(':');
            ours(entry_value, &mut pair);
            pair
        })
        .collect();
    // zbus compares double keys as numbers, so -0 and 0 are the same key
    let mut keys: Vec<&str> = rendered
        .iter()
        .map(|pair| match key_of(pair) {
            "d-0" => "d0",
            key => key,
        })
        .collect();
    keys.sort_unstable();
    keys.dedup();
    if keys.len() < rendered.len() {
        text.push_str(DUPLICATE_KEYS);
    }
    text.push_str(&sorted_entries(&mut rendered));
}

// Writes one zbus value in the same canonical text.
fn theirs(value: &Variant<'_>, text: &mut String) {
    match value {
        Variant::Variant(v) => {
            text.push('<');
            text.push_str(&v.value_signature().to_string());
            text.push('|');
            theirs(v, text);
            text.push('>');
        }
        Variant::Array(items) => theirs_sequence('[', items.inner(), ']', text),
        Variant::Structure(fields) => theirs_sequence('(', fields.fields(), ')', text),
        Variant::Dict(entries) => {
            let mut rendered: Vec<String> = entries
                .iter()
                .map(|(key, entry_value)| {
                    let mut pair = String::new();
                    theirs(key, &mut pair);
                    pair.push(':');
                    theirs(entry_value, &mut pair);
                    pair
                })
                .collect();
            text.push_str(&sorted_entries(&mut rendered));
        }
        scalar => text.push_str(&theirs_scalar(scalar)),
    }
}

// zbus numbers and booleans, tagged with their signature code.
fn theirs_number(value: &Variant<'_>) -> Option<String> {
    Some(match value {
        Variant::U8(v) => format!("y{v}"),
        Variant::Bool(v) => format!("b{v}"),
        Variant::I16(v) => format!("n{v}"),
        Variant::U16(v) => format!("q{v}"),
        Variant::I32(v) => format!("i{v}"),
        Variant::U32(v) => format!("u{v}"),
        Variant::I64(v) => format!("x{v}"),
        Variant::U64(v) => format!("t{v}"),
        Variant::F64(v) => format!("d{v}"),
        _ => return None,
    })
}

// zbus basic values: numbers and the three text types.
fn theirs_scalar(value: &Variant<'_>) -> String {
    if let Some(number) = theirs_number(value) {
        return number;
    }
    match value {
        Variant::Str(v) => format!("s{:?}", v.as_str()),
        Variant::ObjectPath(v) => format!("o{:?}", v.as_str()),
        Variant::Signature(v) => format!("g{:?}", v.to_string()),
        _ => panic!("the test messages carry no descriptors"),
    }
}

// Writes a zbus array or structure with its delimiters.
fn theirs_sequence(open: char, items: &[Variant<'_>], close: char, text: &mut String) {
    text.push(open);
    for item in items {
        theirs(item, text);
        text.push(',');
    }
    text.push(close);
}

// The header fields and body of a message as decoded by this crate.
fn decode_ours(bytes: &[u8]) -> String {
    let message = MessageText::decode_message(bytes).unwrap();
    let masthead = message.masthead();
    let fields = &masthead.data_fields;
    let name = |value: Option<infrastructure_dbus::StringValue<'_>>| {
        value.map(|v| v.text().unwrap().to_owned())
    };
    let mut text = format!(
        "{:?} serial={} path={:?} interface={:?} member={:?} error={:?} reply={:?} \
         destination={:?} sender={:?} signature={:?} body=",
        kind_ours(masthead.fixed.value_type),
        masthead.fixed.serial,
        fields.path.map(|p| p.text().to_owned()),
        name(fields.interface),
        name(fields.member),
        name(fields.name_error),
        fields.serial_response,
        name(fields.destination),
        name(fields.sender),
        fields.signature_body().text(),
    );
    for value in message.input_values() {
        ours(value.unwrap(), &mut text);
        text.push(';');
    }
    text
}

// The same description of a message as decoded by zbus.
fn decode_theirs(bytes: &[u8]) -> String {
    #[cfg(unix)]
    let message = Message::from_parts(bytes.to_vec(), &mut Vec::new()).unwrap();
    #[cfg(not(unix))]
    let message = Message::from_parts(bytes.to_vec()).unwrap();
    let header = message.header();
    let text_of = |value: Option<String>| value;
    // zbus keeps the body signature as one structure of the arguments
    let signature = match header.signature() {
        Signature::Structure(arguments) => arguments.iter().map(ToString::to_string).collect(),
        other => other.to_string(),
    };
    let mut text = format!(
        "{:?} serial={} path={:?} interface={:?} member={:?} error={:?} reply={:?} \
         destination={:?} sender={:?} signature={:?} body=",
        kind_theirs(message.message_type()),
        header.primary().serial_num(),
        header.path().map(|p| p.as_str().to_owned()),
        text_of(header.interface().map(ToString::to_string)),
        text_of(header.member().map(ToString::to_string)),
        text_of(header.error_name().map(ToString::to_string)),
        header.reply_serial().map(std::num::NonZeroU32::get),
        text_of(header.destination().map(ToString::to_string)),
        text_of(header.sender().map(ToString::to_string)),
        signature,
    );
    if !signature.is_empty() {
        let body = message.body();
        let arguments: Structure<'_> = body.deserialize().unwrap();
        for field in arguments.fields() {
            theirs(field, &mut text);
            text.push(';');
        }
    }
    text
}

// A message type name shared by both decoders.
fn kind_ours(kind: TypeMessage) -> &'static str {
    match kind {
        TypeMessage::CallMethod => "call",
        TypeMessage::ReturnMethod => "return",
        TypeMessage::Error => "error",
        TypeMessage::Signal => "signal",
        TypeMessage::Unknown(_) => "unknown",
    }
}

// The zbus message type with the same name.
fn kind_theirs(kind: Type) -> &'static str {
    match kind {
        Type::MethodCall => "call",
        Type::MethodReturn => "return",
        Type::Error => "error",
        Type::Signal => "signal",
    }
}

#[test]
fn recorded_messages_decode_as_zbus_decodes_them() {
    for (name, bytes) in RECORDED {
        assert_eq!(decode_ours(bytes), decode_theirs(bytes), "{name}");
    }
}

#[test]
fn built_messages_decode_as_zbus_decodes_them() {
    for order in [OrderBytes::Small, OrderBytes::Large] {
        for bytes in [
            common::signal_state_changed(order),
            common::response_get_items(order),
        ] {
            assert_eq!(decode_ours(&bytes), decode_theirs(&bytes), "{order:?}");
        }
    }
}

// An empty list has no value that tells its type, so the text of its variant has to tell it.
#[test]
fn the_type_of_an_empty_list_in_a_variant_is_compared() {
    let texts = [Simple::StringValue, Simple::I32].map(|element| {
        let element = Kind::Simple(element);
        let list = Data::List(element.clone(), Vec::new());
        let variant = Data::Alternative(Kind::List(Box::new(element)), Box::new(list));
        let bytes = random_signal(OrderBytes::Small, "v", &[variant]);
        let decoded = decode_ours(&bytes);
        assert_eq!(decoded, decode_theirs(&bytes));
        decoded
    });
    assert_ne!(texts[0], texts[1]);
}

// True if the canonical text holds a descriptor value, written `h` and its index.
fn carries_descriptor(decoded: &str) -> bool {
    decoded.as_bytes().windows(3).any(|window| {
        b"|[(,:{;=".contains(&window[0]) && window[1] == b'h' && window[2].is_ascii_digit()
    })
}

// Builds a signal whose body holds random values of random types, written by this crate.
fn random_signal(order: OrderBytes, signature: &str, values: &[Data]) -> Vec<u8> {
    let fields = DataFields::event_signal(
        DirectoryPath::new(b"/org/blindtext/random").unwrap(),
        "org.blindtext.Random",
        "Values",
        MethodSignature::new(signature.as_bytes()).unwrap(),
    );
    let mut buffer = vec![0_u8; 1 << 20];
    let mut writer = WriterMessage::event_signal(&mut buffer, order, 9, &fields).unwrap();
    for value in values {
        author(value, writer.message_body()).unwrap();
    }
    writer.complete().unwrap().to_vec()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn random_bodies_decode_as_zbus_decodes_them(
        (signature, values) in prop::collection::vec(value_type(), 1..5)
            .prop_map(|types| (signature_of(&types), types))
            .prop_filter("no descriptors, short signature", |(signature, _)| {
                !signature.contains('h') && signature.len() <= 255
            })
            .prop_flat_map(|(signature, types)| {
                (Just(signature), types.into_iter().map(data_record).collect::<Vec<_>>())
            })
    ) {
        for order in [OrderBytes::Small, OrderBytes::Large] {
            let bytes = random_signal(order, &signature, &values);
            let decoded = decode_ours(&bytes);
            // zbus needs the real descriptor that a variant of type `h` points to
            prop_assume!(!carries_descriptor(&decoded));
            prop_assume!(!decoded.contains(DUPLICATE_KEYS));
            // zbus 6.6 merges distinct signature keys of an `a{g..}` dictionary into one entry
            prop_assume!(!decoded.contains("{g\""));
            prop_assert_eq!(decoded, decode_theirs(&bytes));
        }
    }
}
