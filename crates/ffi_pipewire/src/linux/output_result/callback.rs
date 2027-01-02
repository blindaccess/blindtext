//! The RT callback: takes a buffer, fills it with the processor and gives it back.

use std::ffi::{c_int, c_void};
use std::mem;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};

use super::abi::{BufferPw, Dataset};
use super::context::Context;
use super::types::{FailureOutput, ProcessAudio};
use crate::linux::dimension::dimension_output;

pub(super) struct Guard<'a>(pub(super) &'a AtomicBool);
impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(super) unsafe extern "C" fn execute_processing<P: ProcessAudio>(data: *mut c_void) {
    // SAFETY: pipewire guarantees registered userdata and it is kept during destroy.
    let context = unsafe { &*data.cast::<Context<P>>() };
    if context.close_out.load(Ordering::Acquire)
        || context.cause_failure().is_some()
        || context
            .busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return;
    }
    let _guard = Guard(&context.busy);
    if context.close_out.load(Ordering::Acquire) {
        return;
    }
    let stream = context.stream.load(Ordering::Acquire);
    if stream.is_null() {
        return;
    }
    let Some(api) = context.api else {
        return;
    };
    // SAFETY: stream is alive under the close protocol and the callback owns the buffer.
    let buffer = unsafe { (api.dequeue)(stream) };
    if buffer.is_null() {
        return;
    }
    let preceding = context.processed_items.load(Ordering::Relaxed);
    // SAFETY: the guard and the extracted buffer grant exclusive access.
    let valid_state = unsafe { populate(context, buffer) };
    let processed_item = context.processed_items.load(Ordering::Relaxed) != preceding;
    let outcome = deliver_buffer(
        valid_state,
        || {
            // SAFETY: the buffer is transferred to the stream exactly once.
            unsafe { (api.queue)(stream, buffer) }
        },
        || {
            // SAFETY: the invalid buffer has not been transferred yet.
            unsafe { (api.return_result)(stream, buffer) }
        },
    );
    register_result_buffer(context, valid_state, outcome, processed_item);
}

// Each extraction has a single delivery operation even on error.
pub(super) fn deliver_buffer(
    valid_state: bool,
    pending_queue: impl FnOnce() -> c_int,
    return_code: impl FnOnce() -> c_int,
) -> c_int {
    if valid_state {
        pending_queue()
    } else {
        return_code()
    }
}

pub(super) fn register_result_buffer<P>(
    context: &Context<P>,
    valid_state: bool,
    outcome: c_int,
    processed_item: bool,
) {
    // Only a confirmed delivery of executed DSP credits output progress.
    if valid_state && processed_item && outcome >= 0 {
        context.provided.fetch_add(1, Ordering::Release);
    }
    // Why a buffer was rejected is already noted and decides what comes next. One that could not be
    // returned either goes away with its stream.
    if valid_state && outcome < 0 {
        // queue may have enqueued before the error: do not touch or return it again.
        let cause = if outcome == -22 {
            FailureOutput::QueueInvalidates(outcome)
        } else {
            FailureOutput::Queue(outcome)
        };
        context.register_entry(cause);
    }
}

// SAFETY: the buffer is lent exclusively until it is queued or returned, and the guard excludes any
// other access to the processor.
pub(super) unsafe fn populate<P: ProcessAudio>(
    context: &Context<P>,
    buffer: *mut BufferPw,
) -> bool {
    // SAFETY: the caller promises the same.
    match unsafe { fill(context, buffer) } {
        Ok(()) => true,
        Err(cause) => {
            context.register_entry(cause);
            false
        }
    }
}

// SAFETY: the same as `populate`.
pub(super) unsafe fn fill<P: ProcessAudio>(
    context: &Context<P>,
    buffer: *mut BufferPw,
) -> Result<(), FailureOutput> {
    // SAFETY: buffer was lent exclusively until queue/return.
    let b = unsafe { &mut *buffer };
    // SAFETY: the planes belong to that same buffer, and nobody else has them.
    let flat = unsafe { writable_plane(b)? };
    // Bound the writable region before touching the plane or chunk.
    let dimension = dimension_output(
        flat.maxsize,
        b.requested,
        context.greatest,
        context.channels,
    )
    .ok_or(FailureOutput::Protocol)?;
    // SAFETY: Initialize the bounded, aligned, exclusive plane before borrowing floats.
    let destination = unsafe {
        flat.data.cast::<f32>().write_bytes(0, dimension.samples);
        std::slice::from_raw_parts_mut(flat.data.cast::<f32>(), dimension.samples)
    };
    if context.value_format.load(Ordering::Acquire) && !context.failure.load(Ordering::Acquire) {
        // SAFETY: the guard of the callback makes the processor exclusive.
        unsafe { run_processor(context, destination) };
    }
    // SAFETY: non-null chunk lent together with the plane and only used before returning buffer.
    let chunk = unsafe { &mut *flat.chunk };
    chunk.offset = 0;
    chunk.size = dimension.bytes;
    chunk.stride = dimension.stride;
    chunk.flags = 0;
    b.size = dimension.pictures as u64;
    Ok(())
}

// The only plane of the buffer, if it can be written.
//
// SAFETY: the pointers of the buffer are null or belong to its extraction, which is exclusive.
pub(super) unsafe fn writable_plane<'a>(buffer: &BufferPw) -> Result<&'a Dataset, FailureOutput> {
    if buffer.buffer.is_null() {
        return Err(FailureOutput::Protocol);
    }
    // SAFETY: the non-null buffer belongs to the current extraction.
    let spa = unsafe { &*buffer.buffer };
    if spa.n_datas != 1 || spa.datas.is_null() {
        return Err(FailureOutput::Protocol);
    }
    // SAFETY: a non-null plane is part of the exclusive buffer.
    let flat = unsafe { &*spa.datas };
    if flat.data.is_null()
        || flat.chunk.is_null()
        || !matches!(flat.value_type, 1 | 2)
        || !(flat.data as usize).is_multiple_of(mem::align_of::<f32>())
    {
        return Err(FailureOutput::Protocol);
    }
    if flat.flags & 2 == 0 {
        return Err(FailureOutput::BufferNotWritable);
    }
    Ok(flat)
}

// Only captures with panic=unwind (tests and development). In release the workspace uses
// panic=abort: a panic ends the process and does not reach here.
//
// SAFETY: the atomic guard excludes any other access to the processor and to the slot of the panic.
pub(super) unsafe fn run_processor<P: ProcessAudio>(context: &Context<P>, destination: &mut [f32]) {
    // SAFETY: the caller has the guard.
    let outcome = catch_unwind(AssertUnwindSafe(|| unsafe {
        (&mut *context.processor.get()).execute_processing(destination);
    }));
    let Err(payload) = outcome else {
        context.processed_items.fetch_add(1, Ordering::Relaxed);
        return;
    };
    // SAFETY: the guard makes the slot exclusive, also after a failure.
    unsafe {
        *context.crash.get() = Some(payload);
    }
    destination.fill(0.0);
    context.register_entry(FailureOutput::Panic);
    context.failure.store(true, Ordering::Release);
}
