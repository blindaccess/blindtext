//! Keyboard monitor with an exclusive connection to the session bus.
//!
//! Open, close and drop belong to the control thread: they may allocate and wait. Authentication
//! and RPC have a total limit; launching the loop and its join use the current API, without
//! promising a hard deadline against the system scheduler. `siguiente_evento` does not wait or
//! allocate. Optional shortcuts are fixed on open. Reconfiguration is scheduled and attended
//! explicitly in control, without waiting for RPC. The getter only collects results; it does not
//! start sends or manage timers.

// Keeping inline change names allows full errors without allocating on input.
#![allow(clippy::result_large_err)]

use std::net::Shutdown;
use std::os::fd::BorrowedFd;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

use concurrency::{Consumer, ErrorCreationRing, ErrorSending, Producer, create_ring};
use infrastructure_dbus::{
    AnswerCount, ChangeOwner, ClientLoop, ConfigurationLoop, ConnectionUnix, DataFields,
    DirectoryPath, EndRequest, ErrorAuthenticationConnection, ErrorCable, ErrorConnection,
    ErrorLoop, ErrorOwner, ErrorResponse, InputConnection, LoopDbus, MessageText, MethodSignature,
    ObjectDiagnostic, OrderBytes, Reception, RequestBus, ResponseRequestName, ThreadLoop,
    WriterMessage, authenticate_connection, decode_change_owner, decode_response_empties,
    decode_response_get_name_owner, decode_response_hello, decode_response_ping,
    decode_response_request_name, validate_name_bus,
};
use thiserror::Error;

use crate::capture::{CaptureTotal, StateCaptureKeyboard, write_capture_total};
use crate::chords::ExplicitChords;
use crate::identity::{ErrorIdentityCompositor, TrustedOwner};
use crate::keyboard::{self, ErrorEventKeyboard};
use crate::pane::WindowShortcuts;
use crate::shortcuts::{BYTES_MESSAGE, BYTES_WITH_CHORDS, MasksLock, measure_set_key_grabs};
use crate::state_snapshot::{ErrorCapacityShortcuts, SnapshotShortcuts};
use crate::update_response::{self, ErrorUpdateShortcuts};

mod close_out;
mod configuration;
mod received_key;
pub(crate) use close_out::close_socket;
pub use configuration::ConfigurationMonitor;
pub(crate) use received_key::ReceivedKey;

const NAME_PERMISSION: &str = "org.gnome.Orca.KeyboardMonitor";
const NAME_MANAGER: &str = "org.freedesktop.a11y.Manager";
const DO_NOT_QUEUE: u32 = 4;
const MATCH_OWNER: &str = "type='signal',sender='org.freedesktop.DBus',path='/org/freedesktop/DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.freedesktop.a11y.Manager'";
// Seven for opening, five for identity and one for initial shortcuts.
const MAXIMUM_RPC: u64 = 13;
const MAXIMUM_NAME: usize = 255;
const TIMEOUT_CAPTURE: Duration = Duration::from_secs(5);
const CAPTURE_EXPIRED: u64 = u64::MAX;

// The deadline is nanoseconds from a shared monotonic origin. Zero is inactive; MAX is terminal.
// The CAS decides whether the renewal or the expiry won.
struct GuardCapture {
    origin_state: Instant,
    deadline: AtomicU64,
    close_out: OnceLock<Option<ErrorShutdownMonitor>>,
}

impl GuardCapture {
    fn new_instance() -> Self {
        Self {
            origin_state: Instant::now(),
            deadline: AtomicU64::new(0),
            close_out: OnceLock::new(),
        }
    }

    fn renew(&self, activate: bool) -> Result<(), ErrorMonitorKeyboard> {
        loop {
            let previous = self.deadline.load(Ordering::Acquire);
            if previous == CAPTURE_EXPIRED {
                return Err(self.error_expiry());
            }
            if !activate && previous == 0 {
                return Err(ErrorMonitorKeyboard::Configuration);
            }
            let currently = self.origin_state.elapsed().as_nanos();
            if previous != 0 && currently >= u128::from(previous) {
                return Err(self.error_expiry());
            }
            let new_item = currently
                .checked_add(TIMEOUT_CAPTURE.as_nanos())
                .and_then(|input_value| u64::try_from(input_value).ok())
                .filter(|input_value| *input_value < CAPTURE_EXPIRED)
                .ok_or(ErrorMonitorKeyboard::Deadline)?;
            if self
                .deadline
                .compare_exchange(previous, new_item, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return Ok(());
            }
        }
    }

    fn disarm(&self) -> bool {
        loop {
            let deadline = self.deadline.load(Ordering::Acquire);
            if deadline == CAPTURE_EXPIRED
                || (deadline != 0 && self.origin_state.elapsed().as_nanos() >= u128::from(deadline))
            {
                return false;
            }
            if self
                .deadline
                .compare_exchange(deadline, 0, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return true;
            }
        }
    }

    fn expired_deadline(&self) -> bool {
        let deadline = self.deadline.load(Ordering::Acquire);
        deadline == CAPTURE_EXPIRED
            || (deadline != 0 && self.origin_state.elapsed().as_nanos() >= u128::from(deadline))
    }

    fn error_expiry(&self) -> ErrorMonitorKeyboard {
        ErrorMonitorKeyboard::CaptureExpired {
            close_out: self.close_out.get().copied().flatten(),
        }
    }

    fn watch(&self, shut: impl FnOnce() -> std::io::Result<()>) -> (Option<Instant>, bool) {
        loop {
            let deadline = self.deadline.load(Ordering::Acquire);
            if deadline == 0 {
                return (None, false);
            }
            if deadline == CAPTURE_EXPIRED {
                return (None, true);
            }
            let Some(upper_bound) = self
                .origin_state
                .checked_add(Duration::from_nanos(deadline))
            else {
                return (None, true);
            };
            if Instant::now() < upper_bound {
                return (Some(upper_bound), false);
            }
            if self
                .deadline
                .compare_exchange(
                    deadline,
                    CAPTURE_EXPIRED,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_ok()
            {
                let _ = self
                    .close_out
                    .set(shut().err().map(ErrorShutdownMonitor::from));
                return (None, true);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum SourceRpc {
    Bus,
    Manager,
}

/// Connection names are copied once, with no shared mutable strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NameUniqueInline {
    bytes: [u8; MAXIMUM_NAME],
    sequence_length: usize,
}

impl NameUniqueInline {
    fn new_item(object_name: &str) -> Result<Self, ErrorResponse> {
        if !object_name.starts_with(':')
            || object_name.len() > MAXIMUM_NAME
            || validate_name_bus(object_name.as_bytes()).is_err()
        {
            return Err(ErrorResponse::NameUniqueInvalid);
        }
        let mut outcome = Self {
            bytes: [0; MAXIMUM_NAME],
            sequence_length: object_name.len(),
        };
        outcome.bytes[..object_name.len()].copy_from_slice(object_name.as_bytes());
        Ok(outcome)
    }

    #[must_use]
    pub fn spoken_text(&self) -> &str {
        // nuevo copia exclusivamente utf8 validado y estos campos son privados.
        std::str::from_utf8(&self.bytes[..self.sequence_length]).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangeOwnerInline {
    pub previous: Option<NameUniqueInline>,
    pub new_item: Option<NameUniqueInline>,
}

impl ChangeOwnerInline {
    fn desde(change_event: ChangeOwner<'_>) -> Result<Self, ErrorResponse> {
        let transform = |object_name: &str| {
            if object_name.is_empty() {
                Ok(None)
            } else {
                NameUniqueInline::new_item(object_name).map(Some)
            }
        };
        Ok(Self {
            previous: transform(change_event.owner_previous)?,
            new_item: transform(change_event.owner_new)?,
        })
    }
}

/// Signal failure, copyable and stored only once by the callback.
#[allow(clippy::large_enum_variant)] // payload inline preasignado; no box en input.
#[derive(Debug, Clone, Copy, Error)]
pub enum ErrorReceptionMonitor {
    #[error("teclado.evento")]
    EventValue(#[source] ErrorEventKeyboard),
    #[error("teclado.propietario_malformado")]
    Proprietor(#[source] ErrorOwner),
    #[error("teclado.nombre_propietario_invalido")]
    NameOwner(#[source] ErrorResponse),
    #[error("teclado.manager_cambio_propietario")]
    ChangeOwner(ChangeOwnerInline),
    #[error("teclado.eventos_desbordados")]
    Overflowed,
    #[error("teclado.receptor_cerrado")]
    ReceiverClosed,
    #[error("teclado.aviso")]
    Notice(#[source] ErrorShutdownMonitor),
}

/// Copyable detail of the close; keeps the class and errno without allocating in the callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("teclado.cierre: {class_kind:?} ({errno:?})")]
pub struct ErrorShutdownMonitor {
    pub class_kind: std::io::ErrorKind,
    pub errno: Option<i32>,
}

impl From<std::io::Error> for ErrorShutdownMonitor {
    fn from(error: std::io::Error) -> Self {
        Self {
            class_kind: error.kind(),
            errno: error.raw_os_error(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct FailureReceptionMonitor {
    failure: ErrorReceptionMonitor,
    close_out: Option<ErrorShutdownMonitor>,
}

impl FailureReceptionMonitor {
    fn error(self) -> ErrorMonitorKeyboard {
        match self.close_out {
            Some(close_out) => ErrorMonitorKeyboard::ReceptionANDShutdown {
                failure: self.failure,
                close_out,
            },
            None => ErrorMonitorKeyboard::Reception(self.failure),
        }
    }
}

#[derive(Debug, Error)]
#[error("teclado.error_remoto: {object_name}")]
pub struct ErrorRemoteMonitor {
    pub object_name: String,
    pub spoken_text: Option<String>,
}

#[allow(clippy::large_enum_variant)] // conserva el fallo copiable sin reservar en input.
#[derive(Debug, Error)]
pub enum ErrorMonitorKeyboard {
    #[error("teclado.capacidad_atajos")]
    CapacityShortcuts(#[from] ErrorCapacityShortcuts),
    #[error("teclado.actualizacion")]
    Update {
        #[source]
        failure: ErrorUpdateShortcuts,
        close_out: Option<ErrorShutdownMonitor>,
    },
    #[error("teclado.envio_actualizacion")]
    SendingUpdate {
        #[source]
        source_object: ErrorLoop,
        close_out: Option<ErrorShutdownMonitor>,
    },
    #[error("teclado.configuracion")]
    Configuration,
    #[error("teclado.uid")]
    Uid(#[source] std::io::Error),
    #[error("teclado.identidad_compositor: {source_object}")]
    IdentityCompositor {
        #[source]
        source_object: ErrorIdentityCompositor,
        close_out: Option<ErrorShutdownMonitor>,
    },
    #[error("teclado.conexion")]
    Connection(#[from] ErrorConnection),
    #[error("teclado.autenticacion")]
    Authentication(#[from] ErrorAuthenticationConnection),
    #[error("teclado.anillo")]
    Ring(#[from] ErrorCreationRing),
    #[error("teclado.lazo")]
    ReaderLoop(#[from] ErrorLoop),
    #[error("teclado.cable")]
    Cable(#[from] ErrorCable),
    #[error("teclado.respuesta")]
    Response(#[from] ErrorResponse),
    #[error("teclado.ocupado")]
    Busy,
    #[error("teclado.request_name_inesperado: {0:?}")]
    NameUnexpected(ResponseRequestName),
    #[error("teclado.manager_ausente")]
    ManagerAbsent(#[source] ErrorRemoteMonitor),
    /// The target does not offer `WatchKeyboard` in this opening; it is not a permanent detection.
    #[error("teclado.monitor_no_disponible")]
    MonitorNoAvailable(#[source] ErrorRemoteMonitor),
    #[error("teclado.remitente_respuesta_inesperado")]
    SenderResponseUnexpected,
    #[error("teclado.remoto")]
    Remote(#[source] ErrorRemoteMonitor),
    #[error("teclado.plazo")]
    Deadline,
    #[error("teclado.captura_vencida: {close_out:?}")]
    CaptureExpired {
        #[source]
        close_out: Option<ErrorShutdownMonitor>,
    },
    #[error("teclado.cerrado")]
    ClosedState,
    #[error("teclado.pedido_terminado: {0:?}")]
    EndRequest(EndRequest),
    #[error("teclado.recepcion")]
    Reception(#[source] ErrorReceptionMonitor),
    #[error("teclado.recepcion_y_cierre")]
    ReceptionANDShutdown {
        #[source]
        failure: ErrorReceptionMonitor,
        close_out: ErrorShutdownMonitor,
    },
    #[error("teclado.detencion")]
    Stopping {
        failure: ErrorReceptionMonitor,
        close_out: Option<ErrorShutdownMonitor>,
        #[source]
        source_object: ErrorLoop,
    },
}

#[derive(Default)]
struct StateMonitor {
    own_service: bool,
    explicit_chords: ExplicitChords,
    answers: OnceLock<AnswerCount>,
    asset_owner: OnceLock<NameUniqueInline>,
    // Only the callback writes; get does not block and set has no other writer.
    error: OnceLock<FailureReceptionMonitor>,
}

impl StateMonitor {
    fn served_by(own_service: bool) -> Self {
        Self {
            own_service,
            ..Self::default()
        }
    }

    fn fail_operation(
        &self,
        failure: &ErrorReceptionMonitor,
        shut: impl FnOnce() -> std::io::Result<()>,
    ) {
        // Sole writer: asks for the shutdown, then publishes the failure and the result together.
        // It does not wait for the peer nor join the thread: the loop sees the end and the control
        // joins it.
        let close_out = shut().err().map(ErrorShutdownMonitor::from);
        let _ = self.error.set(FailureReceptionMonitor {
            failure: *failure,
            close_out,
        });
    }
}

fn process_signal(
    correspondence: &MessageText<'_>,
    current_status: &StateMonitor,
    events: &mut Producer<ReceivedKey>,
    shut: impl FnOnce() -> std::io::Result<()>,
) {
    if current_status.error.get().is_some() {
        return;
    }
    let failure = match decode_change_owner(correspondence) {
        Ok(Some(change_event)) if change_event.object_name == NAME_MANAGER => {
            Some(match ChangeOwnerInline::desde(change_event) {
                Ok(change_event) => ErrorReceptionMonitor::ChangeOwner(change_event),
                Err(error) => ErrorReceptionMonitor::NameOwner(error),
            })
        }
        Err(error) => Some(ErrorReceptionMonitor::Proprietor(error)),
        _ => None,
    };
    if let Some(failure) = failure {
        current_status.fail_operation(&failure, shut);
        return;
    }
    let Some(asset_owner) = current_status.asset_owner.get() else {
        return;
    };
    match keyboard::decode_message(correspondence, asset_owner.spoken_text()) {
        Ok(Some(input_event)) => {
            let key = ReceivedKey::new(input_event, current_status);
            if let Err(error) = events.transmit_message(key) {
                let failure = match error {
                    ErrorSending::Filled(_) => ErrorReceptionMonitor::Overflowed,
                    ErrorSending::ConsumerClosed(_) => ErrorReceptionMonitor::ReceiverClosed,
                };
                current_status.fail_operation(&failure, shut);
            }
        }
        Ok(None) => {}
        Err(error) => {
            current_status.fail_operation(&ErrorReceptionMonitor::EventValue(error), shut);
        }
    }
}

// The loop's callback remains the only writer of the reception failure.
fn process_signal_with_notice(
    correspondence: &MessageText<'_>,
    current_status: &StateMonitor,
    events: &mut Producer<ReceivedKey>,
    mut shut: impl FnMut() -> std::io::Result<()>,
    notify: &mut impl FnMut() -> std::io::Result<()>,
) {
    process_signal(correspondence, current_status, events, &mut shut);
    if let Err(error) = notify()
        && current_status.error.get().is_none()
    {
        current_status.fail_operation(&ErrorReceptionMonitor::Notice(error.into()), shut);
    }
}

/// Local state of the change registry, confirmed only when a valid reply is processed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateShortcuts {
    pub limit_pending: Option<Instant>,
    pub in_flight: bool,
    pub sent_items: u64,
    pub confirmed_items: u64,
}

/// Operation sent to the compositor, still pending a valid reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationControlKeyboard {
    Shortcuts,
    CaptureTotal(bool),
}

/// States already observed for both operations; it is not a query to the compositor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateControlKeyboard {
    pub shortcuts: StateShortcuts,
    pub capture: StateCaptureKeyboard,
    /// The expiry invalidates the last confirmation without asserting that `UngrabKeyboard`
    /// arrived. It signals that the last confirmation no longer guarantees a current capture.
    pub capture_expired: bool,
    /// Class/errno of the shutdown that closed the expired capture, if it failed.
    pub shutdown_capture: Option<ErrorShutdownMonitor>,
    pub in_flight: Option<OperationControlKeyboard>,
    pub sent_items: u64,
    pub confirmed_items: u64,
}

#[derive(Debug, Clone, Copy)]
struct RequestControlKeyboard {
    context: u64,
    operation: OperationControlKeyboard,
}

#[derive(Debug, Clone, Copy)]
struct FailureUpdateMonitor {
    failure: ErrorUpdateShortcuts,
    close_out: Option<ErrorShutdownMonitor>,
}

impl FailureUpdateMonitor {
    fn new_item(
        failure: &ErrorUpdateShortcuts,
        shut: impl FnOnce() -> std::io::Result<()>,
    ) -> Self {
        // Requests close before the owner publishes the local diagnostic.
        let close_out = shut().err().map(ErrorShutdownMonitor::from);
        Self {
            failure: *failure,
            close_out,
        }
    }

    fn error(self) -> ErrorMonitorKeyboard {
        ErrorMonitorKeyboard::Update {
            failure: self.failure,
            close_out: self.close_out,
        }
    }
}

/// Optional reception; the failed cut keeps the event within the result.
pub type ResultEventWithCutoff<V, A> =
    Result<Option<crate::EventWithCutoff<V, A>>, ErrorMonitorKeyboard>;

/// Exclusive connection and loop; drop waits for its own thread, outside input.
pub struct MonitorKeyboard {
    threadlet: Option<ThreadLoop>,
    client: ClientLoop,
    events: Consumer<ReceivedKey>,
    current_status: Arc<StateMonitor>,
    unsuccessful: bool,
    context: u64,
    close_out: Weak<UnixStream>,
    pending: SnapshotShortcuts,
    pane: WindowShortcuts,
    control_in_flight: Option<RequestControlKeyboard>,
    capture: CaptureTotal,
    guard: Arc<GuardCapture>,
    control_sent: u64,
    control_confirmed: u64,
    sent_items: u64,
    confirmed_items: u64,
    confirmed_at: u64,
    failure_update: Option<FailureUpdateMonitor>,
}

impl MonitorKeyboard {
    /// Opens and prepares only a passive watch, with no captures or shortcuts.
    /// # Errors
    /// Fails due to configuration, connection, authentication, name taken or RPC.
    pub fn open_resource(
        direction_value: &str,
        config: ConfigurationMonitor,
        upper_bound: Instant,
    ) -> Result<Self, ErrorMonitorKeyboard> {
        Self::open_with_notice(direction_value, config, upper_bound, || Ok(()))
    }

    /// Opens a passive watch and invokes the notice after processing each signal of the loop. The
    /// notice may be grouped and may also occur for ignored signals: it does not represent one
    /// keyboard event per call. It may run before the opening returns.
    ///
    /// The callback runs on the loop's thread: it must not allocate, block, wait, destroy the
    /// monitor or join threads. It must avoid panics; they are not caught. The caller prepares its
    /// resources in control and keeps the necessary ones alive.
    ///
    /// To sleep, clear the notice descriptor before draining events until `None`, and wait with
    /// epoll on both that notice and `descriptor_resultados_control`. Also consume the control
    /// results notice with `atender_control` before waiting: `siguiente_evento` collects replies
    /// but does not clear that descriptor. The signal notice does not cover loop closes or RPC
    /// replies from control. A panic does not ensure a final notice; if shutdown fails, it does not
    /// guarantee a wake-up either.
    ///
    /// # Errors
    /// Keeps opening and RPC errors. A failed notice requests shutdown and publishes its class and
    /// errno as a reception error, except a previous failure.
    pub fn open_with_notice<F>(
        direction_value: &str,
        config: ConfigurationMonitor,
        upper_bound: Instant,
        mut notify: F,
    ) -> Result<Self, ErrorMonitorKeyboard>
    where
        F: FnMut() -> std::io::Result<()> + Send + 'static,
    {
        if !(1..=4096).contains(&config.capacity_events) {
            return Err(ErrorMonitorKeyboard::Configuration);
        }
        remaining(upper_bound)?;
        let uid = std::fs::metadata("/proc/self")
            .map_err(ErrorMonitorKeyboard::Uid)?
            .uid();
        let mut connection = ConnectionUnix::establish_connection(direction_value, upper_bound)?;
        let mut authentication = vec![0_u8; 64 * 1024];
        let mut reception = Reception::new_instance(&mut authentication);
        let descriptors =
            authenticate_connection(&mut connection, uid, false, &mut reception, upper_bound)?;
        // Dup owned by the authenticated socket: shutdown also affects the loop's fd. Creating and
        // destroying the handle belongs to control; the callback never joins.
        let close_out = Arc::new(UnixStream::from(
            connection
                .as_fd()
                .try_clone_to_owned()
                .map_err(ErrorConnection::Platform)?,
        ));
        let input_entry = InputConnection::new_instance(reception, descriptors);
        let (mut send_events, events) = create_ring(config.capacity_events)?;
        let current_status = Arc::new(StateMonitor::served_by(config.own_service));
        let state_callback = Arc::clone(&current_status);
        let shutdown_control = Arc::downgrade(&close_out);
        let shutdown_guard = Arc::clone(&close_out);
        let shutdown_callback = close_out;
        let guard = Arc::new(GuardCapture::new_instance());
        let guard_loop = Arc::clone(&guard);
        let configuration = ConfigurationLoop {
            requests: 1,
            orders: 4,
            bytes_message: BYTES_WITH_CHORDS,
            bytes_output: BYTES_WITH_CHORDS,
            bytes_reception: 16384,
        };
        let (threadlet, client) = LoopDbus::launch_with_guard(
            configuration,
            connection,
            &input_entry,
            move |correspondence| {
                process_signal_with_notice(
                    correspondence,
                    &state_callback,
                    &mut send_events,
                    || shutdown_callback.shutdown(Shutdown::Both),
                    &mut notify,
                );
            },
            move || guard_loop.watch(|| shutdown_guard.shutdown(Shutdown::Both)),
        )?;
        let _ = current_status.answers.set((&client).into());
        let mut monitor = Self {
            threadlet: Some(threadlet),
            client,
            events,
            current_status,
            unsuccessful: false,
            context: 0,
            close_out: shutdown_control,
            pending: SnapshotShortcuts::default(),
            pane: WindowShortcuts::default(),
            control_in_flight: None,
            capture: CaptureTotal::default(),
            guard,
            control_sent: 0,
            control_confirmed: 0,
            sent_items: 0,
            confirmed_items: 0,
            confirmed_at: 0,
            failure_update: None,
        };
        let prepared_item = monitor.prepare(upper_bound);
        monitor.keep_cause(prepared_item)?;
        Ok(monitor)
    }

    // Choose the cause of a failed opening.
    fn keep_cause(
        &mut self,
        prepared: Result<(), ErrorMonitorKeyboard>,
    ) -> Result<(), ErrorMonitorKeyboard> {
        // The rejection already closed the socket and marked it failed: do not replace its cause
        // with Closed. A signal or timeout failure keeps precedence.
        let rejected = matches!(
            &prepared,
            Err(ErrorMonitorKeyboard::IdentityCompositor { .. })
        );
        if !rejected || self.current_status.error.get().is_some() || self.guard.expired_deadline() {
            // Preserves the callback's failure even if its shutdown interrupted the initial RPC.
            self.check_reception()?;
        }
        prepared
    }

    /// Opens with `NumLock` and `CapsLock` variants explicitly given by the caller. It does not
    /// discover the XKB map nor change keysyms; also supply alternative symbols. Numeric masks must
    /// come from this session's compositor/map. Opening reserves header space for a unique name of
    /// 255 bytes before connecting; it may reject a table that would fit with a shorter real owner.
    /// # Errors
    /// Rejects excessive lists or messages locally before connecting or claiming names. Keeps the
    /// opening, identity, serialization and RPC errors.
    pub fn open_with_shortcuts(
        direction_value: &str,
        config: ConfigurationMonitor,
        modifiers: &[u32],
        keystrokes: &[(u32, u32)],
        masks: MasksLock,
        upper_bound: Instant,
    ) -> Result<Self, ErrorMonitorKeyboard> {
        Self::open_with_record(
            direction_value,
            config,
            modifiers,
            keystrokes,
            Some(masks),
            upper_bound,
        )
    }

    /// Opens with exact pairs, without adding implicit lock variants. The caller may supply here
    /// all the variants it has already prepared.
    /// # Errors
    /// The same errors and local validation as `abrir_con_atajos`.
    pub fn open_with_shortcuts_exact(
        direction_value: &str,
        config: ConfigurationMonitor,
        modifiers: &[u32],
        keystrokes: &[(u32, u32)],
        upper_bound: Instant,
    ) -> Result<Self, ErrorMonitorKeyboard> {
        Self::open_with_record(
            direction_value,
            config,
            modifiers,
            keystrokes,
            None,
            upper_bound,
        )
    }

    /// Opens with the exact initial capture and notifies the signals received by the monitor. The
    /// table is validated before connecting; `SetKeyGrabs` is confirmed before returning.
    /// # Errors
    /// Keeps capacity, opening, identity, RPC and notice-callback errors.
    pub fn open_with_shortcuts_exact_with_notice<F>(
        direction_value: &str,
        config: ConfigurationMonitor,
        modifiers: &[u32],
        keystrokes: &[(u32, u32)],
        upper_bound: Instant,
        notify: F,
    ) -> Result<Self, ErrorMonitorKeyboard>
    where
        F: FnMut() -> std::io::Result<()> + Send + 'static,
    {
        Self::open_with_record_with_notice(
            direction_value,
            config,
            modifiers,
            keystrokes,
            None,
            upper_bound,
            notify,
        )
    }

    /// Explicit alias of `abrir_con_atajos`, with masks supplied by the caller.
    /// # Errors
    /// The same errors and local validation as `abrir_con_atajos`.
    pub fn open_with_shortcuts_and_locks(
        direction_value: &str,
        config: ConfigurationMonitor,
        modifiers: &[u32],
        keystrokes: &[(u32, u32)],
        masks: MasksLock,
        upper_bound: Instant,
    ) -> Result<Self, ErrorMonitorKeyboard> {
        Self::open_with_shortcuts(
            direction_value,
            config,
            modifiers,
            keystrokes,
            masks,
            upper_bound,
        )
    }

    fn prepare_shortcuts(
        destination: &str,
        modifiers: &[u32],
        keystrokes: &[(u32, u32)],
        masks: Option<MasksLock>,
    ) -> Result<SnapshotShortcuts, ErrorMonitorKeyboard> {
        let mut candidate = SnapshotShortcuts::default();
        candidate.copy_from(modifiers, keystrokes, masks)?;
        let metric = measure_set_key_grabs(destination, modifiers, keystrokes, masks)?;
        if metric.bytes_required > BYTES_MESSAGE {
            return Err(ErrorCapacityShortcuts::MessageExceeded {
                bytes_required: metric.bytes_required,
                bytes_available: BYTES_MESSAGE,
                keystrokes_emitted: metric.keystrokes_emitted,
                bytes_destination: destination.len(),
            }
            .into());
        }
        Ok(candidate)
    }

    fn open_with_record(
        direction_value: &str,
        config: ConfigurationMonitor,
        modifiers: &[u32],
        keystrokes: &[(u32, u32)],
        masks: Option<MasksLock>,
        upper_bound: Instant,
    ) -> Result<Self, ErrorMonitorKeyboard> {
        Self::open_with_record_with_notice(
            direction_value,
            config,
            modifiers,
            keystrokes,
            masks,
            upper_bound,
            || Ok(()),
        )
    }

    fn open_with_record_with_notice<F>(
        direction_value: &str,
        config: ConfigurationMonitor,
        modifiers: &[u32],
        keystrokes: &[(u32, u32)],
        masks: Option<MasksLock>,
        upper_bound: Instant,
        notify: F,
    ) -> Result<Self, ErrorMonitorKeyboard>
    where
        F: FnMut() -> std::io::Result<()> + Send + 'static,
    {
        remaining(upper_bound)?;
        // The unique name is still unknown: reserve the maximum header before opening.
        let mut destination_maximum = [b'a'; MAXIMUM_NAME];
        destination_maximum[..3].copy_from_slice(b":1.");
        let destination_maximum = std::str::from_utf8(&destination_maximum)
            .map_err(|_| ErrorMonitorKeyboard::Configuration)?;
        let mut candidate =
            Self::prepare_shortcuts(destination_maximum, modifiers, keystrokes, masks)?;
        let mut monitor = Self::open_with_notice(direction_value, config, upper_bound, notify)?;
        let asset_owner = monitor
            .current_status
            .asset_owner
            .get()
            .copied()
            .ok_or(ErrorMonitorKeyboard::Configuration)?;
        candidate.set_explicit_chords(monitor.current_status.explicit_chords.needed());
        monitor.rpc(
            upper_bound,
            SourceRpc::Manager,
            |buffer_data, serial| candidate.author(buffer_data, serial, asset_owner.spoken_text()),
            |correspondence| Ok(decode_response_empties(correspondence)?),
        )?;
        monitor.check_reception()?;
        Ok(monitor)
    }

    /// Replaces the last pending change without postponing its original ten-ms window.
    ///
    /// Belongs to control. Stores at most 256 original entries of each list; the full expanded
    /// message must also fit in 4096 bytes with the real destination. Excess returns the required
    /// bytes and the emitted pairs without modifying what is pending. `None` keeps exact pairs;
    /// `Some` expands masks. Does not query the compositor nor send yet. `ahora` must be monotonic.
    ///
    /// # Errors
    /// Keeps the previous change on invalid capacity or deadline, or on a serialization error.
    pub fn schedule_shortcuts(
        &mut self,
        modifiers: &[u32],
        keystrokes: &[(u32, u32)],
        masks: Option<MasksLock>,
        currently: Instant,
    ) -> Result<(), ErrorMonitorKeyboard> {
        self.check_reception()?;
        let asset_owner = self
            .current_status
            .asset_owner
            .get()
            .ok_or(ErrorMonitorKeyboard::Configuration)?;
        let mut candidate =
            Self::prepare_shortcuts(asset_owner.spoken_text(), modifiers, keystrokes, masks)?;
        candidate.set_explicit_chords(self.current_status.explicit_chords.needed());
        self.pane
            .schedule(currently)
            .map_err(|_| ErrorMonitorKeyboard::Deadline)?;
        self.pending = candidate;
        Ok(())
    }

    /// Sets the last total-capture target without waiting or sending it yet.
    ///
    /// Belongs to control. Keeps changes made during an in-flight request. Releasing total capture
    /// keeps the initial grabs and watch; it does not by itself implement the learning modes.
    ///
    /// # Errors
    /// Returns the monitor's terminal failure, without changing the target.
    pub fn schedule_capture_total(&mut self, activate: bool) -> Result<(), ErrorMonitorKeyboard> {
        self.check_reception()?;
        let in_flight = self.capture_in_flight();
        self.capture.schedule(activate, in_flight);
        Ok(())
    }

    /// Explicitly renews the deadline of an active or in-flight capture.
    /// # Errors
    /// Rejects renewals with no capture, expired, or when notifying the loop fails.
    pub fn renew_capture_total(&mut self) -> Result<(), ErrorMonitorKeyboard> {
        self.check_reception()?;
        self.guard.renew(false)?;
        if let Err(source_object) = self.client.wake_guard() {
            return Err(self.failure_of_sending(source_object));
        }
        Ok(())
    }

    /// Compatibility: serves all control and returns only the grab state.
    ///
    /// Whoever programs total capture must use `estado_control` to learn the global occupancy.
    /// # Errors
    /// Keeps the errors of `atender_control`.
    pub fn handle_shortcuts(
        &mut self,
        currently: Instant,
        timeout_rpc: Duration,
    ) -> Result<StateShortcuts, ErrorMonitorKeyboard> {
        self.handle_control(currently, timeout_rpc)?;
        Ok(self.state_shortcuts())
    }

    /// Collects results and sends at most one operation, without waiting for a reply.
    ///
    /// Pending capture takes precedence over expired grabs, but does not interrupt the in-flight
    /// request. Even releasing may wait for the reply, the deadline and the owner's service. The
    /// getter does not start sends: the owner must attend the result descriptor and grab expiry.
    /// The capture expires without owner intervention and must be renewed explicitly. The loop
    /// closes the connection on expiry. Close and drop belong to control.
    ///
    /// # Errors
    /// A terminal failure requests the monitor's own shutdown before publishing the error. A zero
    /// or unrepresentable deadline is rejected locally without changing pending items.
    pub fn handle_control(
        &mut self,
        currently: Instant,
        timeout_rpc: Duration,
    ) -> Result<StateControlKeyboard, ErrorMonitorKeyboard> {
        self.check_reception()?;
        if timeout_rpc.is_zero() || Instant::now().checked_add(timeout_rpc).is_none() {
            return Err(ErrorMonitorKeyboard::Deadline);
        }
        if let Err(source_object) = self.client.consume_notice() {
            return Err(self.failure_of_sending(source_object));
        }
        self.collect_control()?;
        if self.control_in_flight.is_none() {
            let operation = self
                .capture
                .pending()
                .map(OperationControlKeyboard::CaptureTotal)
                .or_else(|| {
                    self.pane
                        .expired_deadline(currently)
                        .then_some(OperationControlKeyboard::Shortcuts)
                });
            if let Some(operation) = operation {
                self.send_control(operation, timeout_rpc)?;
            }
        }
        Ok(self.state_control())
    }

    fn send_control(
        &mut self,
        operation: OperationControlKeyboard,
        deadline: Duration,
    ) -> Result<(), ErrorMonitorKeyboard> {
        let Some(context) = self.context.checked_add(1) else {
            return Err(self.fail_update(&ErrorUpdateShortcuts::ContextExhausted));
        };
        let asset_owner = self
            .current_status
            .asset_owner
            .get()
            .copied()
            .ok_or(ErrorMonitorKeyboard::Configuration)?;
        if operation == OperationControlKeyboard::CaptureTotal(true) {
            self.guard.renew(true)?;
            if let Err(source_object) = self.client.wake_guard() {
                return Err(self.failure_of_sending(source_object));
            }
        }
        let pending = &self.pending;
        if let Err(source_object) = self.client.send_request(
            context,
            Some(deadline),
            |buffer_data, serial| match operation {
                OperationControlKeyboard::Shortcuts => {
                    pending.author(buffer_data, serial, asset_owner.spoken_text())
                }
                OperationControlKeyboard::CaptureTotal(activate) => {
                    write_capture_total(buffer_data, serial, asset_owner.spoken_text(), activate)
                }
            },
        ) {
            return Err(self.failure_of_sending(source_object));
        }
        self.context = context;
        self.control_in_flight = Some(RequestControlKeyboard { context, operation });
        self.control_sent = self.control_sent.saturating_add(1);
        match operation {
            OperationControlKeyboard::Shortcuts => {
                self.sent_items = self.sent_items.saturating_add(1);
                self.pane.confirm_sending();
            }
            OperationControlKeyboard::CaptureTotal(_) => self.capture.sent_item(),
        }
        Ok(())
    }

    /// Grab state already observed; counters and in-flight include only `SetKeyGrabs`.
    #[must_use]
    pub fn state_shortcuts(&self) -> StateShortcuts {
        StateShortcuts {
            limit_pending: self.pane.upper_bound(),
            in_flight: self
                .control_in_flight
                .is_some_and(|request| request.operation == OperationControlKeyboard::Shortcuts),
            sent_items: self.sent_items,
            confirmed_items: self.confirmed_items,
        }
    }

    /// Last valid confirmation and current target; does not collect nor query the compositor. A
    /// terminal error invalidates its use as a description of a live connection.
    #[must_use]
    pub fn state_control(&self) -> StateControlKeyboard {
        StateControlKeyboard {
            shortcuts: self.state_shortcuts(),
            capture: self.capture.current_status(self.capture_in_flight()),
            capture_expired: self.guard.expired_deadline(),
            shutdown_capture: self.guard.close_out.get().copied().flatten(),
            in_flight: self.control_in_flight.map(|request| request.operation),
            sent_items: self.control_sent,
            confirmed_items: self.control_confirmed,
        }
    }

    fn capture_in_flight(&self) -> Option<bool> {
        self.control_in_flight
            .and_then(|request| match request.operation {
                OperationControlKeyboard::CaptureTotal(activate) => Some(activate),
                OperationControlKeyboard::Shortcuts => None,
            })
    }

    /// Compatibility: result descriptor shared by grabs and capture.
    #[must_use]
    pub fn descriptor_results_shortcuts(&self) -> BorrowedFd<'_> {
        self.descriptor_results_control()
    }

    /// Descriptor to wake control; `atender_control` consumes the notice without waiting.
    #[must_use]
    pub fn descriptor_results_control(&self) -> BorrowedFd<'_> {
        self.client.descriptor_results()
    }

    fn collect_control(&mut self) -> Result<(), ErrorMonitorKeyboard> {
        let active_state = self.control_in_flight;
        let asset_owner = self
            .current_status
            .asset_owner
            .get()
            .map(|object_name| object_name.spoken_text().as_bytes());
        let mut outcome = None;
        let pickup = self.client.gather(|completed_record| {
            let Some(request) = active_state.filter(|request| {
                request.context == completed_record.context() && outcome.is_none()
            }) else {
                outcome = Some(Err(ErrorUpdateShortcuts::ContextUnexpected {
                    anticipated: active_state.map(|request| request.context),
                    delivered_value: completed_record.context(),
                }));
                return;
            };
            let validation = match completed_record.end_point() {
                EndRequest::Response | EndRequest::ErrorRemote => {
                    match completed_record.correspondence() {
                        Ok(correspondence) => {
                            if response_of_destination(&correspondence, asset_owner) {
                                update_response::decode_message(
                                    completed_record.end_point(),
                                    Some(&correspondence),
                                )
                            } else {
                                Err(ErrorUpdateShortcuts::SenderUnexpected)
                            }
                        }
                        Err(error) => Err(ErrorUpdateShortcuts::Cable(error)),
                    }
                }
                end_point => update_response::decode_message(end_point, None),
            };
            outcome = Some(validation.map(|()| (request.operation, completed_record.order())));
        });
        if let Some(outcome) = outcome {
            self.control_in_flight = None;
            match outcome {
                Ok((operation, order)) => self.confirm_control(operation, order)?,
                Err(failure) => return Err(self.fail_update(&failure)),
            }
        }
        if pickup.closed_item {
            // The channel's acquire-close makes the failure published by the callback visible.
            self.check_reception()?;
            if self.control_sent == 0 {
                self.unsuccessful = true;
                if let Some(threadlet) = &self.threadlet {
                    threadlet.halt()?;
                }
                return Err(ErrorMonitorKeyboard::ClosedState);
            }
            return Err(self.fail_update(&ErrorUpdateShortcuts::ClosedState));
        }
        self.check_reception()
    }

    // Take over what the desktop accepted.
    fn confirm_control(
        &mut self,
        operation: OperationControlKeyboard,
        order: u64,
    ) -> Result<(), ErrorMonitorKeyboard> {
        match operation {
            OperationControlKeyboard::Shortcuts => {
                self.confirmed_at = order;
                self.confirmed_items = self.confirmed_items.saturating_add(1);
            }
            OperationControlKeyboard::CaptureTotal(activate) => {
                if self.guard.expired_deadline() || (!activate && !self.guard.disarm()) {
                    return Err(self.guard.error_expiry());
                }
                self.capture.confirm(activate);
            }
        }
        self.control_confirmed = self.control_confirmed.saturating_add(1);
        Ok(())
    }

    fn fail_update(&mut self, failure: &ErrorUpdateShortcuts) -> ErrorMonitorKeyboard {
        if let Some(registration) = self.failure_update {
            return registration.error();
        }
        // The callback is the only writer; what it published stays.
        if let Some(registration) = self.current_status.error.get().copied() {
            return registration.error();
        }
        let registration = FailureUpdateMonitor::new_item(failure, || {
            // The only strong reference lives in the callback.
            self.close_out
                .upgrade()
                .map_or(Ok(()), |close_out| close_out.shutdown(Shutdown::Both))
        });
        self.failure_update = Some(registration);
        registration.error()
    }

    fn failure_of_sending(&mut self, source_object: ErrorLoop) -> ErrorMonitorKeyboard {
        match self.fail_update(&ErrorUpdateShortcuts::Sending) {
            ErrorMonitorKeyboard::Update { close_out, .. } => ErrorMonitorKeyboard::SendingUpdate {
                source_object,
                close_out,
            },
            other_item => other_item,
        }
    }

    // Basic mitigation: allowed binary of the same UID; it does not vouch for this session.
    fn verify_identity_owner(
        &mut self,
        asset_owner: &NameUniqueInline,
        upper_bound: Instant,
    ) -> Result<TrustedOwner, ErrorMonitorKeyboard> {
        let uid_expected = std::fs::metadata("/proc/self")
            .map_err(|error| self.failure_identity(ErrorIdentityCompositor::Process(error)))?
            .uid();
        let credentials = self.query_credentials_owner(asset_owner, upper_bound)?;
        let identity =
            TrustedOwner::check(credentials, uid_expected, self.current_status.own_service)
                .map_err(|source_object| self.failure_identity(source_object))?;
        remaining(upper_bound)?;
        let repeated_items = self.query_credentials_owner(asset_owner, upper_bound)?;
        if repeated_items != credentials {
            return Err(self.failure_identity(ErrorIdentityCompositor::CredentialsChanged));
        }
        if !self.owner_preserved(asset_owner, upper_bound)? {
            return Err(self.failure_identity(ErrorIdentityCompositor::OwnerChanged));
        }
        identity
            .revalidate()
            .map_err(|source_object| self.failure_identity(source_object))?;
        remaining(upper_bound)?;
        self.check_reception()?;
        (self.current_status.explicit_chords).learn(identity.explicit_chords());
        Ok(identity)
    }

    fn query_credentials_owner(
        &mut self,
        asset_owner: &NameUniqueInline,
        upper_bound: Instant,
    ) -> Result<(u32, u32), ErrorMonitorKeyboard> {
        let pid = self.administration(
            RequestBus::GetConnectionUnixProcessID(asset_owner.spoken_text()),
            upper_bound,
            |correspondence| {
                Ok(infrastructure_dbus::decode_response_credential_unix(
                    correspondence,
                )?)
            },
        )?;
        let uid = self.administration(
            RequestBus::GetConnectionUnixUser(asset_owner.spoken_text()),
            upper_bound,
            |correspondence| {
                Ok(infrastructure_dbus::decode_response_credential_unix(
                    correspondence,
                )?)
            },
        )?;
        self.check_reception()?;
        Ok((pid, uid))
    }

    fn owner_preserved(
        &mut self,
        asset_owner: &NameUniqueInline,
        upper_bound: Instant,
    ) -> Result<bool, ErrorMonitorKeyboard> {
        let current_item = self.administration(
            RequestBus::GetNameOwner(NAME_MANAGER),
            upper_bound,
            |correspondence| {
                Ok(NameUniqueInline::new_item(decode_response_get_name_owner(
                    correspondence,
                )?)?)
            },
        )?;
        self.check_reception()?;
        Ok(current_item.spoken_text() == asset_owner.spoken_text())
    }

    fn failure_identity(&mut self, source_object: ErrorIdentityCompositor) -> ErrorMonitorKeyboard {
        // Before publishing the rejection, request closing of its own socket exclusively.
        let close_out = self
            .close_out
            .upgrade()
            .map_or(Ok(()), |socket| socket.shutdown(Shutdown::Both))
            .err()
            .map(ErrorShutdownMonitor::from);
        self.unsuccessful = true;
        ErrorMonitorKeyboard::IdentityCompositor {
            source_object,
            close_out,
        }
    }

    fn prepare(&mut self, upper_bound: Instant) -> Result<(), ErrorMonitorKeyboard> {
        self.administration(RequestBus::Hello, upper_bound, |correspondence| {
            decode_response_hello(correspondence)?;
            Ok(())
        })?;
        let claimed = self.administration(
            RequestBus::RequestName(NAME_PERMISSION, DO_NOT_QUEUE),
            upper_bound,
            |correspondence| Ok(decode_response_request_name(correspondence)?),
        )?;
        match claimed {
            ResponseRequestName::OwnerPrimary => {}
            ResponseRequestName::Exists => return Err(ErrorMonitorKeyboard::Busy),
            other_item => return Err(ErrorMonitorKeyboard::NameUnexpected(other_item)),
        }
        self.administration(
            RequestBus::AddMatch(MATCH_OWNER),
            upper_bound,
            |correspondence| Ok(decode_response_empties(correspondence)?),
        )?;
        let asset_owner = self.administration(
            RequestBus::GetNameOwner(NAME_MANAGER),
            upper_bound,
            |correspondence| {
                Ok(NameUniqueInline::new_item(decode_response_get_name_owner(
                    correspondence,
                )?)?)
            },
        )?;
        // The callback never writes the target nor waits for it to be published.
        self.current_status
            .asset_owner
            .set(asset_owner)
            .map_err(|_| ErrorMonitorKeyboard::Configuration)?;
        self.check_reception()?;
        // Keep the process and executables open until the first Watch finishes.
        let identity = self.verify_identity_owner(&asset_owner, upper_bound)?;
        self.rpc(
            upper_bound,
            SourceRpc::Manager,
            |buffer_data, serial| {
                ObjectDiagnostic {
                    destination: Some(asset_owner.spoken_text()),
                    file_path: DirectoryPath::new_instance(
                        keyboard::PATH_MONITOR_KEYBOARD.as_bytes(),
                    )?,
                }
                .ping(buffer_data, OrderBytes::Small, serial)
                .map(<[u8]>::len)
            },
            |correspondence| Ok(decode_response_ping(correspondence)?),
        )?;
        let rule_set = keyboard::rule_events(asset_owner.spoken_text());
        self.administration(
            RequestBus::AddMatch(&rule_set),
            upper_bound,
            |correspondence| Ok(decode_response_empties(correspondence)?),
        )?;
        identity
            .revalidate()
            .map_err(|source_object| self.failure_identity(source_object))?;
        remaining(upper_bound)?;
        self.check_reception()?;
        self.rpc(
            upper_bound,
            SourceRpc::Manager,
            |buffer_data, serial| {
                let data_fields = DataFields::call_method(
                    Some(asset_owner.spoken_text()),
                    DirectoryPath::new_instance(keyboard::PATH_MONITOR_KEYBOARD.as_bytes())?,
                    keyboard::INTERFACE_MONITOR_KEYBOARD,
                    "WatchKeyboard",
                    MethodSignature::EMPTIES,
                );
                WriterMessage::call_method(buffer_data, OrderBytes::Small, serial, &data_fields)?
                    .complete()
                    .map(<[u8]>::len)
            },
            |correspondence| Ok(decode_response_empties(correspondence)?),
        )
        .map_err(classify_error_watch)?;
        self.check_reception()
    }

    fn administration<R>(
        &mut self,
        submission: RequestBus<'_>,
        upper_bound: Instant,
        read_from: impl FnOnce(&MessageText<'_>) -> Result<R, ErrorMonitorKeyboard>,
    ) -> Result<R, ErrorMonitorKeyboard> {
        self.rpc(
            upper_bound,
            SourceRpc::Bus,
            |buffer_data, serial| {
                submission
                    .author(buffer_data, OrderBytes::Small, serial)
                    .map(<[u8]>::len)
            },
            read_from,
        )
    }

    fn rpc<R>(
        &mut self,
        upper_bound: Instant,
        origin_state: SourceRpc,
        author: impl FnOnce(&mut [u8], u32) -> Result<usize, ErrorCable>,
        read_from: impl FnOnce(&MessageText<'_>) -> Result<R, ErrorMonitorKeyboard>,
    ) -> Result<R, ErrorMonitorKeyboard> {
        self.check_reception()?;
        // Inline copy of the destination before sending; the reply's sender is not adopted.
        let asset_owner = self.current_status.asset_owner.get().copied();
        let destination = match origin_state {
            SourceRpc::Bus => b"org.freedesktop.DBus".as_slice(),
            SourceRpc::Manager => asset_owner
                .as_ref()
                .ok_or(ErrorMonitorKeyboard::Configuration)?
                .spoken_text()
                .as_bytes(),
        };
        self.context = self
            .context
            .checked_add(1)
            .filter(|input_value| *input_value <= MAXIMUM_RPC)
            .ok_or(ErrorMonitorKeyboard::Configuration)?;
        let context = self.context;
        self.client
            .send_request(context, Some(remaining(upper_bound)?), author)?;
        let mut read_from = Some(read_from);
        loop {
            self.check_reception()?;
            let mut response = None;
            let pickup = self.client.gather(|completed_record| {
                if completed_record.context() != context {
                    return;
                }
                let Some(read_from) = read_from.take() else {
                    return;
                };
                response = Some(match completed_record.end_point() {
                    EndRequest::Response | EndRequest::ErrorRemote => completed_record
                        .correspondence()
                        .map_err(ErrorMonitorKeyboard::Cable)
                        .and_then(|correspondence| {
                            if !response_of_destination(&correspondence, Some(destination)) {
                                return Err(ErrorMonitorKeyboard::SenderResponseUnexpected);
                            }
                            if completed_record.end_point() == EndRequest::ErrorRemote {
                                Err(error_remote(&correspondence)?)
                            } else {
                                read_from(&correspondence)
                            }
                        }),
                    EndRequest::Deadline => Err(ErrorMonitorKeyboard::Deadline),
                    EndRequest::ClosedState => Err(ErrorMonitorKeyboard::ClosedState),
                    other_item => Err(ErrorMonitorKeyboard::EndRequest(other_item)),
                });
            });
            if let Some(response) = response {
                return response;
            }
            if pickup.closed_item {
                return Err(ErrorMonitorKeyboard::ClosedState);
            }
            if !self.client.wait_results(upper_bound)? {
                return Err(ErrorMonitorKeyboard::Deadline);
            }
        }
    }

    pub(crate) fn check_reception(&mut self) -> Result<(), ErrorMonitorKeyboard> {
        if self.guard.expired_deadline() {
            return Err(self.guard.error_expiry());
        }
        // Once the local failure is observed, it keeps precedence even if a signal failure arrives.
        if let Some(registration) = self.failure_update {
            return Err(registration.error());
        }
        if let Some(registration) = self.current_status.error.get().copied() {
            let error = registration.failure;
            if !self.unsuccessful {
                self.unsuccessful = true;
                if let Some(threadlet) = &self.threadlet {
                    threadlet
                        .halt()
                        .map_err(|source_object| ErrorMonitorKeyboard::Stopping {
                            failure: error,
                            close_out: registration.close_out,
                            source_object,
                        })?;
                }
            }
            return Err(registration.error());
        }
        if self.unsuccessful {
            return Err(ErrorMonitorKeyboard::ClosedState);
        }
        Ok(())
    }

    /// Applies the cut immediately after removing the event, before interpreting it. Controls must
    /// be created and destroyed outside the input thread.
    /// # Errors
    /// Returns monitor errors; the cut error travels with the event and is not lost.
    pub fn next_event_with_cutoff<
        V: application_layer::CutoffImmediate,
        A: application_layer::CutoffImmediate,
    >(
        &mut self,
        policy: domain::PolicyCutoffKeyboard,
        voice: &V,
        audio: &A,
    ) -> ResultEventWithCutoff<V::Error, A::Error> {
        Ok(self.next_event()?.map(|input_event| {
            crate::input_cutoff::cut_per_event(input_event, policy, voice, audio)
        }))
    }

    /// Closes exclusively its own connection and waits for its worker in control.
    /// # Errors
    /// Returns the loop's or its thread's errors. It has no hard join deadline.
    pub fn shut(mut self) -> Result<(), ErrorMonitorKeyboard> {
        let outcome = self.threadlet.take().map_or(Ok(()), |threadlet| {
            threadlet
                .stop_and_wait()
                .map(drop)
                .map_err(ErrorMonitorKeyboard::ReaderLoop)
        });
        outcome?;
        if self.guard.expired_deadline() {
            return Err(self.guard.error_expiry());
        }
        Ok(())
    }
}

impl Drop for MonitorKeyboard {
    fn drop(&mut self) {
        // Dropping the loop thread wakes epoll and joins the thread. Never execute it in input.
        drop(self.threadlet.take());
    }
}

fn remaining(upper_bound: Instant) -> Result<std::time::Duration, ErrorMonitorKeyboard> {
    upper_bound
        .checked_duration_since(Instant::now())
        .filter(|deadline| !deadline.is_zero())
        .ok_or(ErrorMonitorKeyboard::Deadline)
}

// The bus may reject a call directed to the manager, but must never confirm its success.
fn response_of_destination(correspondence: &MessageText<'_>, destination: Option<&[u8]>) -> bool {
    let Some(destination) = destination else {
        return false;
    };
    let masthead = correspondence.masthead();
    let sender = masthead
        .data_fields
        .sender
        .map(infrastructure_dbus::StringValue::bytes);
    let return_or_error = matches!(
        masthead.fixed.value_type,
        infrastructure_dbus::TypeMessage::ReturnMethod | infrastructure_dbus::TypeMessage::Error
    );
    return_or_error
        && (sender == Some(destination)
            || (masthead.fixed.value_type == infrastructure_dbus::TypeMessage::Error
                && sender == Some(b"org.freedesktop.DBus".as_slice())))
}

fn classify_error_watch(error: ErrorMonitorKeyboard) -> ErrorMonitorKeyboard {
    match error {
        ErrorMonitorKeyboard::Remote(remote)
            if matches!(
                remote.object_name.as_str(),
                "org.freedesktop.DBus.Error.UnknownMethod"
                    | "org.freedesktop.DBus.Error.UnknownInterface"
                    | "org.freedesktop.DBus.Error.UnknownObject"
            ) =>
        {
            ErrorMonitorKeyboard::MonitorNoAvailable(remote)
        }
        other_item => other_item,
    }
}

fn error_remote(
    correspondence: &MessageText<'_>,
) -> Result<ErrorMonitorKeyboard, ErrorMonitorKeyboard> {
    let object_name = correspondence
        .masthead()
        .data_fields
        .name_error
        .ok_or(ErrorMonitorKeyboard::Response(ErrorResponse::ErrorRemote))?
        .spoken_text()?
        .to_owned();
    let spoken_text = if correspondence
        .masthead()
        .data_fields
        .signature_body()
        .bytes()
        == b"s"
    {
        let mut message_body = correspondence.message_body();
        let spoken_text = message_body.read_string()?.spoken_text()?.to_owned();
        if message_body.remaining() != 0 {
            return Err(ErrorCable::DataLeftovers {
                remaining_excess: message_body.remaining(),
            }
            .into());
        }
        Some(spoken_text)
    } else {
        None
    };
    let absent = object_name == "org.freedesktop.DBus.Error.NameHasNoOwner";
    let remote = ErrorRemoteMonitor {
        object_name,
        spoken_text,
    };
    Ok(if absent {
        ErrorMonitorKeyboard::ManagerAbsent(remote)
    } else {
        ErrorMonitorKeyboard::Remote(remote)
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;
    use concurrency::Reading;
    use infrastructure_dbus::{Flags, StringValue, TypeMessage};

    #[test]
    fn short_api_rejects_excessive_expansion_before_connecting() {
        let outcome = MonitorKeyboard::open_with_shortcuts(
            "unix:path=/blindtext-no-existe.sock",
            ConfigurationMonitor::default(),
            &[],
            &[(0xffc1, 0); 116],
            MasksLock {
                capital_letters: 0x20,
                numeric: 0x10,
            },
            Instant::now() + Duration::from_secs(2),
        );
        assert!(matches!(
            outcome,
            Err(ErrorMonitorKeyboard::CapacityShortcuts(
                ErrorCapacityShortcuts::MessageExceeded {
                    bytes_required: 4128,
                    bytes_available: 4096,
                    keystrokes_emitted: 464,
                    bytes_destination: 255,
                }
            ))
        ));

        let modifiers = [0xFF63; 257];
        let exact = MonitorKeyboard::open_with_shortcuts_exact_with_notice(
            "unix:path=/blindtext-no-existe.sock",
            ConfigurationMonitor::default(),
            &modifiers,
            &[],
            Instant::now() + Duration::from_secs(2),
            || Ok(()),
        );
        assert!(matches!(
            exact,
            Err(ErrorMonitorKeyboard::CapacityShortcuts(
                ErrorCapacityShortcuts::CapacityExceeded {
                    amount_modifiers: 257,
                    amount_keystrokes: 0,
                    greatest: 256,
                }
            ))
        ));
    }

    #[test]
    fn storage_of_256_pairs_exact_and_of_locks_no_is_the_same_limit() {
        let length = format!(":1.{}", "a".repeat(252));
        assert!(
            MonitorKeyboard::prepare_shortcuts(&length, &[0xffe1; 256], &[(0xffc1, 0); 256], None)
                .is_ok()
        );
        assert!(
            MonitorKeyboard::prepare_shortcuts(
                &length,
                &[0xffe1; 256],
                &[(0xffc1, 0); 256],
                Some(MasksLock::default())
            )
            .is_ok()
        );
        assert!(matches!(
            MonitorKeyboard::prepare_shortcuts(&length, &[], &[(0xffc1, 0); 257], None),
            Err(ErrorMonitorKeyboard::CapacityShortcuts(
                ErrorCapacityShortcuts::CapacityExceeded { .. }
            ))
        ));
    }

    fn signal_key(sender: &str, signature: &[u8], file_path: &str, member: &str) -> Vec<u8> {
        signal_change((sender, signature), file_path, member, false)
    }

    // Write a press or a release as the compositor sends it.
    fn signal_change(
        (sender, signature): (&str, &[u8]),
        file_path: &str,
        member: &str,
        released: bool,
    ) -> Vec<u8> {
        let mut buffer_data = [0_u8; 1024];
        let mut data_fields = DataFields::event_signal(
            DirectoryPath::new_instance(file_path.as_bytes()).unwrap(),
            keyboard::INTERFACE_MONITOR_KEYBOARD,
            member,
            MethodSignature::new_instance(signature).unwrap(),
        );
        data_fields.sender = Some(StringValue::of_text(sender));
        let mut correspondence =
            WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 31, &data_fields)
                .unwrap();
        if signature == b"buuuq" {
            correspondence
                .message_body()
                .write_boolean(released)
                .unwrap();
            correspondence.message_body().write_u32(0).unwrap();
            correspondence.message_body().write_u32(97).unwrap();
            correspondence.message_body().write_u32(97).unwrap();
            correspondence.message_body().write_u16(38).unwrap();
        }
        correspondence.complete().unwrap().to_vec()
    }

    fn asset_owner(object_name: &str, previous: &str, new_item: &str, sender: &str) -> Vec<u8> {
        let mut buffer_data = [0_u8; 1024];
        let mut data_fields = DataFields::event_signal(
            DirectoryPath::new_instance(b"/org/freedesktop/DBus").unwrap(),
            "org.freedesktop.DBus",
            "NameOwnerChanged",
            MethodSignature::new_instance(b"sss").unwrap(),
        );
        data_fields.sender = Some(StringValue::of_text(sender));
        let mut correspondence =
            WriterMessage::event_signal(&mut buffer_data, OrderBytes::Small, 32, &data_fields)
                .unwrap();
        for input_value in [object_name, previous, new_item] {
            correspondence
                .message_body()
                .write_string(input_value)
                .unwrap();
        }
        correspondence.complete().unwrap().to_vec()
    }

    fn current_status() -> StateMonitor {
        let current_status = StateMonitor::default();
        current_status
            .asset_owner
            .set(NameUniqueInline::new_item(":1.42").unwrap())
            .unwrap();
        current_status
    }

    #[test]
    fn only_exact_sender_path_and_manager_member_deliver_event() {
        let current_status = current_status();
        let (mut transmit_message, mut receive) = create_ring(4).unwrap();
        for (sender, file_path, member) in [
            (":1.43", keyboard::PATH_MONITOR_KEYBOARD, "KeyEvent"),
            (NAME_MANAGER, keyboard::PATH_MONITOR_KEYBOARD, "KeyEvent"),
            (":1.42", "/otra", "KeyEvent"),
            (":1.42", keyboard::PATH_MONITOR_KEYBOARD, "Otra"),
        ] {
            let bytes = signal_key(sender, b"buuuq", file_path, member);
            process_signal(
                &MessageText::decode_message(&bytes).unwrap(),
                &current_status,
                &mut transmit_message,
                || Ok(()),
            );
        }
        assert!(matches!(receive.receive(), Reading::Blank));
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        process_signal(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || Ok(()),
        );
        let Reading::Element(ReceivedKey {
            event: input_event, ..
        }) = receive.receive()
        else {
            panic!("teclado.test_evento_ausente");
        };
        assert_eq!(input_event.symbol, 97);
        assert_eq!(input_event.source_code, 38);
        assert!(current_status.error.get().is_none());
    }

    #[test]
    fn unpublished_target_does_not_adopt_signal_sender() {
        let current_status = StateMonitor::default();
        let (mut transmit_message, mut receive) = create_ring(1).unwrap();
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        process_signal(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || Ok(()),
        );
        assert!(matches!(receive.receive(), Reading::Blank));
        assert!(current_status.asset_owner.get().is_none());
    }

    #[test]
    fn overflow_is_terminal_and_does_not_hide_release() {
        let path = keyboard::PATH_MONITOR_KEYBOARD;
        let key = |released| signal_change((":1.42", b"buuuq"), path, "KeyEvent", released);
        for released in [false, true] {
            let current_status = current_status();
            let (mut transmit_message, mut receive) = create_ring(1).unwrap();
            // the press takes the only place, and what comes after it has none
            let mut arrives = |bytes: Vec<u8>| {
                let correspondence = MessageText::decode_message(&bytes).unwrap();
                process_signal(
                    &correspondence,
                    &current_status,
                    &mut transmit_message,
                    || Ok(()),
                );
            };
            arrives(key(false));
            arrives(key(released));
            assert!(matches!(
                current_status
                    .error
                    .get()
                    .map(|registration| &registration.failure),
                Some(ErrorReceptionMonitor::Overflowed)
            ));
            let Reading::Element(first) = receive.receive() else {
                panic!("the press is missing");
            };
            assert!(!first.event.released_resource);
            // nothing enters any more, although there is room again
            arrives(key(released));
            assert!(!matches!(receive.receive(), Reading::Element(_)));
        }
    }

    #[test]
    fn closed_receiver_returns_explicit_error() {
        let current_status = current_status();
        let (mut transmit_message, receive) = create_ring(1).unwrap();
        drop(receive);
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        process_signal(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || Ok(()),
        );
        assert!(matches!(
            current_status
                .error
                .get()
                .map(|registration| &registration.failure),
            Some(ErrorReceptionMonitor::ReceiverClosed)
        ));
    }

    #[test]
    fn malformed_target_signature_preserves_decoder_error() {
        let current_status = current_status();
        let (mut transmit_message, _receive) = create_ring(1).unwrap();
        let bytes = signal_key(":1.42", b"", keyboard::PATH_MONITOR_KEYBOARD, "KeyEvent");
        process_signal(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || Ok(()),
        );
        let error = &current_status.error.get().unwrap().failure;
        assert!(matches!(
            error,
            ErrorReceptionMonitor::EventValue(ErrorEventKeyboard::SignatureInvalidates)
        ));
        assert!(
            std::error::Error::source(error)
                .unwrap()
                .is::<ErrorEventKeyboard>()
        );
    }

    #[test]
    fn authentic_manager_change_is_terminal_and_preserves_both_names() {
        let current_status = current_status();
        let (mut transmit_message, _receive) = create_ring(1).unwrap();
        for (object_name, sender) in [
            ("org.example.Otro", "org.freedesktop.DBus"),
            (NAME_MANAGER, ":1.99"),
        ] {
            let bytes = asset_owner(object_name, ":1.42", ":1.43", sender);
            process_signal(
                &MessageText::decode_message(&bytes).unwrap(),
                &current_status,
                &mut transmit_message,
                || Ok(()),
            );
            assert!(current_status.error.get().is_none());
        }
        let bytes = asset_owner(NAME_MANAGER, ":1.42", ":1.43", "org.freedesktop.DBus");
        process_signal(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || Ok(()),
        );
        let Some(ErrorReceptionMonitor::ChangeOwner(change_event)) = current_status
            .error
            .get()
            .map(|registration| &registration.failure)
        else {
            panic!("teclado.test_cambio_ausente");
        };
        assert_eq!(change_event.previous.unwrap().spoken_text(), ":1.42");
        assert_eq!(change_event.new_item.unwrap().spoken_text(), ":1.43");
        assert_eq!(
            current_status.asset_owner.get().unwrap().spoken_text(),
            ":1.42"
        );
    }

    #[test]
    fn rejects_duplicate_and_oversized_names() {
        assert!(NameUniqueInline::new_item(NAME_MANAGER).is_err());
        assert!(NameUniqueInline::new_item("").is_err());
        assert!(NameUniqueInline::new_item(&format!(":1.{}", "a".repeat(255))).is_err());
    }

    #[test]
    fn remote_error_preserves_name_and_text_without_borrowing_buffer() {
        // Pure wire bytes; they are not compositor evidence.
        let object_name = "org.freedesktop.DBus.Error.NameHasNoOwner";
        let data_fields = DataFields {
            name_error: Some(StringValue::of_text(object_name)),
            serial_response: Some(17),
            signature: Some(MethodSignature::new_instance(b"s").unwrap()),
            ..DataFields::default()
        };
        let mut buffer_data = [0_u8; 1024];
        let mut correspondence = WriterMessage::new_item(
            &mut buffer_data,
            OrderBytes::Small,
            TypeMessage::Error,
            Flags::default(),
            18,
            &data_fields,
        )
        .unwrap();
        correspondence
            .message_body()
            .write_string("teclado.test_sin_owner")
            .unwrap();
        let bytes = correspondence.complete().unwrap();
        let ErrorMonitorKeyboard::ManagerAbsent(error) =
            error_remote(&MessageText::decode_message(bytes).unwrap()).unwrap()
        else {
            panic!("teclado.test_clasificacion_remota");
        };
        assert_eq!(error.object_name, object_name);
        assert_eq!(error.spoken_text.as_deref(), Some("teclado.test_sin_owner"));
    }

    #[test]
    fn socket_failure_closes_before_consumer_checks_state() {
        use std::io::Read;
        use std::os::fd::AsFd;
        use std::time::Duration;

        let current_status = current_status();
        let (mut transmit_message, _receive) = create_ring(1).unwrap();
        let (connection, mut peer) = UnixStream::pair().unwrap();
        let close_out = UnixStream::from(connection.as_fd().try_clone_to_owned().unwrap());
        peer.set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        process_signal(
            &correspondence,
            &current_status,
            &mut transmit_message,
            || {
                panic!("teclado.test_cierre_sin_fallo");
            },
        );
        // The consumer stays stopped and the ring remains full.
        process_signal(
            &correspondence,
            &current_status,
            &mut transmit_message,
            || {
                assert!(current_status.error.get().is_none());
                close_out.shutdown(Shutdown::Both)
            },
        );
        let mut byte = [0_u8; 1];
        assert_eq!(peer.read(&mut byte).unwrap(), 0);
        // The original stays alive: EOF comes from shutdown, not from the fd's last drop.
        std::hint::black_box(&connection);
        let registration = current_status.error.get().unwrap();
        assert!(matches!(
            registration.failure,
            ErrorReceptionMonitor::Overflowed
        ));
        assert!(registration.close_out.is_none());
        process_signal(
            &correspondence,
            &current_status,
            &mut transmit_message,
            || {
                panic!("teclado.test_segundo_cierre");
            },
        );
    }

    #[test]
    fn shutdown_failure_preserves_receive_errno_kind_and_source() {
        let current_status = current_status();
        let (mut transmit_message, receive) = create_ring(1).unwrap();
        drop(receive);
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        process_signal(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || Err(std::io::Error::from_raw_os_error(9)),
        );
        let error = current_status.error.get().copied().unwrap().error();
        let ErrorMonitorKeyboard::ReceptionANDShutdown { failure, close_out } = &error else {
            panic!("teclado.test_fallo_cierre_ausente");
        };
        assert!(matches!(failure, ErrorReceptionMonitor::ReceiverClosed));
        assert_eq!(close_out.errno, Some(9));
        assert_eq!(
            close_out.class_kind,
            std::io::Error::from_raw_os_error(9).kind()
        );
        assert!(matches!(
            std::error::Error::source(&error)
                .unwrap()
                .downcast_ref::<ErrorReceptionMonitor>(),
            Some(ErrorReceptionMonitor::ReceiverClosed)
        ));
    }

    #[test]
    fn notice_observes_event_after_publication_on_same_thread() {
        let current_status = current_status();
        let (mut transmit_message, mut receive) = create_ring(1).unwrap();
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        let calls = std::cell::Cell::new(0);
        process_signal_with_notice(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || panic!("teclado.test_cierre_sin_fallo"),
            &mut || {
                // Both ends belong to this test thread; it does not steal from the real consumer.
                let Reading::Element(ReceivedKey {
                    event: input_event, ..
                }) = receive.receive()
                else {
                    panic!("teclado.test_aviso_antes_del_evento");
                };
                assert_eq!(input_event.symbol, 97);
                assert_eq!(input_event.source_code, 38);
                calls.set(calls.get() + 1);
                Ok(())
            },
        );
        assert_eq!(calls.get(), 1);
        assert!(current_status.error.get().is_none());
    }

    #[test]
    fn empty_notice_preserves_delivery_and_reports_ignored_signals() {
        let current_status = current_status();
        let (mut transmit_message, mut receive) = create_ring(1).unwrap();
        let valid_state = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        process_signal_with_notice(
            &MessageText::decode_message(&valid_state).unwrap(),
            &current_status,
            &mut transmit_message,
            || panic!("teclado.test_cierre_sin_fallo"),
            &mut || Ok(()),
        );
        assert!(matches!(receive.receive(), Reading::Element(_)));
        let ignored = signal_key(
            ":1.43",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        let notified = std::cell::Cell::new(false);
        process_signal_with_notice(
            &MessageText::decode_message(&ignored).unwrap(),
            &current_status,
            &mut transmit_message,
            || panic!("teclado.test_cierre_sin_fallo"),
            &mut || {
                notified.set(true);
                Ok(())
            },
        );
        assert!(notified.get());
        assert!(matches!(receive.receive(), Reading::Blank));
        assert!(current_status.error.get().is_none());
    }

    #[test]
    fn notice_failure_requests_shutdown_before_publish_and_preserves_source() {
        use std::io::Read;

        let current_status = current_status();
        let (mut transmit_message, _receive) = create_ring(1).unwrap();
        let (connection, mut peer) = UnixStream::pair().unwrap();
        peer.set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        let closures = std::cell::Cell::new(0);
        process_signal_with_notice(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || {
                assert!(current_status.error.get().is_none());
                closures.set(closures.get() + 1);
                connection.shutdown(Shutdown::Both)
            },
            &mut || Err(std::io::Error::from_raw_os_error(5)),
        );
        assert_eq!(closures.get(), 1);
        assert_eq!(peer.read(&mut [0_u8; 1]).unwrap(), 0);
        let registration = current_status.error.get().unwrap();
        assert!(registration.close_out.is_none());
        let ErrorReceptionMonitor::Notice(detail) = registration.failure else {
            panic!("teclado.test_fallo_aviso_ausente");
        };
        assert_eq!(detail.errno, Some(5));
        assert_eq!(
            detail.class_kind,
            std::io::Error::from_raw_os_error(5).kind()
        );
        assert_eq!(
            std::error::Error::source(&registration.failure)
                .unwrap()
                .downcast_ref::<ErrorShutdownMonitor>(),
            Some(&detail)
        );
    }

    #[test]
    fn prior_failure_wins_over_notice_without_repeating_shutdown() {
        let current_status = current_status();
        let (mut transmit_message, receive) = create_ring(1).unwrap();
        drop(receive);
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        let correspondence = MessageText::decode_message(&bytes).unwrap();
        let closures = std::cell::Cell::new(0);
        let alerts = std::cell::Cell::new(0);
        process_signal_with_notice(
            &correspondence,
            &current_status,
            &mut transmit_message,
            || {
                closures.set(closures.get() + 1);
                Err(std::io::Error::from_raw_os_error(9))
            },
            &mut || {
                alerts.set(alerts.get() + 1);
                assert!(current_status.error.get().is_some());
                Err(std::io::Error::from_raw_os_error(5))
            },
        );
        process_signal_with_notice(
            &correspondence,
            &current_status,
            &mut transmit_message,
            || panic!("teclado.test_segundo_cierre"),
            &mut || {
                alerts.set(alerts.get() + 1);
                Err(std::io::Error::from(std::io::ErrorKind::WouldBlock))
            },
        );
        assert_eq!(closures.get(), 1);
        assert_eq!(alerts.get(), 2);
        let registration = current_status.error.get().unwrap();
        assert!(matches!(
            registration.failure,
            ErrorReceptionMonitor::ReceiverClosed
        ));
        assert_eq!(registration.close_out.unwrap().errno, Some(9));
    }

    #[test]
    fn notice_without_errno_preserves_error_class_and_close_failure() {
        let current_status = current_status();
        let (mut transmit_message, _receive) = create_ring(1).unwrap();
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        process_signal_with_notice(
            &MessageText::decode_message(&bytes).unwrap(),
            &current_status,
            &mut transmit_message,
            || Err(std::io::Error::from_raw_os_error(9)),
            &mut || Err(std::io::Error::from(std::io::ErrorKind::WouldBlock)),
        );
        let registration = current_status.error.get().unwrap();
        let ErrorReceptionMonitor::Notice(detail) = registration.failure else {
            panic!("teclado.test_fallo_aviso_ausente");
        };
        assert_eq!(detail.class_kind, std::io::ErrorKind::WouldBlock);
        assert_eq!(detail.errno, None);
        assert_eq!(registration.close_out.unwrap().errno, Some(9));
        assert!(matches!(
            registration.error(),
            ErrorMonitorKeyboard::ReceptionANDShutdown { .. }
        ));
    }

    fn response_of_source(value_type: TypeMessage, sender: Option<&str>) -> Vec<u8> {
        let mut buffer_data = [0_u8; 512];
        let data_fields = DataFields {
            serial_response: Some(17),
            sender: sender.map(StringValue::of_text),
            name_error: (value_type == TypeMessage::Error)
                .then_some(StringValue::of_text("org.blindtext.TestError")),
            signature: Some(MethodSignature::EMPTIES),
            ..DataFields::default()
        };
        WriterMessage::new_item(
            &mut buffer_data,
            OrderBytes::Small,
            value_type,
            Flags::default(),
            18,
            &data_fields,
        )
        .unwrap()
        .complete()
        .unwrap()
        .to_vec()
    }

    #[test]
    fn replies_require_destination_and_only_bus_rejects_other_destinations() {
        for (value_type, sender, accepted_item) in [
            (TypeMessage::ReturnMethod, Some(":1.42"), true),
            (TypeMessage::ReturnMethod, Some(":1.43"), false),
            (TypeMessage::ReturnMethod, None, false),
            (
                TypeMessage::ReturnMethod,
                Some("org.freedesktop.DBus"),
                false,
            ),
            (TypeMessage::Error, Some(":1.42"), true),
            (TypeMessage::Error, Some(":1.43"), false),
            (TypeMessage::Error, None, false),
            (TypeMessage::Error, Some("org.freedesktop.DBus"), true),
        ] {
            let bytes = response_of_source(value_type, sender);
            let correspondence = MessageText::decode_message(&bytes).unwrap();
            assert_eq!(
                response_of_destination(&correspondence, Some(b":1.42")),
                accepted_item
            );
            assert!(!response_of_destination(&correspondence, None));
        }
        let bytes = response_of_source(TypeMessage::ReturnMethod, Some("org.freedesktop.DBus"));
        assert!(response_of_destination(
            &MessageText::decode_message(&bytes).unwrap(),
            Some(b"org.freedesktop.DBus"),
        ));
        let bytes = signal_key(
            ":1.42",
            b"buuuq",
            keyboard::PATH_MONITOR_KEYBOARD,
            "KeyEvent",
        );
        assert!(!response_of_destination(
            &MessageText::decode_message(&bytes).unwrap(),
            Some(b":1.42"),
        ));
    }

    #[test]
    fn watch_reclassifies_name_and_text_without_losing_cause() {
        for object_name in [
            "org.freedesktop.DBus.Error.UnknownMethod",
            "org.freedesktop.DBus.Error.UnknownInterface",
            "org.freedesktop.DBus.Error.UnknownObject",
        ] {
            let remote = ErrorRemoteMonitor {
                object_name: object_name.to_owned(),
                spoken_text: Some("detalle de esta apertura".to_owned()),
            };
            let pointer_name = remote.object_name.as_ptr();
            let pointer_text = remote.spoken_text.as_ref().unwrap().as_ptr();
            let error = classify_error_watch(ErrorMonitorKeyboard::Remote(remote));
            let ErrorMonitorKeyboard::MonitorNoAvailable(remote) = &error else {
                panic!("se esperaba monitor no disponible en esta apertura");
            };
            assert_eq!(remote.object_name, object_name);
            assert_eq!(
                remote.spoken_text.as_deref(),
                Some("detalle de esta apertura")
            );
            assert_eq!(remote.object_name.as_ptr(), pointer_name);
            assert_eq!(remote.spoken_text.as_ref().unwrap().as_ptr(), pointer_text);
            assert!(
                std::error::Error::source(&error)
                    .unwrap()
                    .is::<ErrorRemoteMonitor>()
            );
        }
    }

    #[test]
    fn watch_distinguishes_permission_timeout_and_missing_manager() {
        for object_name in [
            "org.freedesktop.DBus.Error.AccessDenied",
            "org.freedesktop.DBus.Error.NoReply",
            "org.freedesktop.DBus.Error.Timeout",
            "org.freedesktop.DBus.Error.NameHasNoOwner",
        ] {
            let error = classify_error_watch(ErrorMonitorKeyboard::Remote(ErrorRemoteMonitor {
                object_name: object_name.to_owned(),
                spoken_text: Some("conservar el detalle".to_owned()),
            }));
            let ErrorMonitorKeyboard::Remote(remote) = error else {
                panic!("el error remoto no indica ausencia de WatchKeyboard");
            };
            assert_eq!(remote.object_name, object_name);
            assert_eq!(remote.spoken_text.as_deref(), Some("conservar el detalle"));
        }
        let error = classify_error_watch(ErrorMonitorKeyboard::ManagerAbsent(ErrorRemoteMonitor {
            object_name: "org.freedesktop.DBus.Error.NameHasNoOwner".to_owned(),
            spoken_text: None,
        }));
        assert!(matches!(error, ErrorMonitorKeyboard::ManagerAbsent(_)));
        assert!(matches!(
            classify_error_watch(ErrorMonitorKeyboard::Deadline),
            ErrorMonitorKeyboard::Deadline,
        ));
        assert!(matches!(
            classify_error_watch(ErrorMonitorKeyboard::SenderResponseUnexpected),
            ErrorMonitorKeyboard::SenderResponseUnexpected,
        ));
    }
}

#[cfg(test)]
#[path = "shortcut_update_tests.rs"]
mod shortcut_update_tests;
