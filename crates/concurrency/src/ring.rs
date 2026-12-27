//! bounded `SPSC` ring with storage reserved when built.

use std::cell::{Cell, UnsafeCell};
use std::mem::MaybeUninit;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

// physical separation of cursors and flags; it does not constitute a latency measurement.
#[repr(align(128))]
struct Separate<T>(T);

const CAPACITY_MAXIMUM: usize = 1_048_576;
const BYTES_MAXIMUM: usize = 64 * 1024 * 1024;

struct Shared<T> {
    elements: Box<[UnsafeCell<MaybeUninit<T>>]>,
    sequence_length: usize,
    list_head: Separate<AtomicUsize>,
    pending_queue: Separate<AtomicUsize>,
    consumer_closed: Separate<AtomicBool>,
    producer_closed: Separate<AtomicBool>,
}

// SAFETY: the producer and the consumer transfer ownership of each T using the head/tail indices
// with Release/Acquire. No shared reference to T is exposed: there is only one producer, one
// consumer, and each slot has a single owner in each phase.
unsafe impl<T: Send> Sync for Shared<T> {}

impl<T> Shared<T> {
    const fn following(&self, item_index: usize) -> usize {
        if item_index == self.sequence_length - 1 {
            0
        } else {
            item_index + 1
        }
    }
}

impl<T> Drop for Shared<T> {
    fn drop(&mut self) {
        let mut list_head = *self.list_head.0.get_mut();
        let pending_queue = *self.pending_queue.0.get_mut();
        while list_head != pending_queue {
            let slot_index = &self.elements[list_head];
            // SAFETY: Compartido is destroyed when both ends disappear, so there are no concurrent
            // producer or consumer. From head up to tail, excluding tail, there are only published
            // values not yet read or destroyed.
            let input_value = unsafe { (*slot_index.get()).assume_init_read() };
            list_head = self.following(list_head);
            self.list_head.0.store(list_head, Ordering::Release);
            drop(input_value);
        }
    }
}

/// error when creating the ring.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ErrorCreationRing {
    /// zero capacity does not allow distinguishing slots.
    CapacityZero,
    /// the capacity is not valid for the type or exceeds the storage limits.
    CapacityExcessive,
    /// reserving the slot storage failed.
    ReserveFailed,
}

impl std::fmt::Display for ErrorCreationRing {
    fn fmt(&self, output_result: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output_result.write_str(match self {
            Self::CapacityZero => "anillo.capacidad_cero",
            Self::CapacityExcessive => "anillo.capacidad_excesiva",
            Self::ReserveFailed => "anillo.reserva_fallida",
        })
    }
}

impl std::error::Error for ErrorCreationRing {}

/// send error that keeps the rejected element.
#[derive(Debug, Eq, PartialEq)]
pub enum ErrorSending<T> {
    /// no queda espacio disponible.
    Filled(T),
    /// the consumer closed its end before accepting the send.
    ConsumerClosed(T),
}

impl<T> ErrorSending<T> {
    /// retrieves the element that did not enter the ring.
    #[must_use]
    pub fn in_element(self) -> T {
        match self {
            Self::Filled(element) | Self::ConsumerClosed(element) => element,
        }
    }
}

/// result of a read from the ring.
#[derive(Debug, Eq, PartialEq)]
pub enum Reading<T> {
    /// an element was removed.
    Element(T),
    /// the ring is still connected but contains no elements.
    Blank,
    /// the producer closed its end and no published elements remain.
    Disconnected,
}

/// producer end; only one producer can exist and its methods receive `&mut self`. It is not
/// shareable between threads by reference:
/// ```
/// fn needs_send<T: Send>() {}
/// needs_send::<concurrency::Producer<u8>>();
/// ```
/// ```compile_fail,E0277
/// fn needs_sync<T: Sync>() {}
/// needs_sync::<concurrency::Producer<u8>>();
/// ```
pub struct Producer<T> {
    shared_value: Arc<Shared<T>>,
    pending_queue: usize,
    _no_sync: std::marker::PhantomData<Cell<()>>,
}

impl<T> Producer<T> {
    /// tries to insert without waiting or reserving memory.
    ///
    /// # Errors
    ///
    /// returns the original element along with the reason if the ring is full or the consumer has
    /// already closed. A send that competes with closing may be published and will be destroyed
    /// when the last end disappears.
    pub fn transmit_message(&mut self, element: T) -> Result<(), ErrorSending<T>> {
        if self.shared_value.consumer_closed.0.load(Ordering::Acquire) {
            return Err(ErrorSending::ConsumerClosed(element));
        }

        let following = self.shared_value.following(self.pending_queue);
        let list_head = self.shared_value.list_head.0.load(Ordering::Acquire);
        if following == list_head {
            return Err(ErrorSending::Filled(element));
        }

        let slot_index = &self.shared_value.elements[self.pending_queue];
        // SAFETY: siguiente(cola) differs from cabeza: a sentinel slot remains, and the tail slot
        // is uninitialized or the consumer has already released it. &mut self guarantees a single
        // writer; the consumer waits for the Release publication of cola.
        unsafe { (*slot_index.get()).write(element) };
        self.pending_queue = following;
        self.shared_value
            .pending_queue
            .0
            .store(following, Ordering::Release);
        Ok(())
    }

    /// Queries the occupancy from the cursor published by the consumer.
    ///
    /// Counts the pending items at that instant. The consumer may keep taking them out.
    #[must_use]
    pub fn occupancy(&self) -> usize {
        let list_head = self.shared_value.list_head.0.load(Ordering::Acquire);
        if self.pending_queue >= list_head {
            self.pending_queue - list_head
        } else {
            self.shared_value.sequence_length - list_head + self.pending_queue
        }
    }

    /// Whether one more element fits. Only this end adds them, so it goes on fitting.
    #[must_use]
    pub fn has_room(&self) -> bool {
        let following = self.shared_value.following(self.pending_queue);
        following != self.shared_value.list_head.0.load(Ordering::Acquire)
    }

    /// Reports whether the consumer has already marked its end as closed.
    #[must_use]
    pub fn consumer_closed(&self) -> bool {
        self.shared_value.consumer_closed.0.load(Ordering::Acquire)
    }
}

impl<T> Drop for Producer<T> {
    fn drop(&mut self) {
        self.shared_value
            .producer_closed
            .0
            .store(true, Ordering::Release);
    }
}

/// consumer end; only one consumer can exist, and its methods take `&mut self`.
///
/// Its destructor does not wait for the producer. Pending items stay bounded by the reserved
/// capacity and are destroyed when the last end disappears. The destructors of the values and the
/// release of the storage run outside the audio callback. The consumer does not allow shared
/// readers either:
/// ```
/// fn needs_send<T: Send>() {}
/// needs_send::<concurrency::Consumer<u8>>();
/// ```
/// ```compile_fail,E0277
/// fn needs_sync<T: Sync>() {}
/// needs_sync::<concurrency::Consumer<u8>>();
/// ```
pub struct Consumer<T> {
    shared_value: Arc<Shared<T>>,
    list_head: usize,
    _no_sync: std::marker::PhantomData<Cell<()>>,
}

impl<T> Consumer<T> {
    /// Checks whether an item is published in the queue, without taking it out.
    #[must_use]
    pub fn there_is_pending(&self) -> bool {
        self.list_head != self.shared_value.pending_queue.0.load(Ordering::Acquire)
    }

    /// Tries to take out an item without waiting or reserving memory.
    ///
    /// When the producer has disconnected, drains the items already published before returning
    /// `Desconectado`.
    pub fn receive(&mut self) -> Reading<T> {
        let mut pending_queue = self.shared_value.pending_queue.0.load(Ordering::Acquire);
        if self.list_head == pending_queue {
            if !self.shared_value.producer_closed.0.load(Ordering::Acquire) {
                return Reading::Blank;
            }
            // The Acquire of the closure synchronizes with the Drop of the producer, which follows
            // its last publication. Reloading cola prevents declaring disconnection from a stale
            // read.
            pending_queue = self.shared_value.pending_queue.0.load(Ordering::Acquire);
            if self.list_head == pending_queue {
                return Reading::Disconnected;
            }
        }

        let slot_index = &self.shared_value.elements[self.list_head];
        // SAFETY: the Acquire load of cola observed the Release publication of the producer; cabeza
        // different from cola attests an initialized slot, and &mut self gives exclusive access to
        // the single consumer. The producer does not reuse it until it acquires the Release
        // publication of the new cabeza.
        let element = unsafe { (*slot_index.get()).assume_init_read() };
        self.list_head = self.shared_value.following(self.list_head);
        self.shared_value
            .list_head
            .0
            .store(self.list_head, Ordering::Release);
        Reading::Element(element)
    }
}

impl<T> Drop for Consumer<T> {
    fn drop(&mut self) {
        // The producer may finish a send it had already started; the last Arc will destroy the
        // pending items when that producer also disappears.
        self.shared_value
            .consumer_closed
            .0
            .store(true, Ordering::Release);
    }
}

/// Creates the pair of ends with fixed capacity and preallocated storage.
///
/// The capacity is the maximum number of pending items; internally one extra slot is reserved as a
/// sentinel. It supports up to 1,048,576 items and 64 MiB of slots, including the sentinel. The
/// reservation happens before the fast path.
///
/// # Errors
///
/// Returns an error for zero capacity, overflow when adding the sentinel, or failures to reserve
/// the slots; it also rejects zero-sized types and memory limits.
pub fn create_ring<T>(
    buffer_capacity: usize,
) -> Result<(Producer<T>, Consumer<T>), ErrorCreationRing> {
    if buffer_capacity == 0 {
        return Err(ErrorCreationRing::CapacityZero);
    }
    let sequence_length = buffer_capacity
        .checked_add(1)
        .ok_or(ErrorCreationRing::CapacityExcessive)?;

    let extent = std::mem::size_of::<T>();
    if extent == 0 {
        return Err(ErrorCreationRing::CapacityExcessive);
    }
    if buffer_capacity > CAPACITY_MAXIMUM
        || sequence_length
            .checked_mul(extent)
            .is_none_or(|bytes| bytes > BYTES_MAXIMUM)
    {
        return Err(ErrorCreationRing::CapacityExcessive);
    }

    let mut elements = Vec::new();
    elements
        .try_reserve_exact(sequence_length)
        .map_err(|_| ErrorCreationRing::ReserveFailed)?;
    elements.resize_with(sequence_length, || UnsafeCell::new(MaybeUninit::uninit()));
    let shared_value = Arc::new(Shared {
        elements: elements.into_boxed_slice(),
        sequence_length,
        list_head: Separate(AtomicUsize::new(0)),
        pending_queue: Separate(AtomicUsize::new(0)),
        consumer_closed: Separate(AtomicBool::new(false)),
        producer_closed: Separate(AtomicBool::new(false)),
    });

    Ok((
        Producer {
            shared_value: Arc::clone(&shared_value),
            pending_queue: 0,
            _no_sync: std::marker::PhantomData,
        },
        Consumer {
            shared_value,
            list_head: 0,
            _no_sync: std::marker::PhantomData,
        },
    ))
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod test_suite {
    use super::{ErrorCreationRing, ErrorSending, Reading, create_ring};
    use std::hint::spin_loop;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    #[test]
    fn rejects_zero_capacity_and_overflow_without_reserving() {
        assert!(matches!(
            create_ring::<u8>(0),
            Err(ErrorCreationRing::CapacityZero)
        ));
        assert!(matches!(
            create_ring::<u8>(usize::MAX),
            Err(ErrorCreationRing::CapacityExcessive)
        ));
    }

    #[test]
    fn distinguishes_empty_from_disconnected_and_keeps_rejections() {
        let (mut producer, mut consumer) = create_ring(1).unwrap();
        assert_eq!(consumer.receive(), Reading::Blank);
        assert_eq!(producer.transmit_message(1), Ok(()));
        assert_eq!(producer.transmit_message(2), Err(ErrorSending::Filled(2)));
        assert_eq!(consumer.receive(), Reading::Element(1));
        drop(producer);
        assert_eq!(consumer.receive(), Reading::Disconnected);
    }

    #[test]
    fn drains_published_items_before_disconnect() {
        let (mut producer, mut consumer) = create_ring(2).unwrap();
        assert_eq!(producer.transmit_message(11), Ok(()));
        assert_eq!(producer.transmit_message(12), Ok(()));
        drop(producer);
        assert_eq!(consumer.receive(), Reading::Element(11));
        assert_eq!(consumer.receive(), Reading::Element(12));
        assert_eq!(consumer.receive(), Reading::Disconnected);
    }

    #[test]
    fn capacity_one_and_wraparound_preserve_order_and_values() {
        let (mut producer, mut consumer) = create_ring(1).unwrap();
        for input_value in 0..128 {
            assert_eq!(producer.transmit_message(input_value), Ok(()));
            assert_eq!(
                producer.transmit_message(input_value + 1000),
                Err(ErrorSending::Filled(input_value + 1000))
            );
            assert_eq!(consumer.receive(), Reading::Element(input_value));
        }
    }

    #[test]
    fn capacity_three_sentinel_index_preserves_slots_when_wrapping_to_zero() {
        let (mut producer, mut consumer) = create_ring(3).unwrap();
        assert_eq!(producer.occupancy(), 0);
        for input_value in [10, 11, 12] {
            assert_eq!(producer.transmit_message(input_value), Ok(()));
        }
        assert_eq!(producer.transmit_message(13), Err(ErrorSending::Filled(13)));
        assert_eq!(producer.occupancy(), 3);
        assert_eq!(consumer.receive(), Reading::Element(10));
        assert_eq!(consumer.receive(), Reading::Element(11));
        assert_eq!(producer.occupancy(), 1);
        assert_eq!(producer.transmit_message(13), Ok(()));
        assert_eq!(producer.occupancy(), 2);
        assert_eq!(producer.transmit_message(14), Ok(()));
        assert_eq!(producer.transmit_message(15), Err(ErrorSending::Filled(15)));
        assert_eq!(producer.occupancy(), 3);
        for anticipated in [12, 13, 14] {
            assert_eq!(consumer.receive(), Reading::Element(anticipated));
        }
        assert_eq!(producer.occupancy(), 0);
    }

    #[test]
    fn destroying_endpoints_releases_once_and_preserves_error_t() {
        struct CountDrop(Arc<AtomicUsize>);

        impl Drop for CountDrop {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }

        let counter = Arc::new(AtomicUsize::new(0));
        let (mut producer, consumer) = create_ring(3).unwrap();
        assert!(
            producer
                .transmit_message(CountDrop(Arc::clone(&counter)))
                .is_ok()
        );
        assert!(
            producer
                .transmit_message(CountDrop(Arc::clone(&counter)))
                .is_ok()
        );
        drop(consumer);
        assert_eq!(counter.load(Ordering::Relaxed), 0);

        let declined = CountDrop(Arc::clone(&counter));
        match producer.transmit_message(declined) {
            Err(ErrorSending::ConsumerClosed(input_value)) => drop(input_value),
            _ => panic!("se esperaba consumidor cerrado"),
        }
        assert_eq!(counter.load(Ordering::Relaxed), 1);
        drop(producer);
        assert_eq!(counter.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn transfers_between_real_threads_with_bounded_timeout() {
        const TOTAL: usize = 20_000;
        const TIMEOUT: Duration = Duration::from_secs(5);

        let (mut producer, mut consumer) = create_ring(32).unwrap();
        let worker = std::thread::spawn(move || {
            let upper_bound = Instant::now() + TIMEOUT;
            for mut input_value in 0..TOTAL {
                loop {
                    match producer.transmit_message(input_value) {
                        Ok(()) => break,
                        Err(ErrorSending::Filled(returned)) => {
                            input_value = returned;
                            assert!(Instant::now() < upper_bound, "plazo del productor agotado");
                            spin_loop();
                        }
                        Err(error) => panic!("falló el productor: {error:?}"),
                    }
                }
            }
        });

        let upper_bound = Instant::now() + TIMEOUT;
        for anticipated in 0..TOTAL {
            loop {
                match consumer.receive() {
                    Reading::Element(input_value) => {
                        assert_eq!(input_value, anticipated);
                        break;
                    }
                    Reading::Blank => {
                        assert!(Instant::now() < upper_bound, "plazo del consumidor agotado");
                        spin_loop();
                    }
                    Reading::Disconnected => panic!("productor desconectado antes de tiempo"),
                }
            }
        }
        worker.join().unwrap();
    }

    #[test]
    fn extreme_values_are_sendable_when_element_is_sendable() {
        fn require_send<T: Send>() {}
        require_send::<super::Producer<u8>>();
        require_send::<super::Consumer<u8>>();
    }
    #[test]
    fn rejects_empty_types_and_reservations_over_budget() {
        assert!(matches!(
            create_ring::<()>(usize::MAX - 1),
            Err(ErrorCreationRing::CapacityExcessive)
        ));
        assert!(matches!(
            create_ring::<u8>(super::CAPACITY_MAXIMUM + 1),
            Err(ErrorCreationRing::CapacityExcessive)
        ));
        assert!(matches!(
            create_ring::<[u8; 128]>(super::CAPACITY_MAXIMUM),
            Err(ErrorCreationRing::CapacityExcessive)
        ));
    }

    #[test]
    fn cursors_and_flags_use_separate_blocks() {
        let (producer, _consumer) = create_ring::<u8>(1).unwrap();
        let shared_value = &*producer.shared_value;
        let addresses = [
            std::ptr::addr_of!(shared_value.list_head) as usize,
            std::ptr::addr_of!(shared_value.pending_queue) as usize,
            std::ptr::addr_of!(shared_value.producer_closed) as usize,
            std::ptr::addr_of!(shared_value.consumer_closed) as usize,
        ];
        for (item_index, direction_value) in addresses.iter().enumerate() {
            assert!(direction_value.is_multiple_of(128));
            for another_item in &addresses[item_index + 1..] {
                assert!(direction_value.abs_diff(*another_item) >= 128);
            }
        }
    }

    #[test]
    fn creation_errors_integrate_with_stderr() {
        fn require_error<T: std::error::Error + Send + Sync>() {}
        require_error::<ErrorCreationRing>();
        assert_eq!(
            ErrorCreationRing::CapacityExcessive.to_string(),
            "anillo.capacidad_excesiva"
        );
    }
}
