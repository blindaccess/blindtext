//! Who holds the keyboard monitor and whether Orca is running (f08.002).
//!
//! Its own connection to the session bus subscribes to `NameOwnerChanged` and reports when the
//! keyboard monitor becomes free and when Orca's service appears or leaves. The reader's loop
//! decides what to do with each notice; here the fact is only copied into a fixed ring, without
//! polling.
//!
//! The subscription is set up with `Hello` before `AddMatch`: without greeting, the bus rejects the
//! rule with `AccessDenied` and sends no signal (see
//! `docs/mediciones/2026-11-21-senales-bus-sesion.md`).

use std::os::unix::fs::MetadataExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::Thread;
use std::time::{Duration, Instant};

use concurrency::{Consumer, ErrorCreationRing, Reading, create_ring};
use infrastructure_dbus::{
    ClientLoop, ConfigurationLoop, ConnectionUnix, EndRequest, ErrorAuthenticationConnection,
    ErrorConnection, ErrorLoop, ErrorOwner, ErrorResponse, IdentifierRequest, InputConnection,
    LoopDbus, MessageText, OrderBytes, Reception, RequestBus, ThreadLoop, authenticate_connection,
    decode_change_owner, decode_response_name_has_owner,
};
use thiserror::Error;

mod clipboard;
// Keep what the bus says of the other reader.
mod other_reader;
// Serve version and introspection on the reader's session name.
mod reader_control;
// Describe reader modules consistently for discovery and dispatch.
mod reader_control_api;
// Manage ownership of the reader during replacement.
mod reader_ownership;
pub use clipboard::{
    CAPACITY_COPY, ClipboardEdit, ClipboardEditState, ClipboardProvider, RequestClipboard,
    RequestClipboardEdit, StateClipboard,
};
pub use other_reader::OrcaNow;
use other_reader::{NAMES, OtherReader};
pub use reader_control::ReaderControlAction;
pub use reader_ownership::ReaderOwnershipError;

/// The keyboard monitor's name: the reader that captures the keyboard claims it.
pub const NAME_MONITOR: &str = "org.gnome.Orca.KeyboardMonitor";
/// The name under which Orca 48 and earlier announce themselves on the session bus.
pub const NAME_ORCA: &str = "org.gnome.Orca.Service";
/// The name under which Orca 51 announces itself.
pub const NAME_ORCA_1: &str = "org.gnome.Orca1.Service";

/// The rule that subscribes to owner changes of any bus name.
const RULE: &str = "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged'";
/// How long the connection, authentication and startup replies are waited for.
const TIMEOUT: Duration = Duration::from_secs(2);
/// The authentication buffer, before the loop takes the connection.
pub(crate) const BYTES_AUTHENTICATION: usize = 64 * 1024;

/// Why the session bus could not be watched.
#[derive(Debug, Error)]
pub enum ErrorWatcher {
    #[error("convivencia.sin_bus: falta DBUS_SESSION_BUS_ADDRESS")]
    WithoutBus,
    #[error("convivencia.uid: {0}")]
    Uid(#[source] std::io::Error),
    #[error("convivencia.conexion: {0}")]
    Connection(#[from] ErrorConnection),
    #[error("convivencia.autenticacion: {0}")]
    Authentication(#[from] ErrorAuthenticationConnection),
    #[error("convivencia.lazo: {0}")]
    ReaderLoop(#[from] ErrorLoop),
    #[error("convivencia.cable: {0}")]
    Cable(#[from] infrastructure_dbus::ErrorCable),
    #[error("convivencia.senal: {0}")]
    Proprietor(#[from] ErrorOwner),
    #[error("convivencia.respuesta: {0}")]
    Response(#[from] ErrorResponse),
    #[error("convivencia.error_remoto: {0}")]
    ErrorRemote(String),
    #[error("convivencia.sin_respuesta: el pedido terminó en {0:?}")]
    WithoutResponse(EndRequest),
    #[error("convivencia.plazo: la respuesta no llegó a tiempo")]
    Deadline,
    #[error("convivencia.anillo: {0}")]
    Ring(#[from] ErrorCreationRing),
}

/// The context of the subscription to the copies, when it is asked again.
const RULE_CONTEXT: u64 = 7;
/// Pause before asking again for a subscription that the bus refused.
const PAUSE_OF_RULE: Duration = Duration::from_secs(5);

/// The time of the last copy. A burst of them only leaves the last one, which is the one that says
/// whether something was copied after a key.
struct LastCopy {
    since: Instant,
    /// Nanoseconds since then, or zero before the first copy.
    after: AtomicU64,
}

impl LastCopy {
    fn new() -> Self {
        Self {
            since: Instant::now(),
            after: AtomicU64::new(0),
        }
    }

    fn note(&self, now: Instant) {
        let after = now.saturating_duration_since(self.since).as_nanos();
        let after = u64::try_from(after).unwrap_or(u64::MAX).max(1);
        self.after.store(after, Ordering::Release);
    }

    fn look(&self) -> Option<Instant> {
        let after = self.after.load(Ordering::Acquire);
        (after > 0)
            .then(|| self.since.checked_add(Duration::from_nanos(after)))
            .flatten()
    }
}

/// The subscription to the copies, which the bus may refuse for a while.
enum CopyRule {
    Kept,
    Asked(IdentifierRequest),
    Refused { ask_at: Instant },
}

/// The session bus connection that delivers notices on the loop's thread.
pub struct Watcher {
    client: ClientLoop,
    threadlet: Option<ThreadLoop>,
    reader_replaced: Arc<AtomicBool>,
    other: Arc<OtherReader>,
    copies: Arc<LastCopy>,
    copy_rule: CopyRule,
    control_commands: Consumer<ReaderControlAction>,
}

impl Watcher {
    /// When something was copied for the last time.
    #[must_use]
    pub fn last_copy(&self) -> Option<Instant> {
        self.copies.look()
    }

    /// Whether the bus has closed the connection.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.client.is_closed()
    }

    /// Asks again, without waiting, for the subscription to the copies that the bus refused.
    pub fn keep_copies_watched(&mut self) {
        match self.copy_rule {
            CopyRule::Kept => {}
            CopyRule::Refused { ask_at } if Instant::now() < ask_at => {}
            CopyRule::Refused { .. } => {
                let asked =
                    self.client
                        .send_request(RULE_CONTEXT, Some(TIMEOUT), |buffer, serial| {
                            RequestBus::AddMatch(clipboard::RULE)
                                .author(buffer, OrderBytes::Small, serial)
                                .map(<[u8]>::len)
                        });
                self.copy_rule = asked.map_or_else(|_| CopyRule::refused(), CopyRule::Asked);
            }
            CopyRule::Asked(id) => {
                let mut end = None;
                self.client.collect_if(
                    |context| context == RULE_CONTEXT,
                    |answer| end = (answer.identifier() == id).then(|| answer.end_point()),
                );
                match end {
                    None => {}
                    Some(EndRequest::Response) => self.copy_rule = CopyRule::Kept,
                    Some(_) => self.copy_rule = CopyRule::refused(),
                }
            }
        }
    }

    // Pass one accepted command to the reader without blocking its loop.
    pub fn next_control(&mut self) -> Option<ReaderControlAction> {
        if let Reading::Element(command) = self.control_commands.receive() {
            if self.control_commands.there_is_pending() {
                std::thread::current().unpark();
            }
            Some(command)
        } else {
            None
        }
    }

    /// Tells whether Orca is there now, and whether the keyboard was released since the last look.
    #[must_use]
    pub fn look_at_orca(&self) -> OrcaNow {
        self.other.look()
    }

    /// Closes the connection and waits for the loop thread.
    pub fn shut(mut self) {
        self.complete();
    }

    fn complete(&mut self) {
        let _ = self.client.shut();
        if let Some(threadlet) = self.threadlet.take() {
            let _ = threadlet.stop_and_wait();
        }
    }

    /// A call to the bus itself, waiting for its reply and reading it without copying it.
    fn invoke<R>(
        &mut self,
        context: u64,
        submission: RequestBus<'_>,
        read_from: impl FnOnce(&MessageText<'_>) -> Result<R, ErrorWatcher>,
    ) -> Result<R, ErrorWatcher> {
        let upper_bound = Instant::now() + TIMEOUT;
        self.client
            .send_request(context, Some(TIMEOUT), |buffer_data, serial| {
                submission
                    .author(buffer_data, OrderBytes::Small, serial)
                    .map(<[u8]>::len)
            })?;
        let mut read_from = Some(read_from);
        let mut fetched_value: Option<Result<R, ErrorWatcher>> = None;
        loop {
            let pickup = self.client.gather(|completed_record| {
                fetched_value = resolve_value(completed_record, context, &mut read_from);
            });
            if let Some(outcome) = fetched_value.take() {
                return outcome;
            }
            if pickup.closed_item || !self.client.wait_results(upper_bound)? {
                return Err(ErrorWatcher::Deadline);
            }
        }
    }

    // Learn which names of Orca had an owner before the signals began.
    fn ask_orca(&mut self) -> Result<(), ErrorWatcher> {
        for (index, name) in NAMES.into_iter().enumerate() {
            let has_owner = self.invoke(1, RequestBus::NameHasOwner(name), |response| {
                Ok(decode_response_name_has_owner(response)?)
            })?;
            self.other.answer(index, has_owner);
        }
        Ok(())
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.complete();
    }
}

impl CopyRule {
    fn refused() -> Self {
        Self::Refused {
            ask_at: Instant::now() + PAUSE_OF_RULE,
        }
    }
}

/// The result of the request that corresponds to `contexto`; if this one is finished, it is its
/// own.
pub(crate) fn resolve_value<R>(
    completed_record: &infrastructure_dbus::RequestFinished<'_>,
    context: u64,
    read_from: &mut Option<impl FnOnce(&MessageText<'_>) -> Result<R, ErrorWatcher>>,
) -> Option<Result<R, ErrorWatcher>> {
    if completed_record.context() != context {
        return None;
    }
    let read_from = read_from.take()?;
    Some(match completed_record.end_point() {
        EndRequest::Response => match completed_record.correspondence() {
            Ok(correspondence) => read_from(&correspondence),
            Err(error) => Err(ErrorWatcher::Cable(error)),
        },
        EndRequest::ErrorRemote => Err(ErrorWatcher::ErrorRemote(name_remote(completed_record))),
        other_item => Err(ErrorWatcher::WithoutResponse(other_item)),
    })
}

/// The remote error name of a rejected request, for the error message.
fn name_remote(completed_record: &infrastructure_dbus::RequestFinished<'_>) -> String {
    completed_record.correspondence().map_or_else(
        |_| "error remoto sin mensaje".to_owned(),
        |correspondence| {
            let data_fields = &correspondence.masthead().data_fields;
            data_fields.name_error.map_or_else(
                || "error remoto sin nombre".to_owned(),
                |object_name| String::from_utf8_lossy(object_name.bytes()).into_owned(),
            )
        },
    )
}

// Connect and authenticate with one bus before its loop takes over.
pub(crate) fn connect_bus<'a>(
    addresses: &str,
    storage: &'a mut [u8],
) -> Result<(ConnectionUnix, InputConnection<'a>), ErrorWatcher> {
    let upper_bound = Instant::now() + TIMEOUT;
    let uid = std::fs::metadata("/proc/self")
        .map_err(ErrorWatcher::Uid)?
        .uid();
    let mut connection = ConnectionUnix::establish_connection(addresses, upper_bound)?;
    let mut reception = Reception::new_instance(storage);
    let descriptors =
        authenticate_connection(&mut connection, uid, true, &mut reception, upper_bound)?;
    Ok((
        connection,
        InputConnection::new_instance(reception, descriptors),
    ))
}

/// Connects to the session bus, subscribes to owner changes and finds out whether Orca is running
/// now. What happens in the bus wakes `reader`, which may not be the thread that connects.
///
/// # Errors
/// The session bus is missing, the connection or authentication fails, or the bus rejects the
/// subscription.
pub fn watch(reader: &Thread) -> Result<Watcher, ErrorWatcher> {
    let addresses =
        std::env::var("DBUS_SESSION_BUS_ADDRESS").map_err(|_| ErrorWatcher::WithoutBus)?;
    let mut storage = vec![0_u8; BYTES_AUTHENTICATION];
    let (connection, input_entry) = connect_bus(&addresses, &mut storage)?;
    // Keep the replacement signal independent of the event ring capacity.
    let reader_replaced = Arc::new(AtomicBool::new(false));
    let other = Arc::new(OtherReader::default());
    let copies = Arc::new(LastCopy::new());
    let (commands, control_commands) = create_ring(reader_control::CONTROL_CAPACITY)?;
    let (threadlet, client) = LoopDbus::fire_with_methods(
        ConfigurationLoop::default(),
        connection,
        &input_entry,
        notify_changes(
            reader.clone(),
            Arc::clone(&copies),
            Arc::clone(&reader_replaced),
            Arc::clone(&other),
        ),
        reader_control::ReaderControl::new(commands, reader.clone()),
    )?;
    let mut watcher = Watcher {
        client,
        threadlet: Some(threadlet),
        reader_replaced,
        other,
        copies,
        copy_rule: CopyRule::Kept,
        control_commands,
    };
    watcher.invoke(2, RequestBus::Hello, |_| Ok(()))?;
    watcher.invoke(3, RequestBus::AddMatch(RULE), |_| Ok(()))?;
    watcher.ask_orca()?;
    if watcher
        .invoke(3, RequestBus::AddMatch(clipboard::RULE), |_| Ok(()))
        .is_err()
    {
        watcher.copy_rule = CopyRule::refused();
    }
    watcher.client.register_consumer(reader.clone());
    Ok(watcher)
}

/// The signal function: notes each change that matters and wakes the reader.
fn notify_changes(
    screen_reader: Thread,
    copies: Arc<LastCopy>,
    reader_replaced: Arc<AtomicBool>,
    other: Arc<OtherReader>,
) -> impl FnMut(&MessageText<'_>) + Send + 'static {
    move |event_signal| {
        if reader_ownership::lost_reader_name(event_signal) {
            reader_replaced.store(true, Ordering::Release);
            screen_reader.unpark();
        }
        if clipboard::notifies_change(event_signal) {
            copies.note(Instant::now());
            screen_reader.unpark();
        } else if let Ok(Some(change)) = decode_change_owner(event_signal)
            && other.note(&change)
        {
            screen_reader.unpark();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // However many copies come before anyone looks, the time is the one of the last.
    #[test]
    fn a_burst_of_copies_leaves_the_last_one() {
        let copies = LastCopy::new();
        assert_eq!(copies.look(), None);
        let start = copies.since;
        for copy in 1..100 {
            copies.note(start + Duration::from_millis(copy));
        }
        assert_eq!(copies.look(), Some(start + Duration::from_millis(99)));
        copies.note(start);
        assert!(copies.look().is_some());
    }
}
