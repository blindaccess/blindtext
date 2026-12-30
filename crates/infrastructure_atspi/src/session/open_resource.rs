//! Session opening and selection of the thread that receives the loop's notices.

use std::os::unix::fs::MetadataExt;
use std::time::{Duration, Instant};

use infrastructure_dbus::{
    ConnectionUnix, ErrorLoop, InputConnection, LoopDbus, MessageText, Reception, RequestBus,
    authenticate_connection, decode_response_hello,
};

use super::{BYTES_AUTHENTICATION, ErrorSession, OptionsSession, SessionBus};

impl SessionBus {
    /// connects to `addresses`, authenticates, starts the loop and greets with `Hello`.
    ///
    /// `signals` receives each signal on the loop's thread and cannot block or reserve memory.
    ///
    /// # Errors
    /// any failure of connection, authentication, loop or greeting.
    pub fn open_resource<F>(
        addresses: &str,
        deadline: Duration,
        signals: F,
    ) -> Result<Self, ErrorSession>
    where
        F: FnMut(&MessageText<'_>) + Send + 'static,
    {
        Self::open_with(addresses, deadline, OptionsSession::bus(), signals)
    }

    /// same as [`open_resource`](Self::open_resource), with the loop sizes and the greeting at choice.
    ///
    /// # Errors
    /// any failure of connection, authentication, loop or greeting.
    pub fn open_with<F>(
        addresses: &str,
        deadline: Duration,
        options: OptionsSession,
        signals: F,
    ) -> Result<Self, ErrorSession>
    where
        F: FnMut(&MessageText<'_>) + Send + 'static,
    {
        Self::open_with_consumer(
            addresses,
            deadline,
            options,
            signals,
            std::thread::current(),
        )
    }

    /// The connection to a bus whose results and signals are for another thread.
    pub(crate) fn open_bus_for<F>(
        addresses: &str,
        deadline: Duration,
        signals: F,
        consumer: std::thread::Thread,
    ) -> Result<Self, ErrorSession>
    where
        F: FnMut(&MessageText<'_>) + Send + 'static,
    {
        Self::open_with_consumer(
            addresses,
            deadline,
            OptionsSession::bus(),
            signals,
            consumer,
        )
    }

    pub(crate) fn open_direct_for(
        addresses: &str,
        deadline: Duration,
        consumer: std::thread::Thread,
    ) -> Result<Self, ErrorSession> {
        Self::open_with_consumer(
            addresses,
            deadline,
            OptionsSession::straight(),
            |_| {},
            consumer,
        )
    }

    fn open_with_consumer<F>(
        addresses: &str,
        deadline: Duration,
        options: OptionsSession,
        signals: F,
        consumer: std::thread::Thread,
    ) -> Result<Self, ErrorSession>
    where
        F: FnMut(&MessageText<'_>) + Send + 'static,
    {
        let upper_bound = Instant::now()
            .checked_add(deadline)
            .ok_or(ErrorLoop::TimeoutInvalid)?;
        let uid = std::fs::metadata("/proc/self")
            .map_err(ErrorSession::Uid)?
            .uid();
        let mut connection = ConnectionUnix::establish_connection(addresses, upper_bound)?;
        let mut storage = vec![0_u8; BYTES_AUTHENTICATION];
        let mut reception = Reception::new(&mut storage);
        let descriptors =
            authenticate_connection(&mut connection, uid, true, &mut reception, upper_bound)?;
        let input_entry = InputConnection::new(reception, descriptors);
        let (threadlet, client) =
            LoopDbus::fire(options.event_loop, connection, &input_entry, signals)?;
        // the owner of the client is this thread: if it sleeps with `park_timeout`, results wake it
        // just like the bus events.
        client.register_consumer(consumer);
        let mut session = Self {
            threadlet,
            client,
            name_unique: String::new(),
            deadline,
            limit: None,
            context: 0,
            batch_next: 0,
        };
        if options.greet {
            session.name_unique = session.greet()?;
        }
        Ok(session)
    }

    fn greet(&mut self) -> Result<String, ErrorSession> {
        self.call_bus(RequestBus::Hello, |correspondence| {
            Ok(decode_response_hello(correspondence)?.to_owned())
        })
    }
}
