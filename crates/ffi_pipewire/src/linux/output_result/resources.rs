//! The native set of a stream: how it is published, connected and destroyed.

use std::ffi::{c_int, c_void};
use std::ptr::NonNull;
use std::sync::atomic::Ordering;
use std::{mem, ptr};

use super::abi::{Events, HookSpa, Pod};
use super::construction::StreamNative;
use super::context::{Context, ContextPublished};
use super::native_api::ApiOutput;
use super::thread_join::stop_and_join;
use super::types::ProcessAudio;
use crate::linux::LoopThread;
use crate::linux::configuration::ConfigurationOutput;
use crate::linux::value_format::FormatAudio;

/// All that a connected stream has. Without an explicit close it stays alive, because C may keep any
/// of its addresses.
pub(super) struct Resources<P: ProcessAudio> {
    pub(super) event_loop: mem::ManuallyDrop<LoopThread>,
    pub(super) api: &'static ApiOutput,
    pub(super) stream: NonNull<c_void>,
    pub(super) context: ContextPublished<P>,
    pub(super) native: NonNull<c_void>,
    pub(super) data: NonNull<c_void>,
    pub(super) thread_rt: NonNull<c_void>,
    pub(super) hook: Published<HookSpa>,
    pub(super) events: Published<Events>,
}

impl<P: ProcessAudio> Resources<P> {
    /// Lends the callbacks and their context to the stream.
    pub(super) fn publish(
        api: &'static ApiOutput,
        native: StreamNative,
        context: Box<Context<P>>,
        events: Box<Events>,
    ) -> Self {
        let hook = Published::new(Box::new(HookSpa {
            link: [ptr::null_mut(); 2],
            funcs: ptr::null(),
            data: ptr::null_mut(),
            removed: ptr::null(),
            priv_: ptr::null_mut(),
        }));
        let events = Published::new(events);
        let context = ContextPublished::publish_value(context);
        let stream = native.stream;
        // SAFETY: hook, events and userdata are stable until the stream is destroyed.
        unsafe {
            (api.add_events)(
                stream.as_ptr(),
                hook.0.as_ptr(),
                events.0.as_ptr(),
                context.0.as_ptr().cast(),
            );
        }
        context.stream.store(stream.as_ptr(), Ordering::Release);
        Self {
            event_loop: native.event_loop,
            api,
            stream,
            context,
            native: native.context.native,
            data: native.context.data,
            thread_rt: native.context.thread_rt,
            hook,
            events,
        }
    }

    /// Whether the stream runs in the loop of the own context.
    pub(super) fn has_own_loop(&self) -> bool {
        // SAFETY: stream and context are alive, and only control calls this.
        let real = unsafe { (self.api.data_loop)(self.stream.as_ptr()) };
        // SAFETY: data belongs to the live private context.
        let anticipated = unsafe { (self.api.data_get_loop)(self.data.as_ptr()) };
        !real.is_null() && real == anticipated
    }

    /// Connects inactive, and activates only after verifying the real loop. Returns the native
    /// result, or `None` if the loop is another one.
    pub(super) fn connect_and_activate(&self, config: ConfigurationOutput) -> Option<c_int> {
        let value_format = if config.channels == 2 {
            FormatAudio::stereo(config.frequency)
        } else {
            FormatAudio::new(config.frequency)
        };
        let pod = value_format.words().as_ptr().cast::<Pod>();
        self.locked(|| {
            // SAFETY: stream and pod are alive under the lock; the stream starts inactive.
            let outcome = unsafe {
                (self.api.establish_connection)(
                    self.stream.as_ptr(),
                    1,
                    u32::MAX,
                    1 | 2 | 4 | 16,
                    &raw const pod,
                    1,
                )
            };
            if !self.has_own_loop() {
                return None;
            }
            if outcome < 0 {
                return Some(outcome);
            }
            // SAFETY: only the stream whose loop matches is activated.
            Some(unsafe { (self.api.establish_active)(self.stream.as_ptr(), true) })
        })
    }

    /// Does something with the lock of the loop, which is started and belongs to control.
    pub(super) fn locked<T>(&self, work: impl FnOnce() -> T) -> T {
        // SAFETY: the loop is alive, and only its owner uses its lock.
        unsafe { (self.api.lock)(self.event_loop.event_loop.as_ptr()) };
        let outcome = work();
        // SAFETY: pairs with the lock acquired on this thread, also if the work failed.
        unsafe { (self.api.unlock)(self.event_loop.event_loop.as_ptr()) };
        outcome
    }

    /// Whether the stream can take orders. It is asked with the lock, because it may change before.
    pub(super) fn is_available(&self) -> bool {
        self.context.cause_failure().is_none()
            && self.context.failure_bridge.load(Ordering::Acquire) == 0
            && matches!(self.context.current_status.load(Ordering::Acquire), 1..=3)
    }

    /// Joins the RT thread; `false` if it could not be credited.
    ///
    /// # Safety
    /// Control is stopped or did not start, and its lock is not held.
    pub(super) unsafe fn join_rt(&self) -> bool {
        // SAFETY: the handles belong to the live private context, and the caller promises the rest.
        unsafe { stop_and_join(self.api, self.native, self.data, self.thread_rt) }
    }

    /// Destroys everything and gives back the context, which no callback uses any longer.
    ///
    /// # Safety
    /// The control thread and the RT thread are joined.
    pub(super) unsafe fn destroy(mut self) -> Context<P> {
        // SAFETY: both threads joined and userdata lives during destroy.
        unsafe {
            (self.api.destroy_value)(self.stream.as_ptr());
            (self.api.context_destroy)(self.native.as_ptr());
        }
        // SAFETY: stream and context no longer hold the loop, events or userdata.
        unsafe {
            mem::ManuallyDrop::drop(&mut self.event_loop);
        }
        let Self {
            context,
            hook,
            events,
            ..
        } = self;
        // SAFETY: the stream holds no hook or table.
        unsafe {
            hook.release_resource();
            events.release_resource();
        }
        context.retrieve()
    }
}

pub(super) struct Published<T>(pub(super) NonNull<T>);
impl<T> Published<T> {
    pub(super) fn new(input_value: Box<T>) -> Self {
        Self(NonNull::from(Box::leak(input_value)))
    }
}
impl<T> Published<T> {
    pub(super) unsafe fn release_resource(self) {
        // SAFETY: caller credits that the stream no longer uses the address.
        unsafe {
            drop(Box::from_raw(self.0.as_ptr()));
        }
    }
}

// If the native context stays alive on unwind, the loop must stay alive too.
pub(super) struct LoopInConstruction {
    pub(super) event_loop: mem::ManuallyDrop<LoopThread>,
    pub(super) exposed: bool,
}
impl LoopInConstruction {
    pub(super) fn new(event_loop: LoopThread) -> Self {
        Self {
            event_loop: mem::ManuallyDrop::new(event_loop),
            exposed: false,
        }
    }
    pub(super) fn transfer(mut self) -> mem::ManuallyDrop<LoopThread> {
        // SAFETY: extracted only once and the guard does not destroy it again.
        let event_loop = unsafe { mem::ManuallyDrop::take(&mut self.event_loop) };
        self.exposed = true;
        mem::ManuallyDrop::new(event_loop)
    }
}
impl Drop for LoopInConstruction {
    fn drop(&mut self) {
        if !self.exposed {
            // SAFETY: the native context does not keep the loop.
            unsafe {
                mem::ManuallyDrop::drop(&mut self.event_loop);
            }
        }
    }
}
