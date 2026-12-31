//! Creation of the stream, step by step, undoing each one that fails.

use std::cell::UnsafeCell;
use std::ffi::{CString, c_char, c_void};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, AtomicU64, Ordering};
use std::{mem, ptr};

use super::StreamOutput;
use super::abi::{Events, blindtext_bridge_process};
use super::callback::execute_processing;
use super::context::{Context, change_format, recover_processor, state_transition};
use super::native_api::{ApiOutput, api, context_loop_unique};
use super::resources::{LoopInConstruction, Resources};
use super::thread_join::stop_and_join;
use super::types::{
    ErrorCreationOutput, ErrorStream, ProcessAudio, error_creation, validate_processor,
};
use crate::linux::configuration::ConfigurationOutput;
use crate::linux::{LibraryPipewire, LoopThread};

impl<P: ProcessAudio> StreamOutput<P> {
    /// Prepares resources outside the callback. Does not wait for the server to link the node.
    /// Accepts `PipeWire` 1.4 and later 1.x versions with their own plugins.
    /// # Errors
    /// Returns library, configuration, connection or native resource errors. Rejects a processor
    /// with a different channel count before creating resources.
    pub fn new(
        library: &LibraryPipewire,
        config: ConfigurationOutput,
        processor: P,
    ) -> Result<Self, ErrorStream> {
        Self::new_recoverable(library, config, processor).map_err(|failure| failure.error)
    }

    /// Creates a stream, keeping the processor on recoverable failures.
    /// # Errors
    /// Returns the processor if it was not transferred to the callback or the rollback was safe; if
    /// the barrier fails it returns `None` and keeps the resources in quarantine. Accepts only one
    /// effective RT pool: array `context.data-loops` absent and count absent (default 1) or
    /// canonical `1`. Rejecting a custom configuration before publishing P keeps context/loop due
    /// to an exceptional leak and returns P.
    pub fn new_recoverable(
        library: &LibraryPipewire,
        config: ConfigurationOutput,
        processor: P,
    ) -> Result<Self, ErrorCreationOutput<P>> {
        let processor = validate_processor(config, processor)?;
        let api = match api(*library) {
            Ok(api) => api,
            Err(error) => return Err(error_creation(error, processor)),
        };
        let event_loop = match LoopThread::new(library, c"blindtext-salida") {
            Ok(event_loop) => event_loop,
            Err(error) => return Err(error_creation(error.into(), processor)),
        };
        let (context, events) = prepare_callbacks(config, processor, api);
        match StreamNative::create(api, event_loop, config) {
            Ok(native) => {
                Self::connect_resources(Resources::publish(api, native, context, events), config)
            }
            // Nobody knows the address of the context yet.
            Err(error) => Err(error_creation(error, recover_processor(*context))),
        }
    }

    pub(super) fn with_resources(resources: Resources<P>) -> Self {
        Self {
            resources: Some(resources),
            quarantine: false,
            failure_final: None,
            processed_final: 0,
            delivered_final: 0,
        }
    }

    pub(super) fn connect_resources(
        mut resources: Resources<P>,
        config: ConfigurationOutput,
    ) -> Result<Self, ErrorCreationOutput<P>> {
        if let Err(error) = resources.event_loop.launch() {
            // SAFETY: control did not start; wrapper and handle verify RT before the rollback.
            if !unsafe { resources.join_rt() } {
                return Err(ErrorCreationOutput {
                    error: ErrorStream::Obstacle,
                    processor: None,
                });
            }
            // SAFETY: the stream was never connected or activated, and RT is joined.
            let context = unsafe { resources.destroy() };
            return Err(error_creation(error.into(), recover_processor(context)));
        }
        let Some(outcome) = resources.connect_and_activate(config) else {
            // Without a verified identity, no reachable resource is destroyed.
            resources.context.close_out.store(true, Ordering::Release);
            resources.event_loop.halt();
            return Err(ErrorCreationOutput {
                error: ErrorStream::Obstacle,
                processor: None,
            });
        };
        let mut audio_stream = Self::with_resources(resources);
        if outcome >= 0 {
            return Ok(audio_stream);
        }
        // Closing can join the same loop even if connect partially failed.
        let processor = audio_stream.close_and_recover().ok().flatten();
        Err(ErrorCreationOutput {
            error: if audio_stream.quarantine {
                ErrorStream::Obstacle
            } else {
                ErrorStream::Operation(outcome)
            },
            processor,
        })
    }
}

/// The native objects of a stream that does not know the callbacks yet.
pub(super) struct StreamNative {
    pub(super) event_loop: mem::ManuallyDrop<LoopThread>,
    pub(super) context: ContextNative,
    pub(super) stream: NonNull<c_void>,
}

impl StreamNative {
    pub(super) fn create(
        api: &ApiOutput,
        event_loop: LoopThread,
        config: ConfigurationOutput,
    ) -> Result<Self, ErrorStream> {
        let mut guard = LoopInConstruction::new(event_loop);
        let props = create_properties(api, config)?;
        let context = match create_context_native(api, &mut guard) {
            Ok(context) => context,
            Err(error) => {
                // SAFETY: props is still owned and was not delivered to the stream.
                unsafe { (api.props_free)(props) };
                return Err(error);
            }
        };
        // SAFETY: context and loop live, there is no other control thread.
        let core = unsafe { (api.context_connect)(context.native.as_ptr(), ptr::null_mut(), 0) };
        if core.is_null() {
            let error = std::io::Error::last_os_error();
            context.undo(api, &mut guard);
            // SAFETY: props is still owned and was not delivered to the stream.
            unsafe { (api.props_free)(props) };
            return Err(ErrorStream::Creation(error));
        }
        // SAFETY: core is valid; the call takes ownership of props.
        let stream = unsafe { (api.make)(core, c"blindtext".as_ptr(), props) };
        let Some(stream) = NonNull::new(stream) else {
            let error = std::io::Error::last_os_error();
            context.undo(api, &mut guard);
            return Err(ErrorStream::Creation(error));
        };
        Ok(Self {
            event_loop: guard.transfer(),
            context,
            stream,
        })
    }
}

impl ContextNative {
    /// Destroys the context if its RT thread was joined; otherwise the loop stays alive with it. No
    /// userdata is registered and no control is started.
    pub(super) fn undo(&self, api: &ApiOutput, guard: &mut LoopInConstruction) {
        // SAFETY: control has not started and the handle was retained.
        let joined = unsafe { stop_and_join(api, self.native, self.data, self.thread_rt) };
        if joined {
            // SAFETY: RT joined, no stream was created, and the context owns the core.
            unsafe { (api.context_destroy)(self.native.as_ptr()) };
        }
        guard.exposed = !joined;
    }
}

// Handles of a native stage; explicit close credits join before freeing.
pub(super) struct ContextNative {
    pub(super) native: NonNull<c_void>,
    pub(super) data: NonNull<c_void>,
    pub(super) thread_rt: NonNull<c_void>,
}

// A single native cycle is acquired before publishing Rust callbacks.
pub(super) fn create_context_native(
    api: &ApiOutput,
    guard: &mut LoopInConstruction,
) -> Result<ContextNative, ErrorStream> {
    // SAFETY: loop alive and stopped, used only by its owner.
    let event_loop = unsafe { (api.get_loop)(guard.event_loop.event_loop.as_ptr()) };
    if event_loop.is_null() {
        return Err(ErrorStream::Creation(std::io::Error::last_os_error()));
    }
    guard.exposed = true;
    // SAFETY: the own context receives null properties and a live loop.
    let native = unsafe { (api.context_create)(event_loop, ptr::null_mut(), 0) };
    let Some(native) = NonNull::new(native) else {
        guard.exposed = false;
        return Err(ErrorStream::Creation(std::io::Error::last_os_error()));
    };
    // SAFETY: effective properties of the live private context are queried.
    if !unsafe { context_loop_unique(api, native) } {
        return Err(ErrorStream::ConfigurationLoops);
    }
    // SAFETY: private context and control stopped; the getter starts its RT loop.
    let data = NonNull::new(unsafe { (api.context_loop)(native.as_ptr()) })
        .ok_or(ErrorStream::Obstacle)?;
    // SAFETY: capture early, before cleanup can hide the handle.
    let threadlet =
        NonNull::new(unsafe { (api.data_thread)(data.as_ptr()) }).ok_or(ErrorStream::Obstacle)?;
    Ok(ContextNative {
        native,
        data,
        thread_rt: threadlet,
    })
}

// Builds properties outside the callback; pipewire takes ownership when creating the stream.
pub(super) fn create_properties(
    api: &ApiOutput,
    config: ConfigurationOutput,
) -> Result<*mut c_void, ErrorStream> {
    let (pictures, base) = config.latency_requested();
    let latency =
        CString::new(format!("{pictures}/{base}")).map_err(|_| ErrorStream::Configuration)?;
    // SAFETY: the varargs call ends with the null key and occurs in control.
    let props = unsafe { (api.props_new)(ptr::null::<c_char>()) };
    if props.is_null() {
        return Err(ErrorStream::Creation(std::io::Error::last_os_error()));
    }
    let always = if config.maintain_awake {
        c"true"
    } else {
        c"false"
    };
    for (keycode, input_value) in [
        (c"node.name", c"blindtext"),
        (c"application.name", c"blindtext"),
        (c"media.type", c"Audio"),
        (c"media.category", c"Playback"),
        (c"media.role", c"Accessibility"),
        (c"node.latency", latency.as_c_str()),
        (c"node.always-process", always),
        (c"node.pause-on-idle", c"true"),
        // The session would give back a saved mute, and the reader would start without voice.
        (c"state.restore-props", c"false"),
    ] {
        // SAFETY: props and both strings are alive and valid during the call.
        let outcome = unsafe { (api.props_set)(props, keycode.as_ptr(), input_value.as_ptr()) };
        if outcome < 0 {
            // SAFETY: we still exclusively own the properties.
            unsafe { (api.props_free)(props) };
            return Err(ErrorStream::Operation(outcome));
        }
    }
    Ok(props)
}

// Reserves context and event table before lending their addresses to the provider.
pub(super) fn prepare_callbacks<P: ProcessAudio>(
    config: ConfigurationOutput,
    processor: P,
    api: &'static ApiOutput,
) -> (Box<Context<P>>, Box<Events>) {
    // Capture before moving P; the callback keeps the only mutable reference.
    let errors_processor = processor.counter_errors_callback();
    let errors_initial = errors_processor
        .as_ref()
        .map_or(0, |counter| counter.load(Ordering::Relaxed));
    let context = Box::new(Context {
        input_entry: execute_processing::<P>,
        failure_bridge: AtomicI32::new(0),
        processor: UnsafeCell::new(processor),
        crash: UnsafeCell::new(None),
        close_out: AtomicBool::new(false),
        failure: AtomicBool::new(false),
        cause: AtomicU64::new(0),
        busy: AtomicBool::new(false),
        value_format: AtomicBool::new(false),
        current_status: AtomicI32::new(1),
        starts: AtomicU32::new(0),
        processed_items: AtomicU64::new(0),
        provided: AtomicU64::new(0),
        errors_processor,
        errors_initial,
        stream: AtomicPtr::new(ptr::null_mut()),
        frequency: config.frequency,
        greatest: config.maximum_frames,
        channels: config.channels,
        api: Some(api),
    });
    let events = Box::new(Events {
        version: 2,
        destroy: None,
        state_changed: Some(state_transition::<P>),
        control_info: None,
        io_changed: None,
        param_changed: Some(change_format::<P>),
        add_buffer: None,
        remove_buffer: None,
        process: Some(blindtext_bridge_process),
        drained: None,
        command: None,
        trigger_done: None,
    });
    (context, events)
}
