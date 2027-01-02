//! The consumer thread that the eSpeak worker notifies when it publishes something new.
//!
//! Whoever reads the PCM with `synthesize` can sleep at a single waiting point (`park`) without
//! polling: it registers its thread with [`Espeak::register_consumer`], and the worker wakes it
//! with `unpark` each time it leaves a PCM block or an end in the ring, when it finishes processing
//! an order, and when synthesis fails. Waking is only a notice: it does not change the
//! backpressure, deadlines or cuts of the worker, and `unpark` neither blocks nor reserves.
//!
//! Registration is done once, from the thread that later calls `synthesize`. A notice that arrives
//! before the consumer falls asleep is not lost: the `unpark` leaves a token that makes the next
//! `park` return immediately.

use std::sync::OnceLock;
use std::thread::Thread;

use super::Espeak;

/// The consumer thread's registration, shared between the front end and the worker. It is written
/// once and afterwards only read, without locks.
#[derive(Default)]
pub(super) struct ConsumerWakeable {
    thread: OnceLock<Thread>,
    #[cfg(test)]
    wakes: std::sync::atomic::AtomicUsize,
    /// The last thread that was woken.
    #[cfg(test)]
    woken: std::sync::Mutex<Option<std::thread::ThreadId>>,
}

impl ConsumerWakeable {
    fn register_entry(&self, threadlet: Thread) -> Result<(), ErrorConsumerSpeech> {
        self.thread
            .set(threadlet)
            .map_err(|_| ErrorConsumerSpeech::AlreadyRegistered)
    }

    /// Wakes the registered consumer. Without a registration, it does nothing.
    pub(super) fn wake(&self) {
        if let Some(threadlet) = self.thread.get() {
            #[cfg(test)]
            self.wakes
                .fetch_add(1, std::sync::atomic::Ordering::Release);
            #[cfg(test)]
            self.woken
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .replace(threadlet.id());
            threadlet.unpark();
        }
    }
}

/// Failed to register the consumer thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ErrorConsumerSpeech {
    /// A consumer is already registered: registration is done only once.
    #[error("voz.consumidor_ya_registrado")]
    AlreadyRegistered,
}

impl Espeak {
    /// Registers the thread that reads the PCM, so the worker wakes it when publishing. Call it
    /// from that same thread (`thread::current()`) before starting to synthesize.
    ///
    /// # Errors
    /// A consumer had already been registered.
    pub fn register_consumer(&self, threadlet: Thread) -> Result<(), ErrorConsumerSpeech> {
        self.shared_value.consumer.register_entry(threadlet)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use std::sync::atomic::Ordering;
    use std::thread;
    use std::time::Duration;

    use concurrency::create_ring;

    use super::super::output_synthesis::OutputSynthesis;
    use super::super::{ModeSynthesis, OrderText, SIZE_BLOCK, Shared};
    use super::*;

    const DEADLINE: Duration = Duration::from_millis(60);

    // How many times the registered consumer was woken.
    fn wakes(consumer: &ConsumerWakeable) -> usize {
        consumer.wakes.load(Ordering::Acquire)
    }

    #[test]
    fn registration_happens_once() {
        let registration = ConsumerWakeable::default();
        assert_eq!(registration.register_entry(thread::current()), Ok(()));
        assert_eq!(
            registration.register_entry(thread::current()),
            Err(ErrorConsumerSpeech::AlreadyRegistered)
        );
    }

    #[test]
    fn wake_does_nothing_without_registration() {
        let registration = ConsumerWakeable::default();
        registration.wake();
        assert_eq!(wakes(&registration), 0);
    }

    // The thread that is registered is the one that wakes up, long before its limit.
    #[test]
    fn a_wake_reaches_the_registered_thread() {
        const LIMIT: Duration = Duration::from_secs(20);
        let registration = std::sync::Arc::new(ConsumerWakeable::default());
        let (tell, told) = std::sync::mpsc::channel();
        let consumer = std::sync::Arc::clone(&registration);
        let is_sent = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let signal = std::sync::Arc::clone(&is_sent);
        let sleeper = thread::spawn(move || {
            consumer.register_entry(thread::current()).unwrap();
            tell.send(thread::current().id()).unwrap();
            let limit = std::time::Instant::now() + LIMIT;
            // a sleep may end by itself, and then the signal has not been sent
            loop {
                let left = limit.saturating_duration_since(std::time::Instant::now());
                if left.is_zero() {
                    return false;
                }
                thread::park_timeout(left);
                if signal.load(Ordering::Acquire) {
                    return std::time::Instant::now() < limit;
                }
            }
        });
        let registered = told.recv_timeout(LIMIT).unwrap();
        is_sent.store(true, Ordering::Release);
        registration.wake();
        assert!(sleeper.join().unwrap(), "nobody woke the consumer");
        assert_eq!(*registration.woken.lock().unwrap(), Some(registered));
    }

    #[test]
    fn publishing_pcm_and_end_wakes_consumer() {
        let shared_value = Shared::capacity_limited(8).unwrap();
        shared_value
            .consumer
            .register_entry(thread::current())
            .unwrap();
        let order = OrderText::new(
            1,
            "a",
            shared_value.epoch.current(),
            ModeSynthesis::TextContent,
        )
        .unwrap();
        let (mut transmit_message, _receive) = create_ring(8).unwrap();
        let mut output_result =
            OutputSynthesis::new(&order, &mut transmit_message, &shared_value, DEADLINE, None);
        assert!(output_result.receive(&[0; SIZE_BLOCK]));
        assert_eq!(wakes(&shared_value.consumer), 1);
        output_result.finalize();
        assert_eq!(wakes(&shared_value.consumer), 2);
    }

    #[test]
    fn synthesis_failure_wakes_consumer() {
        let shared_value = Shared::capacity_limited(8).unwrap();
        shared_value
            .consumer
            .register_entry(thread::current())
            .unwrap();
        shared_value.fail_operation(ffi_espeak::ErrorEspeak::CycleClaimed);
        assert_eq!(wakes(&shared_value.consumer), 1);
    }
}
