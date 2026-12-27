//! Optional method handling on a dedicated bus connection.

use std::collections::VecDeque;

use super::{ConfigurationLoop, ErrorLoop, LoopDbus, ThreadLoop};
use crate::{
    ClientLoop, ConnectionUnix, ErrorCable, Flags, InputConnection, MessageText, TypeMessage,
};

/// Calls that wait for room in the output, when somebody sends many at once.
const MAXIMUM_HELD: usize = 64;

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
    held: VecDeque<Box<[u8]>>,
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
        let (mut event_loop, client) = Self::new_item(configuration, connection, input_entry)?;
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
            && methods.held.len() < MAXIMUM_HELD
        {
            methods.held.push_back(message.bytes().into());
        }
    }

    // Answer the calls that waited for room, in their order.
    pub(super) fn answer_held(&mut self) {
        while let Some(call) = self.methods.as_mut().and_then(|it| it.held.pop_front()) {
            let Ok(message) = MessageText::decode_message(&call) else {
                continue;
            };
            // one that does not fit in the empty output never will
            if !self.answer(&message)
                && self.ready_state > 0
                && let Some(methods) = &mut self.methods
            {
                methods.held.push_front(call);
                return;
            }
        }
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
            self.outgoing.push(None, length);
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
