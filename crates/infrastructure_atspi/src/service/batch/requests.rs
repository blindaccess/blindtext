//! The tasks of a round and the requests that come out of them, in fixed storage (f11.031).
//!
//! Each task stores the bus and the path in fixed-size buffers, and its queries in an array of the
//! plan's ceiling; the requests are built in another fixed array. None of this reserves memory: the
//! arrays live in the batch and are reused in each round and each focus.

use std::fmt::Write as _;

use domain::TextFixed;

use crate::batch::{ArgumentsBatch, ModeToken, QUERIES_OF_PLAN, Query, queries_of_plan};
use crate::mirror::PlanQuery;
use crate::session::{RequestBatch, SessionBus};

use super::super::connections::{DirectConnection, DirectConnectionId};
use super::{CAPACITY_REFERENCE, REQUESTS_PER_ROUND};

/// An object that must be asked for something in a round of the batch.
#[derive(Clone, Copy)]
pub(super) struct Task {
    bus: TextFixed<CAPACITY_REFERENCE>,
    file_path: TextFixed<CAPACITY_REFERENCE>,
    queries: [Query; QUERIES_OF_PLAN],
    quantity: usize,
}

impl Task {
    /// Empty task, to initialize the batch's array without reserving.
    pub(super) const fn new_instance() -> Self {
        Self {
            bus: TextFixed::new_item(),
            file_path: TextFixed::new_item(),
            queries: [Query::EntryRecord; QUERIES_OF_PLAN],
            quantity: 0,
        }
    }

    /// Loads the task with the object and what the plan asks of it.
    pub(super) fn load_data(
        &mut self,
        bus: &str,
        file_path: &str,
        plan: PlanQuery,
        operation_mode: ModeToken,
    ) {
        self.bus.clear();
        self.file_path.clear();
        // The fixed buffers never return an error.
        let _ = self.bus.write_str(bus);
        let _ = self.file_path.write_str(file_path);
        self.quantity = queries_of_plan(plan, operation_mode, &mut self.queries);
    }

    pub(super) fn bus(&self) -> &str {
        self.bus.as_str()
    }

    pub(super) fn file_path(&self) -> &str {
        self.file_path.as_str()
    }

    pub(super) fn queries(&self) -> &[Query] {
        self.queries.get(..self.quantity).unwrap_or(&[])
    }
}

/// Empty request, to initialize the fixed array without reserving.
const REQUEST_EMPTY: RequestBatch<'static> = RequestBatch {
    destination: None,
    file_path: &[],
    interface: "",
    member: "",
    call_arguments: ArgumentsBatch::NothingSelected,
};

/// The requests of a round, in a fixed array that lends the tasks.
pub(super) struct RequestsRound<'a> {
    requests: [RequestBatch<'a>; REQUESTS_PER_ROUND],
    quantity: usize,
}

impl<'a> RequestsRound<'a> {
    /// Builds the requests from the tasks and the order of `destinos`.
    pub(super) fn assemble(tasks: &'a [Task], destinations: &[(usize, Query)]) -> Self {
        let mut processing_round = Self {
            requests: [REQUEST_EMPTY; REQUESTS_PER_ROUND],
            quantity: 0,
        };
        for (item_index, search_query) in destinations {
            let Some(task) = tasks.get(*item_index) else {
                continue;
            };
            let Some(gap) = processing_round.requests.get_mut(processing_round.quantity) else {
                break;
            };
            *gap = RequestBatch {
                destination: Some(task.bus()),
                file_path: task.file_path().as_bytes(),
                interface: search_query.interface(),
                member: search_query.member(),
                call_arguments: search_query.call_arguments(),
            };
            processing_round.quantity += 1;
        }
        processing_round
    }

    pub(super) fn slice_view(&self) -> &[RequestBatch<'a>] {
        self.requests.get(..self.quantity).unwrap_or(&[])
    }
}

/// The session the round goes out through: the application's direct connection, if there is one;
/// otherwise the bus.
pub(super) fn session_for<'a>(
    bus: &'a mut SessionBus,
    direct_routes: &'a mut [DirectConnection],
    straight: Option<DirectConnectionId>,
) -> Option<&'a mut SessionBus> {
    match straight {
        Some(id) => direct_routes
            .iter_mut()
            .find(|connection| connection.id == id)
            .map(|connection| &mut connection.session),
        None => Some(bus),
    }
}

#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use crate::tests_common::private_bus::BusPrivate;
    use std::time::Duration;

    use super::{DirectConnection, SessionBus, session_for};

    #[test]
    fn collect_and_cancel_preserve_source_session() {
        let dbus = BusPrivate::new_item();
        let open_resource = || {
            SessionBus::open_resource(&dbus.direction_value, Duration::from_secs(5), |_| {})
                .unwrap()
        };
        let mut common = open_resource();
        let mut direct_routes = vec![
            DirectConnection::new_instance(":1.7", open_resource()),
            DirectConnection::new_instance(":1.8", open_resource()),
        ];
        let id_a = direct_routes[0].id;
        let id_b = direct_routes[1].id;
        let name_b = direct_routes[1].session.name_unique().to_owned();

        drop(direct_routes.swap_remove(0));
        assert_eq!(
            session_for(&mut common, &mut direct_routes, Some(id_b))
                .map(|session| session.name_unique()),
            Some(name_b.as_str())
        );

        direct_routes.push(DirectConnection::new_instance(":1.7", open_resource()));
        assert!(session_for(&mut common, &mut direct_routes, Some(id_a)).is_none());
    }
}
