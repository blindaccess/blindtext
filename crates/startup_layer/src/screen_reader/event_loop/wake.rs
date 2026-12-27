//! The core's wake-up through the bus (f11.029): how long passes from when the bus thread publishes
//! a focus change until the loop takes it. It includes the loop's wake-up and the time it takes to
//! drain the channel. It is stored in a preallocated matrix, without reserving on the focus path,
//! and one line per sample is printed when closing.

use std::io;
use std::time::Duration;

use messages::speak_focus::TYPE_WAKE_BUS;

use super::ReaderLoop;
use crate::diagnostics::output_result::Output;

/// Samples that fit; the excess are discarded.
const CAPACITY: usize = 4_096;

impl ReaderLoop {
    /// Records how long this focus took from the bus, if known, and starts a new wait streak: the
    /// spin, if any, waits for the first PCM of the next order.
    pub(super) fn note_wake(&mut self, cause: u32, observed_lag: Option<Duration>) {
        if let Some(observed_lag) = observed_lag {
            self.wakeups.note(cause, observed_lag);
        }
        self.wait_period.on_progress();
    }
}

/// The run's samples: cause and nanoseconds.
pub struct SamplesWake {
    samples: Box<[(u32, u64)]>,
    length: usize,
}

impl SamplesWake {
    /// Reserves the matrix all at once, when the loop is created.
    #[must_use]
    pub fn new_items() -> Self {
        Self {
            samples: vec![(0, 0); CAPACITY].into_boxed_slice(),
            length: 0,
        }
    }

    /// Stores the bus delay to the loop for this cause, if there is room. Does not reserve.
    pub fn note(&mut self, cause: u32, observed_lag: Duration) {
        let Some(slot_index) = self.samples.get_mut(self.length) else {
            return;
        };
        *slot_index = (
            cause,
            u64::try_from(observed_lag.as_nanos()).unwrap_or(u64::MAX),
        );
        self.length += 1;
    }

    /// One line per sample.
    ///
    /// # Errors
    /// the write fails.
    pub fn print_output(&self, output_result: &mut Output<'_>) -> io::Result<()> {
        for (cause, nanos) in self.samples.iter().take(self.length) {
            output_result.text_line(
                TYPE_WAKE_BUS,
                &[
                    ("causa", i64::from(*cause).into()),
                    ("nanos", i64::try_from(*nanos).unwrap_or(i64::MAX).into()),
                ],
            )?;
        }
        Ok(())
    }
}
