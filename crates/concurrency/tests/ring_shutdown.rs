//! Bounded closing races between SPSC ends.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use concurrency::{ErrorSending, Reading, create_ring};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;

const ITERATIONS: usize = if cfg!(miri) { 8 } else { 128 };

#[test]
fn producer_close_does_not_hide_final_publication() {
    for input_value in 0..ITERATIONS {
        let barrier = Arc::new(Barrier::new(2));
        let (mut producer, mut consumer) = create_ring(1).unwrap();

        let barrier_producer = Arc::clone(&barrier);
        let thread_producer = thread::spawn(move || {
            barrier_producer.wait();
            producer.transmit_message(input_value).unwrap();
            drop(producer);
        });

        barrier.wait();
        let mut incoming = 0;
        match consumer.receive() {
            Reading::Element(obtained) => {
                assert_eq!(obtained, input_value);
                incoming += 1;
            }
            Reading::Blank => {}
            Reading::Disconnected => panic!("se ocultó la última publicación"),
        }

        thread_producer.join().unwrap();
        match consumer.receive() {
            Reading::Element(obtained) => {
                assert_eq!(obtained, input_value);
                incoming += 1;
            }
            Reading::Disconnected => {}
            Reading::Blank => panic!("el productor terminó y el anillo quedó vacío"),
        }
        assert_eq!(incoming, 1);
        assert_eq!(consumer.receive(), Reading::Disconnected);
    }
}

#[test]
fn consumer_close_and_competing_send_destroy_value_exactly_once() {
    struct CountDrop(Arc<AtomicUsize>);

    impl Drop for CountDrop {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    for _ in 0..ITERATIONS {
        let barrier = Arc::new(Barrier::new(2));
        let counter = Arc::new(AtomicUsize::new(0));
        let (mut producer, consumer) = create_ring(1).unwrap();

        let barrier_producer = Arc::clone(&barrier);
        let counter_producer = Arc::clone(&counter);
        let thread_producer = thread::spawn(move || {
            barrier_producer.wait();
            let outcome = producer.transmit_message(CountDrop(counter_producer));
            let accepted = match outcome {
                Ok(()) => true,
                Err(ErrorSending::ConsumerClosed(input_value)) => {
                    drop(input_value);
                    false
                }
                Err(ErrorSending::Filled(_)) => panic!("el anillo empezó vacío"),
            };
            drop(producer);
            accepted
        });

        let barrier_consumer = Arc::clone(&barrier);
        let thread_consumer = thread::spawn(move || {
            barrier_consumer.wait();
            drop(consumer);
        });

        let _accepted = thread_producer.join().unwrap();
        thread_consumer.join().unwrap();
        assert_eq!(counter.load(Ordering::Relaxed), 1);
    }
}
