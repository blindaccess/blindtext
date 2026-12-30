//! A reader with one application whose answers each test writes.

#![allow(clippy::unwrap_used)]

use std::os::unix::net::{UnixListener, UnixStream};
use std::thread;
use std::time::Duration;

use accessible_mirror::LimitsMirror;

use super::{AtspiServiceConfig, ServiceMirror};
use crate::session::{OptionsSession, SessionBus};
use crate::tests_common::fake_peer::{Call, accept, read_call};
use crate::tests_common::private_bus::BusPrivate;

/// The name of the application in the bus, which only knows its own connection.
pub(super) const APPLICATION: &str = ":1.42";
/// The most that a test waits for an answer.
pub(super) const TIMEOUT: Duration = Duration::from_secs(5);

/// Opens the reader and gives it the connection of the application, which answers each call in order.
pub(super) fn reader_with(
    mut answer: impl FnMut(&Call, &mut UnixStream) + Send + 'static,
) -> (BusPrivate, ServiceMirror) {
    let bus = BusPrivate::new();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("peer.sock");
    let server = UnixListener::bind(&path).unwrap();
    thread::spawn(move || {
        let mut stream = accept(&server);
        while let Some(call) = read_call(&mut stream) {
            answer(&call, &mut stream);
        }
    });
    let open =
        |address: &str, options| SessionBus::open_with(address, TIMEOUT, options, |_| {}).unwrap();
    let session = open(&bus.direction_value, OptionsSession::bus());
    let limits = LimitsMirror {
        applications: 4,
        objects_per_application: 64,
        bytes_arena: 64 * 1024,
    };
    let mut configuration = AtspiServiceConfig::with_environment(None);
    configuration.timeout_batch = TIMEOUT;
    let address = bus.direction_value.clone();
    let mut service = ServiceMirror::new(session, address, limits, configuration).unwrap();
    service.mirror.register_application(APPLICATION).unwrap();
    let peer = format!("unix:path={}", path.display());
    service.keep_direct(APPLICATION, open(&peer, OptionsSession::straight()));
    (bus, service)
}
