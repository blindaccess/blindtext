//! Serves `org.freedesktop.a11y.KeyboardMonitor` on the session bus to one screen reader.

use std::os::fd::{BorrowedFd, OwnedFd};

use ffi_linux::MAX_DESCRIPTORS_RECEIVED;
use infrastructure_dbus::{
    Amount, ConnectionUnix, DataFields, DirectoryPath, ErrorCable, Flags, InputConnection,
    MessageText, MethodSignature, OrderBytes, Reading, RequestBus, ResponseRequestName,
    StringValue, TypeMessage, TypeUnique, WriterMessage, decode_change_owner,
    decode_response_get_name_owner, decode_response_request_name,
};

use super::ErrorOwnMonitor;
use super::grabs::{GRAB_LIMIT, Key, Request};
use super::layout::Translated;
use crate::coexistence::connect_bus;

const MANAGER: &str = "org.freedesktop.a11y.Manager";
const MANAGER_PATH: &[u8] = b"/org/freedesktop/a11y/Manager";
const INTERFACE: &str = "org.freedesktop.a11y.KeyboardMonitor";
const PEER: &[u8] = b"org.freedesktop.DBus.Peer";
/// The compositors only serve whoever owns this name, and so does this service.
const READER: &str = "org.gnome.Orca.KeyboardMonitor";
const READER_RULE: &str = "type='signal',sender='org.freedesktop.DBus',\
    interface='org.freedesktop.DBus',member='NameOwnerChanged',\
    arg0='org.gnome.Orca.KeyboardMonitor'";
const WITHOUT_QUEUE: u32 = 4;
const RULE_SERIAL: u32 = 2;
const OWNER_SERIAL: u32 = 3;
const NAME_SERIAL: u32 = 4;
const MESSAGE: usize = 8 * 1024;
// A client this far behind is not reading its keys.
const PENDING_LIMIT: usize = 64 * 1024;
/// Bytes that the connection needs to receive messages.
pub(super) const STORAGE: usize = 64 * 1024;

/// The connection, the reader that it serves and the bytes still to send.
pub(super) struct Bus<'a> {
    connection: ConnectionUnix,
    input: InputConnection<'a>,
    output: Vec<u8>,
    serial: u32,
    reader: Option<String>,
    named: bool,
}

/// Reads from the bus before the keyboards have their turn.
const READS_PER_TURN: usize = 16;

/// Reader keys, and symbols with their exact state.
type GrabLists = (Vec<u32>, Vec<(u32, u32)>);

/// What a message asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reply {
    Done,
    Refused(&'static str),
}

impl<'a> Bus<'a> {
    /// Connects and asks for the manager's name, without waiting for the answer.
    pub(super) fn open(address: &str, storage: &'a mut [u8]) -> Result<Self, ErrorOwnMonitor> {
        let (connection, input) = connect_bus(address, storage)?;
        let mut bus = Self {
            connection,
            input,
            output: Vec::with_capacity(PENDING_LIMIT),
            serial: 0,
            reader: None,
            named: false,
        };
        // The serials of the requests identify their answers.
        for request in [
            RequestBus::Hello,
            RequestBus::AddMatch(READER_RULE),
            RequestBus::GetNameOwner(READER),
            RequestBus::RequestName(MANAGER, WITHOUT_QUEUE),
        ] {
            bus.append(|buffer, serial| request.author(buffer, OrderBytes::Small, serial))?;
        }
        bus.flush()?;
        Ok(bus)
    }

    pub(super) fn descriptor(&self) -> BorrowedFd<'_> {
        self.connection.as_fd()
    }

    /// Whether some bytes wait for room in the socket.
    pub(super) fn has_pending(&self) -> bool {
        !self.output.is_empty()
    }

    /// Whether the bus already gave the manager's name to this connection.
    pub(super) fn is_named(&self) -> bool {
        self.named
    }

    /// Reads the messages that arrived and applies them to the request in force. The keyboards
    /// share this thread, so what is left of a busy bus waits for the next turn.
    pub(super) fn attend(&mut self, request: &mut Request) -> Result<(), ErrorOwnMonitor> {
        for _ in 0..READS_PER_TURN {
            match self.input.read_from(&self.connection)? {
                Reading::Bytes(_) => {}
                Reading::WithoutData => break,
                Reading::ClosedState => return Err(ErrorOwnMonitor::BusClosed),
            }
            // A message larger than the buffer is dropped, so nobody can stop the service with one.
            while self.next_message(request)? || self.input.skip_first_exceeded(|_| ())?.is_some() {
            }
        }
        self.flush()
    }

    /// Handles the first complete message, if there is one.
    fn next_message(&mut self, request: &mut Request) -> Result<bool, ErrorOwnMonitor> {
        let Self {
            input,
            output,
            serial,
            reader,
            named,
            ..
        } = self;
        // Anyone can send a descriptor that nobody asked for. It is closed here.
        let mut unused: [Option<OwnedFd>; MAX_DESCRIPTORS_RECEIVED] = std::array::from_fn(|_| None);
        let handled = input.with_first_message(&mut unused, |message| {
            handle(message, request, reader, named, |reply| {
                append(output, serial, |buffer, serial| {
                    write_reply(buffer, serial, message, reply)
                })
            })
        });
        match handled {
            Err(error) if error.only_discard_a_message() => Ok(true),
            handled => handled?.transpose().map(|handled| handled.is_some()),
        }
    }

    /// Tells the reader about a key.
    pub(super) fn send_key(&mut self, key: Key, found: Translated) -> Result<(), ErrorOwnMonitor> {
        let Some(reader) = self.reader.clone() else {
            return Ok(());
        };
        self.append(|buffer, serial| write_key(buffer, serial, &reader, key, found))?;
        self.flush()
    }

    fn append(
        &mut self,
        write: impl FnOnce(&mut [u8], u32) -> Result<&[u8], ErrorCable>,
    ) -> Result<(), ErrorOwnMonitor> {
        append(&mut self.output, &mut self.serial, write)
    }

    /// Sends what fits now.
    pub(super) fn flush(&mut self) -> Result<(), ErrorOwnMonitor> {
        while !self.output.is_empty() {
            match ffi_linux::send_bytes(self.connection.as_fd(), &self.output) {
                Ok(sent) => {
                    self.output.drain(..sent);
                }
                Err(ffi_linux::Errno::INTR) => {}
                Err(ffi_linux::Errno::AGAIN) => break,
                Err(error) => return Err(ErrorOwnMonitor::System(error.into())),
            }
        }
        Ok(())
    }
}

/// Adds one complete message to the pending bytes.
fn append(
    output: &mut Vec<u8>,
    serial: &mut u32,
    write: impl FnOnce(&mut [u8], u32) -> Result<&[u8], ErrorCable>,
) -> Result<(), ErrorOwnMonitor> {
    if output.len() > PENDING_LIMIT - MESSAGE {
        return Err(ErrorOwnMonitor::ReaderTooSlow);
    }
    *serial = serial.checked_add(1).unwrap_or(1);
    let mut buffer = [0; MESSAGE];
    output.extend(write(&mut buffer, *serial)?);
    Ok(())
}

/// Classifies a message; the bus itself answers, and everybody else calls.
fn handle(
    message: &MessageText<'_>,
    request: &mut Request,
    reader: &mut Option<String>,
    named: &mut bool,
    answer: impl FnOnce(Reply) -> Result<(), ErrorOwnMonitor>,
) -> Result<(), ErrorOwnMonitor> {
    let fixed = message.masthead().fixed;
    match fixed.value_type {
        TypeMessage::Signal => follow_reader(message, request, reader),
        TypeMessage::CallMethod => {
            let reply = authorize(message, request, reader.as_deref());
            if fixed.option_flags.includes(Flags::WITHOUT_RESPONSE) {
                return Ok(());
            }
            answer(reply)
        }
        TypeMessage::ReturnMethod | TypeMessage::Error => read_answer(message, reader, named),
        TypeMessage::Unknown(_) => Ok(()),
    }
}

/// A new reader starts without anything that the previous one asked for.
fn follow_reader(
    message: &MessageText<'_>,
    request: &mut Request,
    reader: &mut Option<String>,
) -> Result<(), ErrorOwnMonitor> {
    let change = decode_change_owner(message)?;
    if let Some(change) = change.filter(|change| change.object_name == READER) {
        *reader = Some(change.owner_new.to_owned()).filter(|owner| !owner.is_empty());
        *request = Request::default();
    }
    Ok(())
}

/// Obeys only the owner of the reader's name; anybody may ask whether the service is alive.
fn authorize(message: &MessageText<'_>, request: &mut Request, reader: Option<&str>) -> Reply {
    let fields = &message.masthead().data_fields;
    let sender = fields.sender.map(StringValue::bytes);
    let interface = fields.interface.map(StringValue::bytes);
    if (interface, fields.member.map(StringValue::bytes)) == (Some(PEER), Some(b"Ping")) {
        Reply::Done
    } else if sender.is_some() && sender == reader.map(str::as_bytes) {
        obey(message, request)
    } else {
        Reply::Refused("org.freedesktop.DBus.Error.AccessDenied")
    }
}

/// Reads the answers to the requests made when connecting.
fn read_answer(
    message: &MessageText<'_>,
    reader: &mut Option<String>,
    named: &mut bool,
) -> Result<(), ErrorOwnMonitor> {
    let header = message.masthead();
    match header.data_fields.serial_response {
        // Without the rule nobody tells who the reader is, so no key would reach it.
        Some(RULE_SERIAL) if header.fixed.value_type == TypeMessage::Error => {
            return Err(ErrorOwnMonitor::RuleRefused);
        }
        // Without an owner the bus answers with an error, and there is no reader yet.
        Some(OWNER_SERIAL) => {
            let owner = decode_response_get_name_owner(message).ok();
            *reader = owner.map(str::to_owned);
        }
        Some(NAME_SERIAL) => {
            if decode_response_request_name(message)? != ResponseRequestName::OwnerPrimary {
                return Err(ErrorOwnMonitor::NameTaken);
            }
            *named = true;
        }
        _ => {}
    }
    Ok(())
}

/// Tells whether a call without arguments brings some.
fn is_malformed(message: &MessageText<'_>) -> bool {
    let header = message.masthead();
    let is_empty = header.data_fields.signature_body().bytes().is_empty();
    let has_arguments = !is_empty || header.fixed.long_body != 0;
    has_arguments
        && matches!(
            header.data_fields.member.map(StringValue::bytes),
            Some(b"GrabKeyboard" | b"UngrabKeyboard" | b"WatchKeyboard" | b"UnwatchKeyboard")
        )
}

/// Applies one call of the interface.
fn obey(message: &MessageText<'_>, request: &mut Request) -> Reply {
    let fields = &message.masthead().data_fields;
    if fields.file_path.map(DirectoryPath::bytes) != Some(MANAGER_PATH)
        || fields.interface.map(StringValue::bytes) != Some(INTERFACE.as_bytes())
    {
        return Reply::Refused("org.freedesktop.DBus.Error.UnknownMethod");
    }
    let member = fields.member.map(StringValue::bytes);
    if is_malformed(message) {
        return Reply::Refused("org.freedesktop.DBus.Error.InvalidArgs");
    }
    match member {
        Some(b"GrabKeyboard") => request.everything = true,
        Some(b"UngrabKeyboard") => request.everything = false,
        Some(b"WatchKeyboard") => request.watch = true,
        Some(b"UnwatchKeyboard") => request.watch = false,
        Some(b"SetKeyGrabs") => {
            let Some((modifiers, keystrokes)) = read_grabs(message) else {
                return Reply::Refused("org.freedesktop.DBus.Error.InvalidArgs");
            };
            request.modifiers = modifiers;
            request.keystrokes = keystrokes;
        }
        _ => return Reply::Refused("org.freedesktop.DBus.Error.UnknownMethod"),
    }
    Reply::Done
}

/// Reads both lists, or nothing if the call is malformed or too long.
fn read_grabs(message: &MessageText<'_>) -> Option<GrabLists> {
    if message.masthead().data_fields.signature_body().bytes() != b"aua(uu)" {
        return None;
    }
    let mut body = message.message_body();
    let modifiers = body
        .read_list(TypeUnique::new_item(b"au").ok()?)
        .ok()?
        .take(GRAB_LIMIT + 1)
        .map(|value| number(&value.ok()?))
        .collect::<Option<Vec<_>>>()?;
    let keystrokes = body
        .read_list(TypeUnique::new_item(b"a(uu)").ok()?)
        .ok()?
        .take(GRAB_LIMIT + 1)
        .map(|value| match value.ok()? {
            Amount::Structure(mut fields) => Some((
                number(&fields.next()?.ok()?)?,
                number(&fields.next()?.ok()?)?,
            )),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    let fits = modifiers.len() <= GRAB_LIMIT && keystrokes.len() <= GRAB_LIMIT;
    (fits && body.remaining() == 0).then_some((modifiers, keystrokes))
}

fn number(value: &Amount<'_>) -> Option<u32> {
    match value {
        Amount::U32(number) => Some(*number),
        _ => None,
    }
}

/// Writes the answer to a call.
fn write_reply<'b>(
    buffer: &'b mut [u8],
    serial: u32,
    call: &MessageText<'_>,
    reply: Reply,
) -> Result<&'b [u8], ErrorCable> {
    let header = call.masthead();
    let (kind, name_error) = match reply {
        Reply::Done => (TypeMessage::ReturnMethod, None),
        Reply::Refused(name) => (TypeMessage::Error, Some(StringValue::of_text(name))),
    };
    let fields = DataFields {
        destination: header.data_fields.sender,
        serial_response: Some(header.fixed.serial),
        name_error,
        ..DataFields::default()
    };
    WriterMessage::new_item(
        buffer,
        OrderBytes::Small,
        kind,
        Flags::default(),
        serial,
        &fields,
    )?
    .complete()
}

/// Writes the `KeyEvent` signal for the reader alone.
fn write_key<'b>(
    buffer: &'b mut [u8],
    serial: u32,
    reader: &str,
    key: Key,
    found: Translated,
) -> Result<&'b [u8], ErrorCable> {
    let fields = DataFields {
        file_path: Some(DirectoryPath::new_instance(MANAGER_PATH)?),
        interface: Some(StringValue::of_text(INTERFACE)),
        member: Some(StringValue::of_text("KeyEvent")),
        destination: Some(StringValue::of_text(reader)),
        signature: Some(MethodSignature::new_instance(b"buuuq")?),
        ..DataFields::default()
    };
    let mut signal = WriterMessage::event_signal(buffer, OrderBytes::Small, serial, &fields)?;
    let body = signal.message_body();
    body.write_boolean(!key.pressed)?;
    body.write_u32(key.state)?;
    body.write_u32(key.symbol)?;
    body.write_u32(found.character)?;
    // The compositors send the XKB code, eight above the kernel's.
    body.write_u16(key.code.saturating_add(8))?;
    signal.complete()
}

#[cfg(test)]
mod test_suite;
