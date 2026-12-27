//! Interruption of the socket of the session that owns the captures.

use super::{ErrorLoop, ErrorShutdownMonitor, MonitorKeyboard, Shutdown, UnixStream, Weak};

pub(crate) fn close_socket(connection: &Weak<UnixStream>) -> Option<ErrorShutdownMonitor> {
    connection
        .upgrade()
        .map_or(Ok(()), |socket| socket.shutdown(Shutdown::Both))
        .err()
        .map(ErrorShutdownMonitor::from)
}

impl MonitorKeyboard {
    pub(crate) fn connection_of_shutdown(&self) -> Weak<UnixStream> {
        self.close_out.clone()
    }

    // Requests closing of the socket and of the loop without joining or destroying the native
    // owner. Both attempts run even if the first one fails.
    pub(crate) fn request_shutdown_service(
        &mut self,
    ) -> (Option<ErrorShutdownMonitor>, Option<ErrorLoop>) {
        let close_out = close_socket(&self.close_out);
        let stopping = self
            .threadlet
            .as_ref()
            .and_then(|threadlet| threadlet.halt().err());
        self.unsuccessful = true;
        (close_out, stopping)
    }
}
