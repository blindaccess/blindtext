//! Opening of the monitor, with shortcuts or without them.

use std::net::Shutdown;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::Instant;

use super::control::ControlRecord;
use super::failures::ErrorMonitorKeyboard;
use super::guard::GuardCapture;
use super::owner_names::MAXIMUM_NAME;
use super::requests::{SourceRpc, remaining};
use super::signals::{StateMonitor, process_signal_with_notice};
use super::{ConfigurationMonitor, MonitorKeyboard};
use crate::shortcuts::{BYTES_MESSAGE, BYTES_WITH_CHORDS, Shortcuts, measure_set_key_grabs};
use crate::state_snapshot::{ErrorCapacityShortcuts, SnapshotShortcuts};
use concurrency::create_ring;
use infrastructure_dbus::{
    ConfigurationLoop, ConnectionUnix, ErrorConnection, InputConnection, LoopDbus, Reception,
    authenticate_connection, decode_response_empties,
};

/// Fixed sizes of the loop: one request at a time, with room for the largest table.
pub(super) const CONFIGURATION_LOOP: ConfigurationLoop = ConfigurationLoop {
    requests: 1,
    orders: 4,
    bytes_message: BYTES_WITH_CHORDS,
    bytes_output: BYTES_WITH_CHORDS,
    bytes_reception: 16384,
};

/// Connects to the bus and authenticates, before anything of the loop exists.
pub(super) fn authenticate<'a>(
    direction_value: &str,
    upper_bound: Instant,
    storage: &'a mut [u8],
) -> Result<(ConnectionUnix, InputConnection<'a>), ErrorMonitorKeyboard> {
    remaining(upper_bound)?;
    let uid = std::fs::metadata("/proc/self")
        .map_err(ErrorMonitorKeyboard::Uid)?
        .uid();
    let mut connection = ConnectionUnix::establish_connection(direction_value, upper_bound)?;
    let mut reception = Reception::new(storage);
    let descriptors =
        authenticate_connection(&mut connection, uid, false, &mut reception, upper_bound)?;
    Ok((connection, InputConnection::new(reception, descriptors)))
}

/// Room for the unread keys, which has to be reasonable.
fn checked_capacity(config: ConfigurationMonitor) -> Result<usize, ErrorMonitorKeyboard> {
    Some(config.capacity_events)
        .filter(|capacity| (1..=4096).contains(capacity))
        .ok_or(ErrorMonitorKeyboard::Configuration)
}

/// Dup owned by the authenticated socket: shutdown also affects the loop's fd. Creating and
/// destroying the handle belongs to control; the callback never joins.
fn shutdown_handle(connection: &ConnectionUnix) -> Result<Arc<UnixStream>, ErrorMonitorKeyboard> {
    let descriptor = connection
        .as_fd()
        .try_clone_to_owned()
        .map_err(ErrorConnection::Platform)?;
    Ok(Arc::new(UnixStream::from(descriptor)))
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
    /// epoll on both that notice and `descriptor_results_control`. Also consume the control
    /// results notice with `handle_control` before waiting: `next_event` collects replies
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
        let (mut send_events, events) = create_ring(checked_capacity(config)?)?;
        let mut storage = vec![0_u8; 64 * 1024];
        let (connection, input_entry) = authenticate(direction_value, upper_bound, &mut storage)?;
        let close_out = shutdown_handle(&connection)?;
        let current_status = Arc::new(StateMonitor::served_by(config.own_service));
        let state_callback = Arc::clone(&current_status);
        let shutdown_control = Arc::downgrade(&close_out);
        let shutdown_guard = Arc::clone(&close_out);
        let guard = Arc::new(GuardCapture::new());
        let guard_loop = Arc::clone(&guard);
        let (threadlet, client) = LoopDbus::launch_with_guard(
            CONFIGURATION_LOOP,
            connection,
            &input_entry,
            move |correspondence| {
                process_signal_with_notice(
                    correspondence,
                    &state_callback,
                    &mut send_events,
                    || close_out.shutdown(Shutdown::Both),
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
            guard,
            control: ControlRecord::default(),
        };
        let prepared_item = monitor.prepare(upper_bound);
        monitor.keep_cause(prepared_item)?;
        Ok(monitor)
    }

    // Choose the cause of a failed opening.
    pub(super) fn keep_cause(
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

    /// Opens with the initial shortcuts. The table is validated before connecting, with header space
    /// for a unique name of 255 bytes: it may reject one that would fit with a shorter real owner.
    /// `SetKeyGrabs` is confirmed before returning.
    /// # Errors
    /// Rejects excessive lists or messages locally before connecting or claiming names. Keeps the
    /// opening, identity, serialization and RPC errors.
    pub fn open_with_shortcuts(
        direction_value: &str,
        config: ConfigurationMonitor,
        shortcuts: Shortcuts<'_>,
        upper_bound: Instant,
    ) -> Result<Self, ErrorMonitorKeyboard> {
        Self::open_with_shortcuts_and_notice(
            direction_value,
            config,
            shortcuts,
            upper_bound,
            || Ok(()),
        )
    }

    /// The same, and notifies the signals received by the monitor as `open_with_notice` does.
    /// # Errors
    /// Those of `open_with_shortcuts`, and the ones of the notice.
    pub fn open_with_shortcuts_and_notice<F>(
        direction_value: &str,
        config: ConfigurationMonitor,
        shortcuts: Shortcuts<'_>,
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
        let mut candidate = Self::prepare_shortcuts(destination_maximum, shortcuts)?;
        let mut monitor = Self::open_with_notice(direction_value, config, upper_bound, notify)?;
        let asset_owner = monitor.owner()?;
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

    pub(super) fn prepare_shortcuts(
        destination: &str,
        shortcuts: Shortcuts<'_>,
    ) -> Result<SnapshotShortcuts, ErrorMonitorKeyboard> {
        let mut candidate = SnapshotShortcuts::default();
        candidate.copy_from(shortcuts)?;
        let metric = measure_set_key_grabs(destination, shortcuts)?;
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
}
