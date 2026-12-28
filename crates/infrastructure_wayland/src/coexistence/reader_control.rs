//! Describe and serve the reader's session D-Bus object.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::thread::Thread;

use concurrency::Producer;
use domain::TextFixed;
use infrastructure_dbus::{
    DataFields, DirectoryPath, ErrorCable, Flags, MessageText, MethodResponder, MethodSignature,
    OrderBytes, StringValue, TypeMessage, WriterMessage,
};

use super::reader_control_api::{ControlMethod, ControlObject};
use super::reader_ownership::READER_NAME;

// Bound spoken messages and the number of accepted commands.
const RELEASE_VERSION: &str = include_str!("../../../../VERSION");
const MESSAGE_LIMIT: usize = 512;
pub(super) const CONTROL_CAPACITY: usize = 8;
const INVALID_ARGUMENTS: &str = "org.freedesktop.DBus.Error.InvalidArgs";

// Return protocol data or a standard D-Bus error.
#[derive(Clone, Copy)]
enum ControlReply {
    Empty,
    Text(&'static str),
    Introspection(ControlObject),
    Error(&'static str),
    Accepted(bool),
}

impl ControlReply {
    // Describe the complete reply body in its D-Bus header.
    fn signature(&self) -> Result<Option<MethodSignature<'static>>, ErrorCable> {
        match self {
            Self::Text(_) | Self::Introspection(_) => MethodSignature::new_instance(b"s").map(Some),
            Self::Accepted(_) => MethodSignature::new_instance(b"b").map(Some),
            Self::Error(_) | Self::Empty => Ok(None),
        }
    }
}

// Carry bounded commands into the reader loop without allocating per message.
#[expect(
    clippy::large_enum_variant,
    reason = "session message storage stays inline"
)]
pub enum ReaderControlAction {
    Present(TextFixed<MESSAGE_LIMIT>),
    Quit,
    ReloadPreferences,
}

impl ReaderControlAction {
    // Tell whether nothing that comes later will be done.
    const fn ends_the_reader(&self) -> bool {
        matches!(self, Self::Quit | Self::ReloadPreferences)
    }
}

// Hold each command until the caller's acknowledgement has left the socket queue.
pub(super) struct ReaderControl {
    commands: Producer<ReaderControlAction>,
    /// Each command with how many acknowledgements have to go out before it, its own included.
    waiting: VecDeque<(usize, ReaderControlAction)>,
    /// Acknowledgements in the socket queue.
    queued: usize,
    /// The reader has been told to end, so it will do nothing else.
    ending: bool,
    reader_thread: Thread,
}

impl ReaderControl {
    // Share a fixed command budget with the reader thread.
    pub(super) fn new(commands: Producer<ReaderControlAction>, reader_thread: Thread) -> Self {
        Self {
            commands,
            waiting: VecDeque::with_capacity(CONTROL_CAPACITY),
            queued: 0,
            ending: false,
            reader_thread,
        }
    }

    // Give the reader the commands that wait for no other acknowledgement.
    fn publish(&mut self) {
        let mut is_new = false;
        while let Some((_, action)) = self.waiting.pop_front_if(|(before, _)| *before == 0) {
            is_new |= self.commands.transmit_message(action).is_ok();
        }
        if is_new {
            self.reader_thread.unpark();
        }
    }
}

impl MethodResponder for ReaderControl {
    // Accept calls addressed to the reader's shared name on the session bus.
    fn reply(
        &mut self,
        call: &MessageText<'_>,
        output: &mut [u8],
        serial: u32,
    ) -> Result<usize, ErrorCable> {
        let header = call.masthead();
        let fields = &header.data_fields;
        if fields.destination.map(StringValue::bytes) != Some(READER_NAME.as_bytes()) {
            return Ok(0);
        }
        let Some(sender) = fields
            .sender
            .filter(|sender| sender.bytes().starts_with(b":"))
        else {
            return Ok(0);
        };
        let (reply, action) = select_reply(call);
        let action = action.filter(|_| {
            !self.ending
                && !self.commands.consumer_closed()
                && self.commands.occupancy() + self.waiting.len() < CONTROL_CAPACITY
        });
        let reply = match reply {
            ControlReply::Accepted(_) => ControlReply::Accepted(action.is_some()),
            response => response,
        };
        let length = write_reply(output, serial, header.fixed.serial, sender, reply)?;
        self.ending |= action
            .as_ref()
            .is_some_and(ReaderControlAction::ends_the_reader);
        // A caller that wants no answer gets none, so its command only waits for the others.
        let is_silent = header.fixed.option_flags.includes(Flags::WITHOUT_RESPONSE);
        self.queued += usize::from(!is_silent);
        self.waiting
            .extend(action.map(|action| (self.queued, action)));
        self.publish();
        Ok(length)
    }

    // A lifecycle command can now close the connection without dropping its reply.
    fn replies_sent(&mut self, count: usize) {
        self.queued = self.queued.saturating_sub(count);
        for (before, _) in &mut self.waiting {
            *before = before.saturating_sub(count);
        }
        self.publish();
    }
}

// Validate the object, method and complete argument list before replying.
fn select_reply(call: &MessageText<'_>) -> (ControlReply, Option<ReaderControlAction>) {
    let header = call.masthead();
    let fields = &header.data_fields;
    let Some(object) = fields
        .file_path
        .map(DirectoryPath::bytes)
        .and_then(ControlObject::at)
    else {
        return (
            ControlReply::Error("org.freedesktop.DBus.Error.UnknownObject"),
            None,
        );
    };
    if fields.descriptors.unwrap_or(0) != 0 {
        return (ControlReply::Error(INVALID_ARGUMENTS), None);
    }
    let method = object.method(
        fields.interface.map_or(b"".as_slice(), StringValue::bytes),
        fields.member.map_or(b"".as_slice(), StringValue::bytes),
    );
    let Some(method) = method else {
        return (
            ControlReply::Error("org.freedesktop.DBus.Error.UnknownMethod"),
            None,
        );
    };
    if matches!(method, ControlMethod::PresentMessage) {
        return match present_message(call) {
            Some(action) => (ControlReply::Accepted(true), Some(action)),
            None => (ControlReply::Error(INVALID_ARGUMENTS), None),
        };
    }
    if !fields.signature_body().bytes().is_empty() || header.fixed.long_body != 0 {
        return (ControlReply::Error(INVALID_ARGUMENTS), None);
    }
    reply_without_arguments(method, object)
}

// Map supported no-argument calls to their reply and optional command.
fn reply_without_arguments(
    method: ControlMethod,
    object: ControlObject,
) -> (ControlReply, Option<ReaderControlAction>) {
    match method {
        ControlMethod::Ping => (ControlReply::Empty, None),
        ControlMethod::Introspect => (ControlReply::Introspection(object), None),
        ControlMethod::GetVersion => (ControlReply::Text(RELEASE_VERSION.trim()), None),
        ControlMethod::Quit => (
            ControlReply::Accepted(true),
            Some(ReaderControlAction::Quit),
        ),
        ControlMethod::ReloadPreferences => (
            ControlReply::Accepted(true),
            Some(ReaderControlAction::ReloadPreferences),
        ),
        ControlMethod::PresentMessage => (ControlReply::Error(INVALID_ARGUMENTS), None),
    }
}

// Decode one nonempty UTF-8 string within the spoken message budget.
fn present_message(call: &MessageText<'_>) -> Option<ReaderControlAction> {
    if call.masthead().data_fields.signature_body().bytes() != b"s" {
        return None;
    }
    let mut body = call.message_body();
    let text = body.read_string().and_then(StringValue::spoken_text).ok()?;
    if body.remaining() != 0 || text.trim().is_empty() || text.len() > MESSAGE_LIMIT {
        return None;
    }
    let mut message = TextFixed::new_item();
    message.write_str(text).ok()?;
    Some(ReaderControlAction::Present(message))
}

// Send the result to the bus-authenticated sender of the original call.
fn write_reply(
    output: &mut [u8],
    serial: u32,
    request_serial: u32,
    sender: StringValue<'_>,
    reply: ControlReply,
) -> Result<usize, ErrorCable> {
    let (value_type, name_error) = if let ControlReply::Error(name) = reply {
        (TypeMessage::Error, Some(StringValue::of_text(name)))
    } else {
        (TypeMessage::ReturnMethod, None)
    };
    let fields = DataFields {
        destination: Some(sender),
        serial_response: Some(request_serial),
        signature: reply.signature()?,
        name_error,
        ..DataFields::default()
    };
    let mut writer = WriterMessage::new_item(
        output,
        OrderBytes::Small,
        value_type,
        Flags::default(),
        serial,
        &fields,
    )?;
    match reply {
        ControlReply::Text(text) => writer.message_body().write_string(text)?,
        ControlReply::Introspection(object) => {
            writer
                .message_body()
                .write_string(&object.introspection())?;
        }
        ControlReply::Accepted(accepted) => writer.message_body().write_boolean(accepted)?,
        ControlReply::Error(_) | ControlReply::Empty => {}
    }
    writer.complete().map(<[u8]>::len)
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use concurrency::create_ring;

    use super::*;

    // Write a call without arguments, as the bus delivers it.
    fn call(member: &str) -> Vec<u8> {
        let path = b"/ar/blindtext/Reader";
        let interface = ControlObject::Reader.interface();
        let fields = DataFields {
            sender: Some(StringValue::of_text(":1.5")),
            ..DataFields::call_method(
                Some(READER_NAME),
                DirectoryPath::new_instance(path).unwrap(),
                interface,
                member,
                MethodSignature::new_instance(b"").unwrap(),
            )
        };
        let mut buffer = vec![0; 1024];
        let message =
            WriterMessage::call_method(&mut buffer, OrderBytes::Small, 9, &fields).unwrap();
        message.complete().unwrap().to_vec()
    }

    // Nothing is accepted after an order that ends the reader, because nobody will do it.
    #[test]
    fn nothing_is_accepted_after_the_end() {
        for first in ["Quit", "ReloadPreferences"] {
            let (commands, _reader) = create_ring(CONTROL_CAPACITY).unwrap();
            let mut control = ReaderControl::new(commands, std::thread::current());
            let accepted = [first, "Quit", "ReloadPreferences"].map(|member| {
                let bytes = call(member);
                let message = MessageText::decode_message(&bytes).unwrap();
                let mut output = [0; 1024];
                let length = control.reply(&message, &mut output, 1).unwrap();
                let answer = MessageText::decode_message(&output[..length]).unwrap();
                answer.message_body().read_boolean().unwrap()
            });
            assert_eq!(accepted, [true, false, false]);
        }
    }
}
