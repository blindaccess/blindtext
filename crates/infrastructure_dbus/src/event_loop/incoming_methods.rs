//! Optional method handling on a dedicated bus connection.

use super::{ConfigurationLoop, ErrorLoop, LoopDbus, ThreadLoop};
use crate::{
    ClientLoop, ConnectionUnix, ErrorCable, Flags, InputConnection, MessageText, TypeMessage,
};

// A service encodes replies and publishes accepted work after they leave the queue.
pub trait MethodResponder: Send {
    /// Encode a reply without blocking, or return zero to ignore the call.
    ///
    /// # Errors
    /// The reply did not fit the output space or could not be encoded.
    fn reply(
        &mut self,
        message: &MessageText<'_>,
        output: &mut [u8],
        serial: u32,
    ) -> Result<usize, ErrorCable>;

    /// Publish accepted work once the socket has accepted the queued replies.
    fn replies_flushed(&mut self);
}

// Keep reply serials away from the connection's initial request serials.
pub(super) struct IncomingMethods {
    responder: Box<dyn MethodResponder>,
    serial: u32,
}

impl IncomingMethods {
    pub(super) fn new(responder: impl MethodResponder + 'static) -> Self {
        Self {
            responder: Box::new(responder),
            serial: 1 << 31,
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

    // Append complete replies without publishing a partial message.
    fn queue_reply(&mut self, message: &MessageText<'_>) {
        let Some(methods) = &mut self.methods else {
            return;
        };
        let Some(output) = self.output_result.get_mut(self.ready_state..) else {
            return;
        };
        // A call that nobody answers leaves nothing to send.
        if let Ok(length @ 1..) = methods.responder.reply(message, output, methods.serial)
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
    }

    // Let control commands change reader state only after their replies were written.
    pub(super) fn confirm_method_replies(&mut self) {
        if self.ready_state == 0
            && let Some(methods) = &mut self.methods
        {
            methods.responder.replies_flushed();
        }
    }
}
