//! What the callback and control share, and who owns it.

use std::any::Any;
use std::cell::UnsafeCell;
use std::ffi::{c_char, c_int, c_void};
use std::mem;
use std::ops::Deref;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, AtomicU64, Ordering};

use super::abi::Pod;
use super::native_api::ApiOutput;
use super::types::{FailureOutput, StateOutput};
use crate::linux::value_format::{ResultFormat, analyze_format};

// The number that `pw_stream_state` gives to a stream in use by the graph.
pub(super) const STATE_PLAYING: c_int = 3;

#[repr(C)]
pub(super) struct Context<P> {
    pub(super) input_entry: unsafe extern "C" fn(*mut c_void),
    pub(super) failure_bridge: AtomicI32,
    pub(super) processor: UnsafeCell<P>,
    pub(super) crash: UnsafeCell<Option<Box<dyn Any + Send>>>,
    pub(super) close_out: AtomicBool,
    pub(super) failure: AtomicBool,
    pub(super) cause: AtomicU64,
    pub(super) busy: AtomicBool,
    pub(super) value_format: AtomicBool,
    pub(super) current_status: AtomicI32,
    pub(super) starts: AtomicU32,
    pub(super) processed_items: AtomicU64,
    pub(super) provided: AtomicU64,
    pub(super) errors_processor: Option<Arc<AtomicU64>>,
    pub(super) errors_initial: u64,
    pub(super) stream: AtomicPtr<c_void>,
    pub(super) frequency: u32,
    pub(super) greatest: usize,
    pub(super) channels: u8,
    pub(super) api: Option<&'static ApiOutput>,
}
impl<P> Context<P> {
    pub(super) fn errors_processor(&self) -> u64 {
        self.errors_processor.as_ref().map_or(0, |counter| {
            counter
                .load(Ordering::Relaxed)
                .wrapping_sub(self.errors_initial)
        })
    }

    pub(super) fn register_entry(&self, cause: FailureOutput) {
        self.cause.fetch_max(cause.source_code(), Ordering::AcqRel);
    }

    pub(super) fn cause_failure(&self) -> Option<FailureOutput> {
        let faults = self.errors_processor();
        if faults != 0 {
            return Some(FailureOutput::Processor { faults });
        }
        if self.failure_bridge.load(Ordering::Acquire) != 0 {
            return Some(FailureOutput::Bridge);
        }
        let cause = FailureOutput::of_code(self.cause.load(Ordering::Acquire));
        if self.failure.load(Ordering::Acquire) && cause.is_none_or(FailureOutput::recoverable) {
            return Some(FailureOutput::Protocol);
        }
        if cause.is_some() {
            return cause;
        }
        if self.current_status.load(Ordering::Acquire) == -1 {
            return Some(FailureOutput::StateNative);
        }
        None
    }

    pub(super) fn state_current(&self) -> StateOutput {
        if self.cause_failure().is_some() {
            return StateOutput::Error;
        }
        match self.current_status.load(Ordering::Acquire) {
            1 => StateOutput::Connecting,
            2 => StateOutput::Paused,
            STATE_PLAYING => StateOutput::Playing,
            0 => StateOutput::ClosedItem,
            _ => StateOutput::Error,
        }
    }
}

// SAFETY: the atomic guard protects the processor and the panic slot; the slot is written only once
// and is destroyed in control after the barrier and destroy.
unsafe impl<P: Send> Sync for Context<P> {}

pub(super) unsafe extern "C" fn state_transition<P>(
    data: *mut c_void,
    _previous: c_int,
    new_item: c_int,
    _error: *const c_char,
) {
    // SAFETY: the context lives until after destroy and the field is atomic.
    let context = unsafe { &*data.cast::<Context<P>>() };
    context.current_status.store(new_item, Ordering::Release);
    if new_item == STATE_PLAYING {
        context.starts.fetch_add(1, Ordering::Release);
    }
}
pub(super) unsafe extern "C" fn change_format<P>(data: *mut c_void, id: u32, pod: *const Pod) {
    if id != 4 {
        return;
    }
    // SAFETY: pipewire lends the full pod during the callback; length bounded before the slice.
    let context = unsafe { &*data.cast::<Context<P>>() };
    if pod.is_null() {
        context.value_format.store(false, Ordering::Release);
        return;
    }
    // SAFETY: a non-null pod is lent by pipewire for the entire callback.
    let size = unsafe { (*pod).size as usize };
    if size > 4096 {
        context.value_format.store(false, Ordering::Release);
        context.register_entry(FailureOutput::Protocol);
        return;
    }
    // SAFETY: the pod contract guarantees memory of the indicated size during the callback.
    let bytes = unsafe { std::slice::from_raw_parts(pod.cast::<u8>(), size + 8) };
    let outcome = analyze_format(bytes, context.frequency, context.channels);
    context
        .value_format
        .store(outcome == ResultFormat::Matches, Ordering::Release);
    match outcome {
        ResultFormat::Matches => {}
        ResultFormat::Unlike => context.register_entry(FailureOutput::FormatDifferent),
        ResultFormat::Invalid => context.register_entry(FailureOutput::Protocol),
    }
}

const _: () = {
    assert!(mem::offset_of!(Context<u8>, input_entry) == 0);
    assert!(mem::offset_of!(Context<u8>, failure_bridge) == 8);
};

// Only after quiescence or before connecting: consumes the context in control.
pub(super) fn recover_processor<P>(context: Context<P>) -> P {
    let Context { processor, .. } = context;
    processor.into_inner()
}

// The pointer published to C is never again represented by a Box until closing.
pub(super) struct ContextPublished<P>(pub(super) NonNull<Context<P>>);
impl<P> ContextPublished<P> {
    pub(super) fn publish_value(context: Box<Context<P>>) -> Self {
        Self(NonNull::from(Box::leak(context)))
    }
    pub(super) fn retrieve(self) -> Context<P> {
        // SAFETY: only recovered after joining both loops and destroying the stream.
        *unsafe { Box::from_raw(self.0.as_ptr()) }
    }
}
impl<P> Deref for ContextPublished<P> {
    type Target = Context<P>;
    fn deref(&self) -> &Self::Target {
        // SAFETY: the published context is not freed while the owner exists.
        unsafe { self.0.as_ref() }
    }
}
