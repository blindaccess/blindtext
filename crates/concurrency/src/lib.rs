//! lock-free rings, generation counter and arenas. No own dependencies.

// each `unsafe` block has a `// SAFETY:` comment above it with the invariant that upholds it.
#![allow(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]

mod generation;
pub use generation::{CounterGeneration, MarkGeneration, MarkSlot, ProgressGeneration};

mod ring;
pub use ring::{Consumer, ErrorCreationRing, ErrorSending, Producer, Reading, create_ring};

mod marks;
pub use marks::{Mark, ReaderMarks, WriterMarks, create_marks};

pub mod latency;

mod wait_period;
pub use wait_period::{PolicyWait, StateWait, WaitState};
