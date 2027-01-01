//! A reader with one application whose answers each test writes.

#![allow(clippy::unwrap_used)]

use std::os::unix::net::{UnixListener, UnixStream};
use std::thread;
use std::time::Duration;

use accessible_mirror::LimitsMirror;
use application_layer::queries::ChosenChildQueries;
use domain::ReferenceObject;

use super::{AtspiServiceConfig, RequestSelectedChild, ServiceMirror};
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
    let peer = crate::tests_common::address::unix_path_address(&path);
    service.keep_direct(APPLICATION, open(&peer, OptionsSession::straight()));
    (bus, service)
}

/// Asks questions that nobody answers until no other fits. The test must not answer `GetSelectedChild`.
pub(super) fn fill_connection(service: &mut ServiceMirror) -> Vec<RequestSelectedChild> {
    let owner = ReferenceObject {
        sender: APPLICATION,
        path: "/silent",
    };
    let mut others = Vec::new();
    loop {
        let mut request = RequestSelectedChild::new();
        match service.start_selected_child(&mut request, owner, 0) {
            Ok(()) => others.push(request),
            Err(refusal) => {
                assert!(refusal.lacks_room(), "{refusal}");
                return others;
            }
        }
    }
}

/// Leaves those questions, which gives their room back.
pub(super) fn empty_connection(service: &mut ServiceMirror, others: Vec<RequestSelectedChild>) {
    for mut request in others {
        service.cancel_selected_child(&mut request);
    }
}
