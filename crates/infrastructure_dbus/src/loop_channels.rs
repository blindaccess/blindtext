//! Messages that cross between the client and the loop thread, and the state they share.
//!
//! Everything moves by value through single-producer, single-consumer rings: no message allocates
//! memory, because each request's buffer is allocated once when the loop is created and travels
//! inside the message, outbound with the call and back with the result.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::Thread;
use std::time::Instant;

use ffi_linux::Alarm;

use crate::request_table::EndRequest;

/// A call ready to send, with the request's buffer that contains it.
pub struct RequestSent {
    pub serial: u32,
    pub context: u64,
    pub expiry: Option<Instant>,
    /// Bytes written at the start of the buffer.
    pub length: usize,
    pub buffer_data: Box<[u8]>,
}

/// What the client asks the loop for, in order.
pub enum Order {
    /// Sends the call and waits for its reply.
    Dispatch(RequestSent),
    /// Forgets that request's serial: its reply is ignored.
    Cancel(u32),
    /// Ends the loop; whatever remains in the ring is closed without being sent.
    Close,
}

/// How a request ended, with the buffer that returns to the client.
pub struct ResultLoop {
    pub serial: u32,
    /// Its place among all the answers, from one.
    pub order: u64,
    pub context: u64,
    pub end_point: EndRequest,
    /// Bytes of the reply message at the start of the buffer; zero if there is none.
    pub length: usize,
    pub buffer_data: Box<[u8]>,
}

/// What the client and the loop thread share, without locks.
pub struct Shared {
    /// Wakes the loop when it sleeps in `epoll`.
    pub alarm_loop: Alarm,
    /// Tells the client that there are new results. It is waited on with `epoll` or `poll`.
    pub alarm_client: Alarm,
    /// The loop is about to sleep or is sleeping: whoever leaves it an order must wake it. If it is
    /// awake, it will check the ring before sleeping again.
    pub sleeping: AtomicBool,
    /// Request to stop the loop from outside the order ring.
    pub halt: AtomicBool,
    /// Thread that is woken when there are new results, if the client's owner registered it. It is
    /// written once and afterwards only read: `OnceLock` takes no locks once set.
    pub consumer: OnceLock<Thread>,
    /// How many answers the loop has delivered. Only its thread writes it.
    pub answers: AtomicU64,
}

/// Counts the answers of a loop for what the same thread receives between them.
#[derive(Clone)]
pub struct AnswerCount(pub(crate) Arc<Shared>);

impl AnswerCount {
    /// How many answers came before the message that the loop is delivering.
    #[must_use]
    pub fn now(&self) -> u64 {
        self.0.answers.load(Ordering::Relaxed)
    }
}

impl std::fmt::Debug for AnswerCount {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("AnswerCount")
            .field(&self.now())
            .finish()
    }
}

impl Shared {
    /// Creates the two notices and leaves the consumer unregistered.
    ///
    /// # Errors
    /// System error when creating the descriptors.
    pub fn new_item() -> Result<Self, ffi_linux::Errno> {
        Ok(Self {
            alarm_loop: Alarm::new_item()?,
            alarm_client: Alarm::new_item()?,
            sleeping: AtomicBool::new(false),
            halt: AtomicBool::new(false),
            consumer: OnceLock::new(),
            answers: AtomicU64::new(0),
        })
    }
}
