//! The identity of a direct connection is kept even if it changes place in the list.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::session::SessionBus;

use super::ServiceMirror;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DirectConnectionId(u64);

pub(super) struct DirectConnection {
    pub(super) id: DirectConnectionId,
    pub(super) bus_application: String,
    pub(super) session: SessionBus,
}

impl DirectConnection {
    pub(super) fn new(bus: &str, session: SessionBus) -> Self {
        Self {
            id: DirectConnectionId(NEXT_ID.fetch_add(1, Ordering::Relaxed)),
            bus_application: bus.to_owned(),
            session,
        }
    }

    // An application may close its own connection and go on answering through the bus.
    fn serves(&self, bus: &str) -> bool {
        self.bus_application == bus && !self.session.is_closed()
    }
}

impl ServiceMirror {
    /// Keeps the direct connection of an application. There is one for each: a live one stays and
    /// the new one is closed, and those that the application had closed go away.
    pub(super) fn keep_direct(&mut self, bus: &str, session: SessionBus) {
        if self.id_direct(bus).is_some() {
            // What the loop says at its end changes nothing now.
            let _ = session.shut();
            return;
        }
        self.close_direct(bus);
        self.direct_routes.push(DirectConnection::new(bus, session));
        self.summary_statistics.direct_open += 1;
    }

    /// Identifies the specific session so it can be collected and cancelled later.
    pub(super) fn id_direct(&self, bus: &str) -> Option<DirectConnectionId> {
        self.direct_routes
            .iter()
            .find(|connection| connection.serves(bus))
            .map(|connection| connection.id)
    }

    /// `true` if the application has a direct connection that it has not closed.
    #[must_use]
    pub fn has_direct(&self, bus: &str) -> bool {
        self.id_direct(bus).is_some()
    }

    /// Whether a notice can ask an application something and still leave room for what the user
    /// does. A connection with all its requests in flight refuses any other.
    #[must_use]
    pub(crate) fn has_room_for_notices(&mut self, bus: &str) -> bool {
        self.direct_routes
            .iter_mut()
            .find(|connection| connection.serves(bus))
            .map_or(&mut self.bus, |connection| &mut connection.session)
            .is_half_free()
    }
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::service::AtspiServiceConfig;
    use crate::session::OptionsSession;
    use crate::tests_common::private_bus::BusPrivate;
    use accessible_mirror::LimitsMirror;

    const APPLICATION: &str = ":1.42";

    fn open(address: &str, options: OptionsSession) -> SessionBus {
        SessionBus::open_with(address, Duration::from_secs(5), options, |_| {}).unwrap()
    }

    // However many times an application is registered again, it has one connection, and none when it
    // goes away.
    #[test]
    fn an_application_has_one_direct_connection() {
        let (bus, mut peer) = (BusPrivate::new(), BusPrivate::new());
        let limits = LimitsMirror {
            applications: 4,
            objects_per_application: 64,
            bytes_arena: 64 * 1024,
        };
        let mut service = ServiceMirror::new(
            open(&bus.direction_value, OptionsSession::bus()),
            bus.direction_value.clone(),
            limits,
            AtspiServiceConfig::with_environment(None),
        )
        .unwrap();
        let direct = |peer: &BusPrivate| open(&peer.direction_value, OptionsSession::straight());
        service.keep_direct(APPLICATION, direct(&peer));
        let first = service.id_direct(APPLICATION);
        assert!(first.is_some());
        for _ in 0..3 {
            service.keep_direct(APPLICATION, direct(&peer));
            assert_eq!(service.id_direct(APPLICATION), first);
        }
        assert_eq!(service.direct_routes.len(), 1);
        // the application closes it, and opens another one later
        peer.terminate_process();
        let deadline = Instant::now() + Duration::from_secs(5);
        while service.id_direct(APPLICATION).is_some() {
            assert!(Instant::now() < deadline, "the closed route is still open");
            std::thread::sleep(Duration::from_millis(5));
        }
        // neither the diagnostics nor their measurements take the closed one
        assert!(!service.has_direct(APPLICATION));
        let peer = BusPrivate::new();
        service.keep_direct(APPLICATION, direct(&peer));
        assert!(
            service
                .id_direct(APPLICATION)
                .is_some_and(|id| Some(id) != first)
        );
        assert_eq!(service.direct_routes.len(), 1);
        assert!(service.close_direct(APPLICATION));
        assert!(service.direct_routes.is_empty() && !service.close_direct(APPLICATION));
        let summary = service.summary_statistics();
        assert_eq!((summary.direct_open, summary.direct_closed), (2, 2));
    }
}
