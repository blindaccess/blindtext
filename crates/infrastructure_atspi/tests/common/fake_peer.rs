//! A peer of a direct connection that the test scripts: it authenticates, reads calls and answers.

#![allow(dead_code, clippy::unwrap_used)]

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::Duration;

use infrastructure_dbus::{
    Amount, DataFields, Flags, MessageText, MethodSignature, OrderBytes, StringValue, TypeMessage,
    Writer, WriterMessage,
};

const TIMEOUT: Duration = Duration::from_secs(5);

/// What the peer was asked.
pub struct Call {
    pub serial: u32,
    pub member: String,
    pub destination: String,
    /// The object that is called.
    pub path: String,
    pub interface: String,
    /// Types of its arguments.
    pub signature: String,
    /// First argument, if it is a text.
    pub text: String,
}

/// Accepts one connection and authenticates it. Reads that wait too long fail.
pub fn accept(server: &UnixListener) -> UnixStream {
    let (mut stream, _) = server.accept().unwrap();
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    loop {
        let line = read_line(&mut stream);
        let answer: &[u8] = if line.contains("AUTH") {
            b"OK 0123456789abcdef0123456789abcdef\r\n"
        } else if line.starts_with("BEGIN") {
            return stream;
        } else {
            b"ERROR\r\n"
        };
        stream.write_all(answer).unwrap();
    }
}

// Read one line of the authentication, without what follows it.
fn read_line(stream: &mut UnixStream) -> String {
    let mut line = Vec::new();
    let mut byte = [0_u8];
    while !line.ends_with(b"\r\n") {
        stream.read_exact(&mut byte).unwrap();
        line.push(byte[0]);
    }
    String::from_utf8_lossy(&line).into_owned()
}

/// The next call, or `None` once the other end has closed or says nothing more.
pub fn read_call(stream: &mut UnixStream) -> Option<Call> {
    let mut bytes = vec![0_u8; 16];
    stream.read_exact(&mut bytes).ok()?;
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let length = (16 + word(12)).next_multiple_of(8) + word(4);
    bytes.resize(length, 0);
    stream.read_exact(&mut bytes[16..]).ok()?;
    let call = MessageText::decode_message(&bytes).unwrap();
    let fields = &call.masthead().data_fields;
    let name = |field: Option<StringValue<'_>>| {
        field.map_or_else(String::new, |name| name.text().unwrap().to_owned())
    };
    let text = match call.input_values().next() {
        Some(Ok(Amount::StringValue(text))) => text.text().unwrap().to_owned(),
        _ => String::new(),
    };
    Some(Call {
        serial: call.masthead().fixed.serial,
        member: name(fields.member),
        destination: name(fields.destination),
        path: fields
            .path
            .map_or_else(String::new, |path| path.text().to_owned()),
        interface: name(fields.interface),
        signature: fields.signature_body().text().to_owned(),
        text,
    })
}

/// Answers a call with a body, or with an error that has no body.
pub fn answer(
    stream: &mut UnixStream,
    serial: u32,
    signature: Option<&str>,
    write: impl FnOnce(&mut Writer<'_>),
) {
    let mut buffer = [0_u8; 256];
    let fields = DataFields {
        serial_response: Some(serial),
        name_error: signature
            .is_none()
            .then(|| StringValue::of_text("org.freedesktop.DBus.Error.Failed")),
        signature: Some(MethodSignature::new(signature.unwrap_or("").as_bytes()).unwrap()),
        ..DataFields::default()
    };
    let kind = signature.map_or(TypeMessage::Error, |_| TypeMessage::ReturnMethod);
    let kind = (kind, Flags::default());
    let mut message =
        WriterMessage::new(&mut buffer, OrderBytes::Small, kind, serial, &fields).unwrap();
    write(message.message_body());
    stream.write_all(message.complete().unwrap()).unwrap();
}
