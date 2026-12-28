//! The adapter of the `RegistroLatencia` port over the `concurrencia` mark ring.
//!
//! Each thread that marks has its own preallocated ring and its own `RegistroEnAnillo`; marking
//! neither blocks nor reserves memory (if the ring is full the mark is discarded and counted).

use application_layer::RecordLatency;
use concurrency::WriterMarks;

/// The writer end of a mark ring, seen as the `RegistroLatencia` port.
pub struct RecordInRing {
    output_writer: WriterMarks,
}

impl RecordInRing {
    /// Wraps the writer of an already created ring.
    #[must_use]
    pub const fn new_item(output_writer: WriterMarks) -> Self {
        Self { output_writer }
    }
}

impl RecordLatency for RecordInRing {
    #[inline]
    fn stamp(&mut self, stage: u8, cause: u32, nanos: u64) {
        self.output_writer.stamp(stage, cause, nanos);
    }

    fn losses(&self) -> u64 {
        self.output_writer.losses()
    }
}

#[cfg(test)]
mod test_suite {
    use std::cell::RefCell;
    use std::hint::black_box;

    use super::*;
    use concurrency::{ReaderMarks, create_marks};

    #[test]
    fn port_marks_reach_ring_in_order_with_their_causes() {
        let (output_writer, mut screen_reader) = create_marks(4).unwrap();
        let mut registration = RecordInRing::new_item(output_writer);
        registration.stamp(1, 9, 100);
        registration.stamp(2, 9, 250);
        let marks: Vec<_> = screen_reader.pending_items().collect();
        assert_eq!(marks.len(), 2);
        assert_eq!(
            (marks[0].stage, marks[0].cause, marks[0].nanos),
            (1, 9, 100)
        );
        assert_eq!(
            (marks[1].stage, marks[1].cause, marks[1].nanos),
            (2, 9, 250)
        );
        assert_eq!(registration.losses(), 0);
    }

    #[test]
    fn full_ring_discards_and_counts_without_blocking() {
        let (output_writer, _reader) = create_marks(2).unwrap();
        let mut registration = RecordInRing::new_item(output_writer);
        for i in 0..5_u8 {
            registration.stamp(i, 1, 0);
        }
        assert_eq!(registration.losses(), 3);
    }

    /// Marks per timed batch: the cost of reading the clock to measure (about 25 ns) is spread
    /// across all of them and does not pollute a mark's number.
    const MARKS_PER_BATCH: u32 = 2_048;
    /// Timed batches per series in release, which is where it is measured.
    const BATCHES: usize = 20_000;
    /// In debug the test only checks that the measurement runs and that no mark is lost: the
    /// numbers of an unoptimized build say nothing.
    const BATCHES_IN_DEBUGGING: usize = 20;

    /// A series of `tandas` batches: the average cost per mark of each, in hundredths of a
    /// nanosecond. Between batches it empties the ring untimed, as the reader would, and every mark
    /// has to be there.
    fn series_of_costs(
        batches: usize,
        mut stamp: impl FnMut(u32),
        collect: &mut dyn FnMut() -> usize,
    ) -> Vec<u64> {
        use std::time::Instant;
        let mut sequence_set = Vec::with_capacity(batches);
        for _ in 0..batches {
            let startup_state = Instant::now();
            for i in 0..MARKS_PER_BATCH {
                stamp(i);
            }
            let total = u64::try_from(startup_state.elapsed().as_nanos()).unwrap_or(u64::MAX);
            sequence_set.push(total * 100 / u64::from(MARKS_PER_BATCH));
            assert_eq!(collect(), MARKS_PER_BATCH as usize, "a mark was lost");
        }
        sequence_set
    }

    // Empty a ring, and count what it had.
    fn collect_marks(reader: &RefCell<ReaderMarks>) -> usize {
        reader.borrow_mut().pending_items().map(black_box).count()
    }

    /// Writes the percentiles of a series in hundredths of a nanosecond as `n,nn`.
    fn explain(object_name: &str, mut sequence_set: Vec<u64>) {
        use concurrency::latency::percentiles::calculate;
        let p = calculate(&mut sequence_set).unwrap();
        let hundredths =
            |input_value: u64| format!("{},{:02} ns", input_value / 100, input_value % 100);
        println!(
            "{object_name}: n={} tandas de {MARKS_PER_BATCH} marcas, p50 {}, p95 {}, p99 {}, maximo {}",
            sequence_set.len(),
            hundredths(p.p50),
            hundredths(p.p95),
            hundredths(p.p99),
            hundredths(p.greatest)
        );
    }

    /// Measures the cost of a mark through the port, in two series: only the port (`marcar` with
    /// the time already given) and the full marker (which also reads `CLOCK_MONOTONIC` via
    /// `Instant`). `cargo test --release -p arranque costo_de_una_marca -- --nocapture` (in debug
    /// it only checks that it runs, with few batches).
    #[test]
    fn one_mark_per_port_cost() {
        use super::super::stages::{Marker, Stage};
        use std::time::Instant;
        let (output_writer, screen_reader) = create_marks(4096).unwrap();
        let registration = RefCell::new(RecordInRing::new_item(output_writer));
        let screen_reader = RefCell::new(screen_reader);
        let batches = if cfg!(debug_assertions) {
            BATCHES_IN_DEBUGGING
        } else {
            BATCHES
        };
        let port = series_of_costs(
            batches,
            |i| {
                registration
                    .borrow_mut()
                    .stamp(1, black_box(i), u64::from(i));
            },
            &mut || collect_marks(&screen_reader),
        );
        explain("puerto RegistroLatencia", port);
        let (output_writer, screen_reader) = create_marks(4096).unwrap();
        let indicator = RefCell::new(Marker::new_item(
            RecordInRing::new_item(output_writer),
            Instant::now(),
        ));
        let screen_reader = RefCell::new(screen_reader);
        let complete_item = series_of_costs(
            batches,
            |i| {
                indicator
                    .borrow_mut()
                    .stamp(Stage::OrderTOSpeech, black_box(i));
            },
            &mut || collect_marks(&screen_reader),
        );
        explain("marcador con reloj", complete_item);
    }
}
