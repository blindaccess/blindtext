//! Optional method handling on a dedicated bus connection.

use std::collections::VecDeque;

use super::outgoing::Carried;
use super::{ConfigurationLoop, ErrorLoop, LoopDbus, ThreadLoop};
use crate::{
    ClientLoop, ConnectionUnix, DataFields, ErrorCable, Flags, InputConnection, MessageText,
    OrderBytes, StringValue, TypeMessage, WriterMessage,
};

/// Calls that wait for room in the output, when somebody sends many at once.
const MAXIMUM_HELD: usize = 64;
/// Calls that are only refused when there is room. Nobody sends so many without reading.
const MAXIMUM_REFUSED: usize = 4096;
const TOO_MANY: &str = "org.freedesktop.DBus.Error.LimitsExceeded";

// A service encodes replies and publishes accepted work after each one leaves the queue.
pub trait MethodResponder: Send {
    /// Encode a reply without blocking, or return zero to ignore the call.
    ///
    /// # Errors
    /// The reply did not fit the output space, and the same call comes again when there is more, or
    /// it could not be encoded.
    fn reply(
        &mut self,
        message: &MessageText<'_>,
        output: &mut [u8],
        serial: u32,
    ) -> Result<usize, ErrorCable>;

    /// Publish the accepted work of the next replies that the socket has accepted whole.
    fn replies_sent(&mut self, count: usize);
}

// Keep reply serials away from the connection's initial request serials.
pub(super) struct IncomingMethods {
    responder: Box<dyn MethodResponder>,
    serial: u32,
    held: VecDeque<HeldCall>,
}

/// A call that waits for room in the output.
enum HeldCall {
    Whole(Box<[u8]>),
    /// Too many waited already, so its sender only gets a refusal.
    Refused {
        serial: u32,
        sender: Box<str>,
    },
}

impl HeldCall {
    // What is kept of a call, by how many wait. One that wants no answer needs no refusal.
    fn of(message: &MessageText<'_>, waiting: usize) -> Option<Self> {
        if waiting < MAXIMUM_HELD {
            return Some(Self::Whole(message.bytes().into()));
        }
        let header = message.masthead();
        let wants_answer = !header.fixed.option_flags.includes(Flags::WITHOUT_RESPONSE);
        if waiting >= MAXIMUM_REFUSED || !wants_answer {
            return None;
        }
        Some(Self::Refused {
            serial: header.fixed.serial,
            sender: header.data_fields.sender?.spoken_text().ok()?.into(),
        })
    }
}

// Tell the sender of a call that too many waited.
fn write_refusal(
    output: &mut [u8],
    serial: u32,
    (call, sender): (u32, &str),
) -> Result<usize, ErrorCable> {
    let fields = DataFields {
        destination: Some(StringValue::of_text(sender)),
        serial_response: Some(call),
        name_error: Some(StringValue::of_text(TOO_MANY)),
        ..DataFields::default()
    };
    let (kind, flags) = (TypeMessage::Error, Flags::default());
    WriterMessage::new(output, OrderBytes::Small, (kind, flags), serial, &fields)?
        .complete()
        .map(<[u8]>::len)
}

impl IncomingMethods {
    pub(super) fn new(responder: impl MethodResponder + 'static) -> Self {
        Self {
            responder: Box::new(responder),
            serial: 1 << 31,
            held: VecDeque::new(),
        }
    }
}

impl LoopDbus {
    /// Launch a bus service with the existing bounded socket output queue.
    ///
    /// # Errors
    /// The connection loop could not be created or started.
    pub fn fire_with_methods(
        configuration: ConfigurationLoop,
        connection: ConnectionUnix,
        input_entry: &InputConnection<'_>,
        signals: impl FnMut(&MessageText<'_>) + Send + 'static,
        responder: impl MethodResponder + 'static,
    ) -> Result<(ThreadLoop, ClientLoop), ErrorLoop> {
        let (mut event_loop, client) = Self::new(configuration, connection, input_entry)?;
        event_loop.methods = Some(IncomingMethods::new(responder));
        Ok((event_loop.start(signals, || (None, false))?, client))
    }

    // Leave signal-only connections on their existing dispatch path.
    pub(super) fn dispatch_incoming(
        &mut self,
        message: &MessageText<'_>,
        signals: &mut dyn FnMut(&MessageText<'_>),
    ) {
        match message.masthead().fixed.value_type {
            TypeMessage::Signal => signals(message),
            TypeMessage::CallMethod => self.queue_reply(message),
            _ => {}
        }
    }

    // Answer a call, or keep it for when its answer fits.
    fn queue_reply(&mut self, message: &MessageText<'_>) {
        let waits = |methods: &IncomingMethods| !methods.held.is_empty();
        if (self.methods.as_ref().is_some_and(waits) || !self.answer(message))
            && let Some(methods) = &mut self.methods
        {
            let held = HeldCall::of(message, methods.held.len());
            methods.held.extend(held);
        }
    }

    // Answer the calls that waited for room, in their order.
    pub(super) fn answer_held(&mut self) {
        while let Some(call) = self.methods.as_mut().and_then(|it| it.held.pop_front()) {
            let is_answered = match &call {
                HeldCall::Whole(bytes) => {
                    MessageText::decode_message(bytes).map_or(true, |message| self.answer(&message))
                }
                HeldCall::Refused { serial, sender } => self.refuse(*serial, sender),
            };
            // one that does not fit in the empty output never will
            if !is_answered
                && self.ready_state > 0
                && let Some(methods) = &mut self.methods
            {
                methods.held.push_front(call);
                return;
            }
        }
    }

    // Refuse a call that found too many before it. Tells whether there was room.
    fn refuse(&mut self, call: u32, sender: &str) -> bool {
        let Some(methods) = &mut self.methods else {
            return true;
        };
        let output = self.output_result.get_mut(self.ready_state..);
        let written = write_refusal(output.unwrap_or_default(), methods.serial, (call, sender));
        if let Ok(length) = written {
            self.ready_state = self.ready_state.saturating_add(length);
            self.outgoing.push(Carried::Refusal, length);
            methods.serial = methods.serial.wrapping_add(1).max(1 << 31);
        }
        !matches!(written, Err(ErrorCable::BufferInsufficient { .. }))
    }

    // Append a complete reply without publishing a partial message. Tells whether there was room.
    fn answer(&mut self, message: &MessageText<'_>) -> bool {
        let Some(methods) = &mut self.methods else {
            return true;
        };
        let Some(output) = self.output_result.get_mut(self.ready_state..) else {
            return true;
        };
        let reply = methods.responder.reply(message, output, methods.serial);
        // A call that nobody answers leaves nothing to send.
        if let Ok(length @ 1..) = reply
            && length <= output.len()
            && !message
                .masthead()
                .fixed
                .option_flags
                .includes(Flags::WITHOUT_RESPONSE)
        {
            self.ready_state = self.ready_state.saturating_add(length);
            self.outgoing.push(Carried::Answer, length);
            methods.serial = methods.serial.wrapping_add(1).max(1 << 31);
        }
        !matches!(reply, Err(ErrorCable::BufferInsufficient { .. }))
    }

    // Let control commands change reader state only after their replies were written.
    pub(super) fn confirm_method_replies(&mut self, answers: usize) {
        if answers > 0
            && let Some(methods) = &mut self.methods
        {
            methods.responder.replies_sent(answers);
        }
    }
}
