//! Asks the desktop to raise the scheduling priority of the reader's threads.
//!
//! `RealtimeKit` serves the system bus. The Realtime portal offers the same call to sandboxed
//! processes and forwards it. Speech and the core ask for a nice level: with real-time
//! scheduling the kernel would kill the reader when a long synthesis exhausts its budget. Only
//! the short audio callback asks for real time.

use std::path::Path;
use std::time::{Duration, Instant};

use infrastructure_dbus::{
    ClientLoop, ConfigurationLoop, DataFields, DirectoryPath, ErrorCable, LoopDbus,
    MethodSignature, OrderBytes, RequestBus, StringValue, ThreadLoop, WriterMessage,
};

use crate::coexistence::{BYTES_AUTHENTICATION, ErrorWatcher, connect_bus, resolve_value};

/// Nice level that audio servers request, above the desktop and below the kernel limits.
pub const RAISED_NICE: i32 = -11;

const TIMEOUT: Duration = Duration::from_secs(2);
const SYSTEM_BUS: &str = "unix:path=/run/dbus/system_bus_socket";

/// Real-time priority within the default limit of `RealtimeKit`.
pub const AUDIO_PRIORITY: u32 = 10;

/// What a thread asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadRequest {
    HighPriority,
    RealTime,
}

/// Service that raises the threads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriorityBroker {
    RealtimeKit,
    Portal,
}

impl PriorityBroker {
    /// Selects the portal inside Flatpak and `RealtimeKit` elsewhere.
    #[must_use]
    pub fn detect() -> Self {
        if Path::new("/.flatpak-info").exists() {
            Self::Portal
        } else {
            Self::RealtimeKit
        }
    }

    // Locate the bus that owns the service.
    fn address(self) -> Result<String, ErrorWatcher> {
        match self {
            Self::RealtimeKit => {
                Ok(std::env::var("DBUS_SYSTEM_BUS_ADDRESS").unwrap_or_else(|_| SYSTEM_BUS.into()))
            }
            Self::Portal => {
                std::env::var("DBUS_SESSION_BUS_ADDRESS").map_err(|_| ErrorWatcher::WithoutBus)
            }
        }
    }

    // Describe the call that both services share.
    fn call(self, request: ThreadRequest) -> Result<DataFields<'static>, ErrorCable> {
        let (service, path, interface) = match self {
            Self::RealtimeKit => (
                "org.freedesktop.RealtimeKit1",
                b"/org/freedesktop/RealtimeKit1".as_slice(),
                "org.freedesktop.RealtimeKit1",
            ),
            Self::Portal => (
                "org.freedesktop.portal.Desktop",
                b"/org/freedesktop/portal/desktop".as_slice(),
                "org.freedesktop.portal.Realtime",
            ),
        };
        let (member, signature) = match request {
            ThreadRequest::HighPriority => ("MakeThreadHighPriorityWithPID", b"tti"),
            ThreadRequest::RealTime => ("MakeThreadRealtimeWithPID", b"ttu"),
        };
        Ok(DataFields {
            destination: Some(StringValue::of_text(service)),
            path: Some(DirectoryPath::new(path)?),
            interface: Some(StringValue::of_text(interface)),
            member: Some(StringValue::of_text(member)),
            signature: Some(MethodSignature::new(signature)?),
            ..DataFields::default()
        })
    }
}

// Own the short-lived connection and close it on every exit.
struct PriorityBus {
    client: ClientLoop,
    thread: Option<ThreadLoop>,
    calls: u64,
}

impl PriorityBus {
    fn open(address: &str) -> Result<Self, ErrorWatcher> {
        let mut storage = vec![0_u8; BYTES_AUTHENTICATION];
        let (connection, input) = connect_bus(address, &mut storage, Instant::now() + TIMEOUT)?;
        let (thread, client) =
            LoopDbus::fire(ConfigurationLoop::default(), connection, &input, |_| {})?;
        let mut bus = Self {
            client,
            thread: Some(thread),
            calls: 0,
        };
        bus.invoke(|buffer, serial| {
            RequestBus::Hello
                .author(buffer, OrderBytes::Small, serial)
                .map(<[u8]>::len)
        })?;
        Ok(bus)
    }

    // Send one call and wait for its acknowledgement.
    fn invoke(
        &mut self,
        write: impl FnOnce(&mut [u8], u32) -> Result<usize, ErrorCable>,
    ) -> Result<(), ErrorWatcher> {
        let deadline = Instant::now() + TIMEOUT;
        // a context of its own, so a late answer to an earlier call is never taken for this one
        self.calls += 1;
        let context = self.calls;
        let request = self.client.send_request(context, Some(TIMEOUT), write)?;
        let mut read = Some(|_: &infrastructure_dbus::MessageText<'_>| Ok(()));
        let mut outcome = None;
        loop {
            let pickup = self.client.gather(|finished| {
                if let Some(answer) = resolve_value(finished, context, &mut read) {
                    outcome = Some(answer);
                }
            });
            if let Some(outcome) = outcome.take() {
                return outcome;
            }
            if pickup.closed_item || !self.client.wait_results(deadline)? {
                self.client.abandon(request);
                return Err(ErrorWatcher::Deadline);
            }
        }
    }
}

impl Drop for PriorityBus {
    fn drop(&mut self) {
        let _ = self.client.shut();
        if let Some(thread) = self.thread.take() {
            let _ = thread.stop_and_wait();
        }
    }
}

/// Raises these threads of the current process and waits for every reply.
///
/// Every thread is requested even when an earlier one was refused.
///
/// # Errors
/// The bus is unreachable, or the first refusal of the service.
pub fn raise_threads(
    service: PriorityBroker,
    threads: &[(u32, ThreadRequest)],
) -> Result<(), ErrorWatcher> {
    let mut bus = PriorityBus::open(&service.address()?)?;
    let process = u64::from(std::process::id());
    let mut result = Ok(());
    for (thread, request) in threads {
        let fields = service.call(*request)?;
        let reply = bus.invoke(|buffer, serial| {
            write_call(buffer, serial, &fields, (process, *thread), *request)
        });
        result = result.and(reply);
    }
    result
}

// Encode the process, the thread and the requested level.
fn write_call(
    buffer: &mut [u8],
    serial: u32,
    fields: &DataFields<'_>,
    (process, thread): (u64, u32),
    request: ThreadRequest,
) -> Result<usize, ErrorCable> {
    let mut message = WriterMessage::call_method(buffer, OrderBytes::Small, serial, fields)?;
    let body = message.message_body();
    body.write_u64(process)?;
    body.write_u64(u64::from(thread))?;
    match request {
        ThreadRequest::HighPriority => body.write_i32(RAISED_NICE)?,
        ThreadRequest::RealTime => body.write_u32(AUDIO_PRIORITY)?,
    }
    message.complete().map(<[u8]>::len)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use infrastructure_dbus::MessageText;

    use super::{AUDIO_PRIORITY, PriorityBroker, RAISED_NICE, ThreadRequest, write_call};

    #[test]
    fn both_services_receive_the_thread_and_its_level() {
        for (service, interface) in [
            (PriorityBroker::RealtimeKit, "org.freedesktop.RealtimeKit1"),
            (PriorityBroker::Portal, "org.freedesktop.portal.Realtime"),
        ] {
            for request in [ThreadRequest::HighPriority, ThreadRequest::RealTime] {
                let mut buffer = [0_u8; 512];
                let fields = service.call(request).unwrap();
                let length = write_call(&mut buffer, 7, &fields, (40, 42), request).unwrap();
                let message = MessageText::decode_message(&buffer[..length]).unwrap();
                let received = message.masthead().data_fields;
                assert_eq!(received.interface.unwrap().bytes(), interface.as_bytes());
                let mut body = message.message_body();
                assert_eq!(body.read_u64().unwrap(), 40);
                assert_eq!(body.read_u64().unwrap(), 42);
                match request {
                    ThreadRequest::HighPriority => {
                        assert_eq!(body.read_i32().unwrap(), RAISED_NICE);
                    }
                    ThreadRequest::RealTime => {
                        assert_eq!(body.read_u32().unwrap(), AUDIO_PRIORITY);
                    }
                }
                assert_eq!(body.remaining(), 0);
            }
        }
    }
}
