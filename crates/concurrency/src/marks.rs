//! latency mark ring built on the `SPSC` ring.
//!
//! this module does not read clocks: the monotonic time is supplied by whoever marks. Writing a
//! mark never blocks or reserves memory; if the ring is full the new mark is discarded and counted
//! as lost.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::ring::{Consumer, ErrorCreationRing, Producer, Reading, create_ring};

/// a latency mark: which stage passed, for which cause, and when.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Mark {
    /// stage number; it grows along the course of a cause.
    pub stage: u8,
    /// identifier of the cause (the key or event that originated the phrase).
    pub cause: u32,
    /// monotonic time in nanoseconds, supplied by the caller.
    pub nanos: u64,
}

/// end that writes marks; it lives in the thread that goes through the stages.
pub struct WriterMarks {
    producer: Producer<Mark>,
    losses: Arc<AtomicU64>,
}

impl WriterMarks {
    /// records a mark without blocking or reserving memory. If the ring is full, or the reader has
    /// already closed, it discards the mark and adds a loss.
    pub fn stamp(&mut self, stage: u8, cause: u32, nanos: u64) {
        let mark = Mark {
            stage,
            cause,
            nanos,
        };
        if self.producer.transmit_message(mark).is_err() {
            self.losses.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// number of marks discarded so far.
    #[must_use]
    pub fn losses(&self) -> u64 {
        self.losses.load(Ordering::Relaxed)
    }
}

/// end that reads marks; it lives in the thread that analyzes them.
pub struct ReaderMarks {
    consumer: Consumer<Mark>,
    losses: Arc<AtomicU64>,
}

impl ReaderMarks {
    /// copies the pending marks into `destination`, in order, and returns how many it copied.
    pub fn empty_in(&mut self, destination: &mut [Mark]) -> usize {
        let mut copied_items = 0;
        for gap in destination.iter_mut() {
            match self.consumer.receive() {
                Reading::Element(mark) => *gap = mark,
                Reading::Blank | Reading::Disconnected => break,
            }
            copied_items += 1;
        }
        copied_items
    }

    /// goes through the pending marks, in order, removing them as they are consumed.
    pub fn pending_items(&mut self) -> impl Iterator<Item = Mark> + '_ {
        std::iter::from_fn(move || match self.consumer.receive() {
            Reading::Element(mark) => Some(mark),
            Reading::Blank | Reading::Disconnected => None,
        })
    }

    /// number of marks discarded by the writer so far.
    #[must_use]
    pub fn losses(&self) -> u64 {
        self.losses.load(Ordering::Relaxed)
    }
}

/// creates the writer and reader pair with a fixed capacity in marks.
///
/// # Errors
///
/// returns the ring's error if the capacity is zero or exceeds the limits.
pub fn create_marks(
    buffer_capacity: usize,
) -> Result<(WriterMarks, ReaderMarks), ErrorCreationRing> {
    let (producer, consumer) = create_ring(buffer_capacity)?;
    let losses = Arc::new(AtomicU64::new(0));
    Ok((
        WriterMarks {
            producer,
            losses: Arc::clone(&losses),
        },
        ReaderMarks { consumer, losses },
    ))
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod test_suite {
    use super::{Mark, create_marks};

    #[test]
    fn preserves_order() {
        let (mut output_writer, mut reader) = create_marks(8).unwrap();
        for i in 0..5_u8 {
            output_writer.stamp(i, 7, u64::from(i) * 10);
        }
        let marks: Vec<Mark> = reader.pending_items().collect();
        assert_eq!(marks.len(), 5);
        for (i, mark) in (0_u8..).zip(&marks) {
            assert_eq!(mark.stage, i);
            assert_eq!(mark.cause, 7);
            assert_eq!(mark.nanos, u64::from(i) * 10);
        }
    }

    #[test]
    fn full_ring_discards_and_counts() {
        let (mut output_writer, mut reader) = create_marks(2).unwrap();
        for i in 0..5_u8 {
            output_writer.stamp(i, 1, 0);
        }
        assert_eq!(output_writer.losses(), 3);
        assert_eq!(reader.losses(), 3);
        let mut destination = [Mark::default(); 8];
        assert_eq!(reader.empty_in(&mut destination), 2);
        assert_eq!(destination[0].stage, 0);
        assert_eq!(destination[1].stage, 1);
    }

    #[test]
    fn empty_reader_delivers_nothing() {
        let (_writer, mut reader) = create_marks(4).unwrap();
        let mut destination = [Mark::default(); 4];
        assert_eq!(reader.empty_in(&mut destination), 0);
        assert_eq!(reader.pending_items().count(), 0);
        assert_eq!(reader.losses(), 0);
    }

    #[test]
    fn small_destination_leaves_remainder_pending() {
        let (mut output_writer, mut reader) = create_marks(4).unwrap();
        for i in 0..4_u8 {
            output_writer.stamp(i, 1, 0);
        }
        let mut destination = [Mark::default(); 3];
        assert_eq!(reader.empty_in(&mut destination), 3);
        assert_eq!(reader.pending_items().count(), 1);
    }

    #[test]
    fn zero_capacity_is_an_error() {
        assert!(create_marks(0).is_err());
    }

    #[test]
    fn two_real_threads_preserve_all_samples_in_order() {
        const TOTAL: u32 = 200_000;
        const FIRST: u32 = 512;
        let (mut output_writer, mut reader) = create_marks(1024).unwrap();
        // a first batch that fits is read before the ring is filled, so the reader is there
        let (confirm, confirmed) = std::sync::mpsc::channel();
        let threadlet = std::thread::spawn(move || {
            for i in 0..FIRST {
                output_writer.stamp(1, i, u64::from(i));
            }
            let is_read = confirmed.recv_timeout(std::time::Duration::from_secs(30));
            assert!(is_read.is_ok(), "nobody read the first batch");
            for i in FIRST..TOTAL {
                output_writer.stamp(1, i, u64::from(i));
            }
            output_writer.losses()
        });
        let mut received_items: u64 = 0;
        let mut previous: Option<u32> = None;
        while !threadlet.is_finished() {
            for mark in reader.pending_items() {
                if let Some(prior_entry) = previous {
                    assert!(mark.cause > prior_entry);
                }
                assert_eq!(mark.nanos, u64::from(mark.cause));
                previous = Some(mark.cause);
                received_items += 1;
                if received_items == u64::from(FIRST) {
                    assert_eq!(mark.cause, FIRST - 1, "a mark of the first batch was lost");
                    confirm.send(()).unwrap();
                }
            }
        }
        let losses = threadlet.join().unwrap();
        for mark in reader.pending_items() {
            if let Some(prior_entry) = previous {
                assert!(mark.cause > prior_entry);
            }
            previous = Some(mark.cause);
            received_items += 1;
        }
        assert_eq!(received_items + losses, u64::from(TOTAL));
    }
}
