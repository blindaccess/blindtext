//! Requests in flight: the serial emitter (client side) and the table (loop side).
//!
//! Both are created with a fixed capacity and do not grow: registering, completing and cancelling a
//! request reserves no memory. Each is used by a single thread, so they have no locks.
//!
//! The call's serial is computed from the slot and its generation:
//! `serial = generation * capacity + index + 1`. This way, searching by serial is direct, the serial
//! is never zero, and an old serial does not match a reused slot (another generation).

use std::time::Instant;

use thiserror::Error;

use crate::masthead::{Header, MessageText, TypeMessage};

/// How a request ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndRequest {
    /// The `METHOD_RETURN` arrived; the body is decoded with the reply decoders.
    Response,
    /// The other end replied with a D-Bus `ERROR`, named in `data_fields.name_error`. It is the result
    /// of this request and does not affect the connection or the other requests.
    ErrorRemote,
    /// The request's deadline expired before the reply arrived.
    Deadline,
    /// The connection was closed or the loop stopped before the reply.
    ClosedState,
    /// The request was cancelled: its reply, if it arrives, is ignored.
    CancelledRequest,
    /// The reply arrived, but could not be received whole: it does not fit in the request's buffer, or
    /// lost its descriptors. It was discarded.
    OverLimit,
    /// The loop could not register the request (repeated serial): it was not sent.
    Denied,
}

/// Identifier of a request in flight: it is its D-Bus serial.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IdentifierRequest(u32);

impl IdentifierRequest {
    /// Serial carried by the call. Never zero.
    #[must_use]
    pub const fn serial(self) -> u32 {
        self.0
    }

    /// Identifier of a serial received from the wire or from another party.
    #[must_use]
    pub const fn from_serial(serial: u32) -> Self {
        Self(serial)
    }
}

/// Errors of the request table.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ErrorRequests {
    #[error("la capacidad de la tabla de pedidos debe ser mayor que cero y caber en un serial")]
    CapacityInvalidates,
    #[error("el serial es cero o su ranura ya está ocupada")]
    SerialInvalid,
}

/// Request that the table did not accept: returns the payload so it is not lost.
#[derive(Debug)]
pub struct Rejection<C> {
    pub error: ErrorRequests,
    pub loading: C,
}

/// Capacity as `u32` and how many generations fit before the serial goes past `u32::MAX`.
fn validate_capacity(buffer_capacity: usize) -> Result<(u32, u32), ErrorRequests> {
    let buffer_capacity =
        u32::try_from(buffer_capacity).map_err(|_| ErrorRequests::CapacityInvalidates)?;
    let generations = u32::MAX
        .checked_div(buffer_capacity)
        .filter(|generations| *generations > 0)
        .ok_or(ErrorRequests::CapacityInvalidates)?;
    Ok((buffer_capacity, generations))
}

/// Serial of a slot in one of its generations; `None` if it does not fit.
fn compose(slot: u32, generation: u32, buffer_capacity: u32) -> Option<u32> {
    generation
        .checked_mul(buffer_capacity)?
        .checked_add(slot)?
        .checked_add(1)
}

/// Slot and generation encoded in a serial.
fn decompose(serial: u32, buffer_capacity: u32) -> Option<(usize, u32)> {
    let item_position = serial.checked_sub(1)?;
    let item_index = usize::try_from(item_position.checked_rem(buffer_capacity)?).ok()?;
    Some((item_index, item_position.checked_div(buffer_capacity)?))
}

/// Hands out serials to new requests and keeps track of which ones are still in flight. Used by the
/// client, which writes the call and therefore needs the serial before sending it.
pub struct EmitterSerials {
    generations: Box<[u32]>,
    occupied_items: Box<[bool]>,
    /// Ring of free indices: `amount_free` of them are valid from `first_free`. The one that waited most
    /// goes out first, so that all the slots wear out together.
    available: Box<[u32]>,
    first_free: usize,
    amount_free: usize,
    /// A slot has given its last serial.
    is_exhausted: bool,
    buffer_capacity: u32,
    rounds: u32,
}

impl EmitterSerials {
    /// Creates the emitter with all its slots. It is the only memory reservation of its life.
    ///
    /// # Errors
    /// `CapacityInvalidates` if it is zero or does not fit in a `u32`.
    pub fn new(buffer_capacity: usize) -> Result<Self, ErrorRequests> {
        let (capacity_u32, rounds) = validate_capacity(buffer_capacity)?;
        Ok(Self {
            generations: vec![0; buffer_capacity].into_boxed_slice(),
            occupied_items: vec![false; buffer_capacity].into_boxed_slice(),
            available: (0..capacity_u32).collect(),
            first_free: 0,
            amount_free: buffer_capacity,
            is_exhausted: false,
            buffer_capacity: capacity_u32,
            rounds,
        })
    }

    /// Reserves a slot and returns its index with the request's serial, or `None` if all slots are
    /// in flight or the serials are over.
    pub fn record(&mut self) -> Option<(usize, IdentifierRequest)> {
        let left = self.amount_free.checked_sub(1)?;
        if self.is_exhausted {
            return None;
        }
        let slot = *self.available.get(self.first_free)?;
        let item_index = usize::try_from(slot).ok()?;
        let generation = *self.generations.get(item_index)?;
        let serial = compose(slot, generation, self.buffer_capacity)?;
        *self.occupied_items.get_mut(item_index)? = true;
        self.first_free = self.place_in_ring(1);
        self.amount_free = left;
        Some((item_index, IdentifierRequest(serial)))
    }

    // The place this far from the first free one.
    fn place_in_ring(&self, distance: usize) -> usize {
        let place = self.first_free.saturating_add(distance);
        place.checked_rem(self.available.len()).unwrap_or_default()
    }

    /// Tells whether another request would repeat the serial of an old one, whose answer may still come. The
    /// connection has to be opened again.
    #[must_use]
    pub const fn is_exhausted(&self) -> bool {
        self.is_exhausted
    }

    /// The request ended: the slot is free again with another generation, so its old serial no
    /// longer matches any request.
    pub fn return_output(&mut self, item_index: usize) {
        let last = self.rounds.saturating_sub(1);
        if let Some(generation) = self.generations.get_mut(item_index) {
            self.is_exhausted |= *generation >= last;
            *generation = generation.saturating_add(1);
        }
        self.release_input(item_index);
    }

    /// The slot was taken but the request never left: it is free again with the same generation.
    pub fn release_input(&mut self, item_index: usize) {
        let place = self.place_in_ring(self.amount_free);
        let occupied = self.occupied_items.get_mut(item_index);
        let destination = self.available.get_mut(place);
        if let (Some(occupied), Some(destination), Ok(item_index)) =
            (occupied, destination, u32::try_from(item_index))
            && *occupied
        {
            *occupied = false;
            *destination = item_index;
            self.amount_free = self.amount_free.saturating_add(1);
        }
    }

    /// Index of the slot of a request still in flight. An identifier from an earlier generation, or
    /// from a free slot, returns `None`.
    #[must_use]
    pub fn index_in_flight(&self, identifier: IdentifierRequest) -> Option<usize> {
        let (item_index, generation) = decompose(identifier.0, self.buffer_capacity)?;
        let current_state = *self.generations.get(item_index)? == generation;
        (current_state && *self.occupied_items.get(item_index)?).then_some(item_index)
    }

    /// Number of requests in flight.
    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.occupied_items.len().saturating_sub(self.amount_free)
    }
}

struct Slot<C> {
    /// Serial of the request occupying the slot; zero if it is free.
    serial: u32,
    loading: Option<C>,
    /// Instant at which the request expires, if it has a deadline.
    expiry: Option<Instant>,
}

/// Requests in flight, with a fixed capacity set at creation. Used by the loop thread, which stores
/// in each slot the payload it needs to finish the request.
pub struct TableRequests<C> {
    slots: Box<[Slot<C>]>,
    buffer_capacity: u32,
    occupied_items: usize,
}

impl<C> TableRequests<C> {
    /// Creates the table with all its slots. It is the only memory reservation of its life.
    ///
    /// # Errors
    /// `CapacityInvalidates` if it is zero or does not fit in a `u32`.
    pub fn new(buffer_capacity: usize) -> Result<Self, ErrorRequests> {
        let (capacity_u32, _) = validate_capacity(buffer_capacity)?;
        let slots = (0..capacity_u32)
            .map(|_| Slot {
                serial: 0,
                loading: None,
                expiry: None,
            })
            .collect();
        Ok(Self {
            slots,
            buffer_capacity: capacity_u32,
            occupied_items: 0,
        })
    }

    /// Number of requests in flight.
    #[must_use]
    pub const fn pending_items(&self) -> usize {
        self.occupied_items
    }

    /// Registers the request for that serial, which is handed out by an [`EmitterSerials`] of the
    /// same capacity. With `expiry`, after that instant
    /// [`extract_expired`](Self::extract_expired) delivers it.
    ///
    /// # Errors
    /// `SerialInvalid` if the serial is zero or its slot is already occupied. The table does not
    /// grow, and the payload is returned in the rejection.
    pub fn register_entry(
        &mut self,
        serial: u32,
        loading: C,
        expiry: Option<Instant>,
    ) -> Result<(), Rejection<C>> {
        let slot_index = decompose(serial, self.buffer_capacity)
            .and_then(|(item_index, _)| self.slots.get_mut(item_index))
            .filter(|slot_index| slot_index.loading.is_none());
        let Some(slot_index) = slot_index else {
            return Err(Rejection {
                error: ErrorRequests::SerialInvalid,
                loading,
            });
        };
        slot_index.serial = serial;
        slot_index.loading = Some(loading);
        slot_index.expiry = expiry;
        self.occupied_items = self.occupied_items.saturating_add(1);
        Ok(())
    }

    /// Removes the request waiting for that serial. An unknown, repeated, or earlier-generation
    /// serial for the slot returns `None`. Used to complete and to cancel.
    pub fn finish_work(&mut self, serial: u32) -> Option<C> {
        let (item_index, _) = decompose(serial, self.buffer_capacity)?;
        let slot_index = self.slots.get(item_index)?;
        if slot_index.serial != serial {
            return None;
        }
        self.release_resource(item_index)
            .map(|(_, loading)| loading)
    }

    /// Changes when a request in flight ends.
    #[cfg(test)]
    pub fn set_expiry(&mut self, serial: u32, expiry: Instant) {
        let mut slots = self.slots.iter_mut();
        if let Some(slot) = slots.find(|slot| slot.serial == serial) {
            slot.expiry = Some(expiry);
        }
    }

    /// Tells whether the time of a request in flight has passed.
    #[must_use]
    pub fn has_expired(&self, serial: u32, currently: Instant) -> bool {
        decompose(serial, self.buffer_capacity)
            .and_then(|(item_index, _)| self.slots.get(item_index))
            .filter(|slot_index| slot_index.serial == serial)
            .and_then(|slot_index| slot_index.expiry)
            .is_some_and(|expiry| expiry <= currently)
    }

    /// Removes any request in flight, to finish them all when the connection closes.
    pub fn extract_any(&mut self) -> Option<(u32, C)> {
        let item_index = self
            .slots
            .iter()
            .position(|slot_index| slot_index.loading.is_some())?;
        self.release_resource(item_index)
    }

    /// The nearest expiry among the requests with a deadline. The single clock is built from it.
    #[must_use]
    pub fn upcoming_expiry(&self) -> Option<Instant> {
        self.slots
            .iter()
            .filter(|slot_index| slot_index.loading.is_some())
            .filter_map(|slot_index| slot_index.expiry)
            .min()
    }

    /// Removes a request whose deadline expired at `currently`. Called until it returns `None`. A reply
    /// that arrives later finds the slot free and is ignored.
    pub fn extract_expired(&mut self, currently: Instant) -> Option<(u32, C)> {
        let item_index = self.slots.iter().position(|slot_index| {
            slot_index.loading.is_some()
                && slot_index
                    .expiry
                    .is_some_and(|upper_bound| upper_bound <= currently)
        })?;
        self.release_resource(item_index)
    }

    /// Empties the slot and leaves it free.
    fn release_resource(&mut self, item_index: usize) -> Option<(u32, C)> {
        let slot_index = self.slots.get_mut(item_index)?;
        let loading = slot_index.loading.take()?;
        let serial = std::mem::take(&mut slot_index.serial);
        slot_index.expiry = None;
        self.occupied_items = self.occupied_items.saturating_sub(1);
        Some((serial, loading))
    }
}

/// Serial that a message answers, and how that request ended, or `None` if it is not a reply or an
/// error.
#[must_use]
pub fn classify_response(correspondence: &MessageText<'_>) -> Option<(u32, EndRequest)> {
    classify_header(correspondence.masthead())
}

/// Same as [`classify_response`] but with only the header: used for a message that cannot be
/// received whole.
#[must_use]
pub fn classify_header(masthead: &Header<'_>) -> Option<(u32, EndRequest)> {
    let serial = masthead.data_fields.serial_response?;
    match masthead.fixed.value_type {
        TypeMessage::ReturnMethod => Some((serial, EndRequest::Response)),
        TypeMessage::Error => Some((serial, EndRequest::ErrorRemote)),
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod tests_common {
    use crate::masthead::{DataFields, Flags, TypeMessage};
    use crate::order::OrderBytes;
    use crate::outgoing_message::WriterMessage;
    use crate::signature::MethodSignature;
    use crate::string::StringValue;

    /// Reply or error for the given serial, without body.
    pub fn response_to(serial: u32, error: bool) -> Vec<u8> {
        let mut buffer_data = [0_u8; 256];
        let data_fields = DataFields {
            serial_response: Some(serial),
            name_error: error.then(|| StringValue::of_text("org.example.Error")),
            signature: Some(MethodSignature::EMPTIES),
            ..DataFields::default()
        };
        let value_type = if error {
            TypeMessage::Error
        } else {
            TypeMessage::ReturnMethod
        };
        WriterMessage::new(
            &mut buffer_data,
            OrderBytes::Small,
            (value_type, Flags::default()),
            1,
            &data_fields,
        )
        .unwrap()
        .complete()
        .unwrap()
        .to_vec()
    }
}

#[cfg(test)]
mod test_suite {
    use std::time::Duration;

    use super::tests_common::response_to;
    use super::*;

    /// Registers a new request from the emitter in the table, with the context as its payload.
    fn register_entry(
        emitter: &mut EmitterSerials,
        table: &mut TableRequests<u64>,
        context: u64,
        expiry: Option<Instant>,
    ) -> (usize, IdentifierRequest) {
        let (item_index, id) = emitter.record().unwrap();
        table
            .register_entry(id.serial(), context, expiry)
            .unwrap_or_else(|_| panic!("serial repetido"));
        (item_index, id)
    }

    /// Emitter and table of the same capacity.
    fn couple(buffer_capacity: usize) -> (EmitterSerials, TableRequests<u64>) {
        (
            EmitterSerials::new(buffer_capacity).unwrap(),
            TableRequests::new(buffer_capacity).unwrap(),
        )
    }

    /// Dispatches a reply the way the loop does: returns the payload and how it ended.
    fn dispatch(table: &mut TableRequests<u64>, bytes: &[u8]) -> Option<(u64, EndRequest)> {
        let (serial, end_point) = classify_response(&MessageText::decode_message(bytes).unwrap())?;
        table
            .finish_work(serial)
            .map(|loading| (loading, end_point))
    }

    fn more(base: Instant, milliseconds: u64) -> Instant {
        base + Duration::from_millis(milliseconds)
    }

    #[test]
    fn rejects_invalid_capacities() {
        assert_eq!(
            EmitterSerials::new(0).err(),
            Some(ErrorRequests::CapacityInvalidates)
        );
        assert_eq!(
            TableRequests::<u64>::new(0).err(),
            Some(ErrorRequests::CapacityInvalidates)
        );
        assert!(TableRequests::<u64>::new(usize::MAX).is_err());
        assert!(EmitterSerials::new(usize::MAX).is_err());
    }

    #[test]
    fn out_of_order_replies_match_their_requests() {
        let (mut emitter, mut table) = couple(8);
        let ids: Vec<_> = (0..5)
            .map(|context| register_entry(&mut emitter, &mut table, context, None).1)
            .collect();
        assert!(ids.iter().all(|id| id.serial() != 0));
        assert_eq!(table.pending_items(), 5);
        assert_eq!(emitter.in_flight(), 5);

        for item_position in [3_usize, 0, 4, 2, 1] {
            let bytes = response_to(ids[item_position].serial(), false);
            assert_eq!(
                dispatch(&mut table, &bytes),
                Some((item_position as u64, EndRequest::Response))
            );
        }
        assert_eq!(table.pending_items(), 0);
    }

    #[test]
    fn remote_error_ends_only_its_request() {
        let (mut emitter, mut table) = couple(4);
        let (_, a) = register_entry(&mut emitter, &mut table, 10, None);
        let (_, b) = register_entry(&mut emitter, &mut table, 20, None);
        let bytes = response_to(a.serial(), true);
        assert_eq!(
            dispatch(&mut table, &bytes),
            Some((10, EndRequest::ErrorRemote))
        );
        assert_eq!(table.pending_items(), 1);
        let bytes = response_to(b.serial(), false);
        assert_eq!(
            dispatch(&mut table, &bytes),
            Some((20, EndRequest::Response))
        );
    }

    #[test]
    fn unknown_or_duplicate_serial_is_ignored() {
        let (mut emitter, mut table) = couple(4);
        let (_, id) = register_entry(&mut emitter, &mut table, 1, None);
        for serial in [id.serial() + 1, 4, 100, u32::MAX] {
            let bytes = response_to(serial, false);
            assert_eq!(dispatch(&mut table, &bytes), None);
        }
        assert!(table.finish_work(0).is_none());
        assert!(table.finish_work(u32::MAX).is_none());
        let bytes = response_to(id.serial(), false);
        assert!(dispatch(&mut table, &bytes).is_some());
        assert_eq!(dispatch(&mut table, &bytes), None);
    }

    #[test]
    fn signal_or_method_call_is_not_a_response() {
        let (mut emitter, mut table) = couple(4);
        let (_, id) = register_entry(&mut emitter, &mut table, 30, None);
        // both say that they answer the request that waits, and neither can
        let fields = crate::DataFields {
            path: Some(crate::DirectoryPath::new(b"/").unwrap()),
            interface: Some(crate::StringValue::of_text("org.example.I")),
            member: Some(crate::StringValue::of_text("Ping")),
            serial_response: Some(id.serial()),
            ..crate::DataFields::default()
        };
        for kind in [TypeMessage::Signal, TypeMessage::CallMethod] {
            let mut buffer = [0_u8; 256];
            let (order, flags) = (crate::OrderBytes::Small, crate::Flags::default());
            let message =
                crate::WriterMessage::new(&mut buffer, order, (kind, flags), 5, &fields).unwrap();
            assert_eq!(dispatch(&mut table, message.complete().unwrap()), None);
        }
        let answer = response_to(id.serial(), false);
        assert_eq!(
            dispatch(&mut table, &answer),
            Some((30, EndRequest::Response))
        );
    }

    #[test]
    fn emitter_with_no_free_slots_does_not_dispatch_and_frees_on_return() {
        let mut emitter = EmitterSerials::new(3).unwrap();
        let acquired: Vec<_> = (0..3).map(|_| emitter.record().unwrap()).collect();
        assert!(emitter.record().is_none(), "no crece");
        assert_eq!(emitter.in_flight(), 3);
        emitter.return_output(acquired[1].0);
        let (item_index, new_item) = emitter.record().unwrap();
        assert_eq!(item_index, acquired[1].0);
        assert_ne!(
            new_item, acquired[1].1,
            "la ranura reutilizada tiene otro serial"
        );
    }

    #[test]
    fn table_rejects_duplicate_serial_and_returns_load() {
        let (mut emitter, mut table) = couple(2);
        let (_, id) = register_entry(&mut emitter, &mut table, 1, None);
        let rejection = table.register_entry(id.serial(), 2, None).err().unwrap();
        assert_eq!(rejection.error, ErrorRequests::SerialInvalid);
        assert_eq!(rejection.loading, 2);
        assert_eq!(table.register_entry(0, 3, None).err().unwrap().loading, 3);
        assert_eq!(table.pending_items(), 1);
    }

    #[test]
    fn expired_deadline_ends_request_and_ignores_late_reply() {
        let (mut emitter, mut table) = couple(4);
        let base = Instant::now();
        let (_, with_timeout) = register_entry(&mut emitter, &mut table, 1, Some(more(base, 10)));
        register_entry(&mut emitter, &mut table, 2, None);
        assert!(table.extract_expired(more(base, 9)).is_none(), "todavía no");
        let (serial, loading) = table.extract_expired(more(base, 10)).unwrap();
        assert_eq!((serial, loading), (with_timeout.serial(), 1));
        assert!(table.extract_expired(more(base, 1000)).is_none());

        let late_item = response_to(with_timeout.serial(), false);
        assert_eq!(dispatch(&mut table, &late_item), None);
        assert_eq!(table.pending_items(), 1);
    }

    #[test]
    fn next_deadline_is_earliest_and_updates() {
        let (mut emitter, mut table) = couple(4);
        let base = Instant::now();
        assert_eq!(table.upcoming_expiry(), None);
        register_entry(&mut emitter, &mut table, 0, None);
        assert_eq!(table.upcoming_expiry(), None, "sin plazo no hay reloj");
        let (_, far) = register_entry(&mut emitter, &mut table, 1, Some(more(base, 500)));
        let (_, nearest) = register_entry(&mut emitter, &mut table, 2, Some(more(base, 50)));
        assert_eq!(table.upcoming_expiry(), Some(more(base, 50)));
        table.finish_work(nearest.serial()).unwrap();
        assert_eq!(table.upcoming_expiry(), Some(more(base, 500)));
        table.finish_work(far.serial()).unwrap();
        assert_eq!(table.upcoming_expiry(), None);
    }

    #[test]
    fn reused_slot_does_not_inherit_previous_timeout() {
        let (mut emitter, mut table) = couple(1);
        let base = Instant::now();
        let (item_index, id) = register_entry(&mut emitter, &mut table, 1, Some(more(base, 5)));
        table.finish_work(id.serial()).unwrap();
        emitter.return_output(item_index);
        register_entry(&mut emitter, &mut table, 2, None);
        assert!(table.extract_expired(more(base, 100)).is_none());
    }

    #[test]
    fn cancellation_ignores_late_response_and_reuses_slot() {
        let (mut emitter, mut table) = couple(1);
        let (item_index, former) = register_entry(&mut emitter, &mut table, 1, None);
        assert_eq!(table.finish_work(former.serial()), Some(1));
        assert_eq!(table.pending_items(), 0);
        assert!(
            table.finish_work(former.serial()).is_none(),
            "cancelar dos veces no hace nada"
        );

        let late_item = response_to(former.serial(), false);
        assert_eq!(dispatch(&mut table, &late_item), None);

        // The single slot is reused with another generation.
        emitter.return_output(item_index);
        let (_, new_item) = register_entry(&mut emitter, &mut table, 2, None);
        assert_ne!(new_item, former);
    }

    #[test]
    fn old_id_neither_cancels_nor_completes_new_request() {
        let (mut emitter, mut table) = couple(1);
        let (item_index, former) = register_entry(&mut emitter, &mut table, 1, None);
        assert!(table.finish_work(former.serial()).is_some());
        emitter.return_output(item_index);
        let (_, new_item) = register_entry(&mut emitter, &mut table, 2, None);

        assert!(
            emitter.index_in_flight(former).is_none(),
            "el emisor no reconoce el serial viejo"
        );
        assert!(table.finish_work(former.serial()).is_none());
        let late_item = response_to(former.serial(), false);
        assert_eq!(dispatch(&mut table, &late_item), None);
        assert_eq!(table.pending_items(), 1, "el pedido nuevo sigue en vuelo");

        let own_property = response_to(new_item.serial(), false);
        assert_eq!(
            dispatch(&mut table, &own_property),
            Some((2, EndRequest::Response))
        );
    }

    #[test]
    fn cancelling_timed_request_removes_it_from_clock() {
        let (mut emitter, mut table) = couple(2);
        let upper_bound = Instant::now() + Duration::from_millis(5);
        let (_, id) = register_entry(&mut emitter, &mut table, 1, Some(upper_bound));
        assert!(table.finish_work(id.serial()).is_some());
        assert_eq!(table.upcoming_expiry(), None);
        assert!(
            table
                .extract_expired(upper_bound + Duration::from_secs(1))
                .is_none()
        );
    }

    #[test]
    fn repeated_reuse_does_not_repeat_live_serial() {
        let (mut emitter, mut table) = couple(3);
        let mut preceding = Vec::new();
        for processing_round in 0..50_u64 {
            let (item_index, id) = register_entry(&mut emitter, &mut table, processing_round, None);
            assert!(!preceding.contains(&id));
            assert!(table.finish_work(id.serial()).is_some());
            emitter.return_output(item_index);
            preceding.push(id);
        }
    }

    // The slots take turns, and after the last serial of one of them nothing else is given: the answer to an
    // old request would be taken for the one of a new request.
    #[test]
    fn a_serial_is_never_given_twice() {
        let mut emitter = EmitterSerials::new(4096).unwrap();
        let slots: Vec<_> = (0..4097)
            .map(|_| {
                let (slot, _) = emitter.record().unwrap();
                emitter.return_output(slot);
                slot
            })
            .collect();
        assert_eq!(
            (slots[0], slots[1], slots[4095], slots[4096]),
            (0, 1, 4095, 0)
        );
        let (slot, last) = {
            let (slot, _) = emitter.record().unwrap();
            emitter.release_input(slot);
            emitter.generations.fill(emitter.rounds - 1);
            emitter.record().unwrap()
        };
        assert!(!emitter.is_exhausted() && last.serial() > u32::MAX - 8192);
        emitter.return_output(slot);
        assert!(emitter.is_exhausted() && emitter.record().is_none());
        assert_eq!(emitter.index_in_flight(last), None);
    }

    #[test]
    fn extracting_any_entry_clears_table() {
        let (mut emitter, mut table) = couple(4);
        for context in 0..4 {
            register_entry(&mut emitter, &mut table, context, None);
        }
        let mut contexts = Vec::new();
        while let Some((_, loading)) = table.extract_any() {
            contexts.push(loading);
        }
        assert_eq!(contexts.len(), 4);
        assert_eq!(table.pending_items(), 0);
    }

    #[test]
    fn emitter_recognizes_only_in_flight_requests() {
        let mut emitter = EmitterSerials::new(2).unwrap();
        let (item_index, id) = emitter.record().unwrap();
        assert_eq!(emitter.index_in_flight(id), Some(item_index));
        emitter.return_output(item_index);
        assert_eq!(emitter.index_in_flight(id), None, "ya terminó");
        assert_eq!(
            emitter.index_in_flight(IdentifierRequest::from_serial(0)),
            None
        );
        // Releasing a slot that is not taken does not duplicate it in the stack.
        emitter.release_input(item_index);
        assert_eq!(emitter.in_flight(), 0);
        assert!(emitter.record().is_some() && emitter.record().is_some());
        assert!(emitter.record().is_none());
    }
}
