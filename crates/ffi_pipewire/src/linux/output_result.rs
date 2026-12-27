//! Interleaved mono or stereo output for standard pipewire 1.4.x or 1.6.x. Its version and method
//! table do not authenticate the provider.

#[cfg(not(target_pointer_width = "64"))]
compile_error!("pipewire salida requiere arquitectura de 64 bits");

use std::any::Any;
use std::cell::UnsafeCell;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::mem;
use std::ops::Deref;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use super::configuration::ConfigurationOutput;
use super::dictionary::{Dictionary, properties_awake_match, with_properties_awake};
use super::dimension::dimension_output;
use super::value_format::{FormatAudio, ResultFormat, analyze_format};
use super::{LibraryPipewire, LoopThread};

/// Exclusive nonblocking, allocation-free receiver with interleaved left and right stereo samples.
pub trait ProcessAudio: Send + 'static {
    /// Number of samples per frame; existing mono implementations keep 1.
    fn channels(&self) -> u8 {
        1
    }
    /// DSP capacity in frames; by default it accepts the existing native maximum.
    fn maximum_frames(&self) -> usize {
        8192
    }
    /// Checked only before transferring the processor to RT. control keeps this independent
    /// counter; it never obtains `&P` while RT uses `&mut P`. The producer increments without
    /// resetting and control only reads; it supports modular wrap.
    fn counter_errors_callback(&self) -> Option<Arc<AtomicU64>> {
        None
    }
    fn execute_processing(&mut self, output_result: &mut [f32]);
    /// Whether what it gave last belongs to something that has been cut since. An output that
    /// still keeps a part of that block leaves it out.
    fn is_cut(&self) -> bool {
        false
    }
}

fn check_processor<P: ProcessAudio>(
    config: ConfigurationOutput,
    processor: &P,
) -> Result<(), ErrorStream> {
    if config.channels != processor.channels() || config.maximum_frames > processor.maximum_frames()
    {
        return Err(ErrorStream::Configuration);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateOutput {
    Connecting,
    Paused,
    Playing,
    ClosedItem,
    Error,
}

/// Cause of the failure, published from the callback and read by control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureOutput {
    FormatDifferent,
    BufferNotWritable,
    Queue(i32),
    StateNative,
    QueueInvalidates(i32),
    Return(i32),
    Protocol,
    Panic,
    Bridge,
    Processor { faults: u64 },
}
impl FailureOutput {
    /// A remote failure uses the bounded reconnection policy.
    #[must_use]
    pub const fn recoverable(self) -> bool {
        match self {
            Self::FormatDifferent | Self::BufferNotWritable => true,
            Self::Queue(source_code) => source_code < 0 && source_code != -22,
            _ => false,
        }
    }
    fn source_code(self) -> u64 {
        match self {
            Self::FormatDifferent => 1_u64 << 32,
            Self::BufferNotWritable => 2_u64 << 32,
            Self::Queue(source_code) => {
                (3_u64 << 32) | u64::from(u32::from_ne_bytes(source_code.to_ne_bytes()))
            }
            Self::StateNative => 4_u64 << 32,
            Self::QueueInvalidates(source_code) => {
                (5_u64 << 32) | u64::from(u32::from_ne_bytes(source_code.to_ne_bytes()))
            }
            Self::Return(source_code) => {
                (6_u64 << 32) | u64::from(u32::from_ne_bytes(source_code.to_ne_bytes()))
            }
            Self::Protocol => 7_u64 << 32,
            Self::Panic => 8_u64 << 32,
            Self::Bridge => 9_u64 << 32,
            Self::Processor { .. } => 10_u64 << 32,
        }
    }
    fn of_code(source_code: u64) -> Option<Self> {
        let bajo = u32::try_from(source_code & u64::from(u32::MAX)).ok()?;
        let original = i32::from_ne_bytes(bajo.to_ne_bytes());
        match source_code >> 32 {
            1 => Some(Self::FormatDifferent),
            2 => Some(Self::BufferNotWritable),
            3 => Some(Self::Queue(original)),
            4 => Some(Self::StateNative),
            5 => Some(Self::QueueInvalidates(original)),
            6 => Some(Self::Return(original)),
            7 => Some(Self::Protocol),
            8 => Some(Self::Panic),
            9 => Some(Self::Bridge),
            _ => None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ErrorStream {
    #[error("pipewire.configuracion_salida")]
    Configuration,
    #[error("pipewire.configuracion_lazos_no_admitida")]
    ConfigurationLoops,
    #[error("pipewire.runtime_incompatible")]
    RuntimeIncompatible,
    #[error("pipewire.simbolo_salida")]
    Symbol(#[source] Arc<libloading::Error>),
    #[error("pipewire.creacion_salida")]
    Creation(#[source] std::io::Error),
    #[error("pipewire.lazo_salida: {0}")]
    ReaderLoop(#[from] crate::ErrorLoop),
    #[error("pipewire.operacion_salida: {0}")]
    Operation(i32),
    #[error("pipewire.barrera_no_disponible")]
    Obstacle,
    #[error("pipewire.flujo_no_disponible")]
    NoAvailable,
    #[error("pipewire.fallo_salida: {0:?}")]
    FailureOutput(FailureOutput),
    #[error("pipewire.errores_procesador: {faults}")]
    Processor { faults: u64 },
    #[error("pipewire.propiedad_no_aplicada")]
    PropertyNoApplied,
}

/// Creation error with the processor when it could recover without active callbacks. `None`
/// indicates quarantine: the native set keeps the processor.
#[derive(thiserror::Error)]
#[error("{error}")]
pub struct ErrorCreationOutput<P> {
    #[source]
    pub error: ErrorStream,
    pub processor: Option<P>,
}

impl<P> std::fmt::Debug for ErrorCreationOutput<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ErrorCreacionSalida")
            .field("error", &self.error)
            .field("procesador_disponible", &self.processor.is_some())
            .finish()
    }
}

fn error_creation<P>(error: ErrorStream, processor: P) -> ErrorCreationOutput<P> {
    ErrorCreationOutput {
        error,
        processor: Some(processor),
    }
}

fn validate_processor<P: ProcessAudio>(
    config: ConfigurationOutput,
    processor: P,
) -> Result<P, ErrorCreationOutput<P>> {
    match check_processor(config, &processor) {
        Ok(()) => Ok(processor),
        Err(error) => Err(error_creation(error, processor)),
    }
}

/// Native `pw_time` snapshot without conversion; does not credit physical output. `rate_num` and
/// `rate_denom` correspond to `spa_fraction rate`.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TimeOutput {
    pub now: i64,
    pub rate_num: u32,
    pub rate_denom: u32,
    pub ticks: u64,
    pub delay: i64,
    pub queued: u64,
    pub buffered: u64,
    pub queued_buffers: u32,
    pub avail_buffers: u32,
    pub size: u64,
}

#[repr(C)]
struct Chunk {
    offset: u32,
    size: u32,
    stride: i32,
    flags: i32,
}
#[repr(C)]
struct Dataset {
    value_type: u32,
    flags: u32,
    fd: i64,
    mapoffset: u32,
    maxsize: u32,
    data: *mut c_void,
    chunk: *mut Chunk,
}
#[repr(C)]
struct BufferSpa {
    n_goals: u32,
    n_datas: u32,
    goals: *mut c_void,
    datas: *mut Dataset,
}
#[repr(C)]
struct BufferPw {
    buffer: *mut BufferSpa,
    user_data: *mut c_void,
    size: u64,
    requested: u64,
    time: u64,
}
#[repr(C)]
struct Pod {
    size: u32,
    value_type: u32,
}
#[repr(C)]
struct Events {
    version: u32,
    destroy: Option<unsafe extern "C" fn(*mut c_void)>,
    state_changed: Option<unsafe extern "C" fn(*mut c_void, c_int, c_int, *const c_char)>,
    control_info: Option<unsafe extern "C" fn(*mut c_void, u32, *const c_void)>,
    io_changed: Option<unsafe extern "C" fn(*mut c_void, u32, *mut c_void, u32)>,
    param_changed: Option<unsafe extern "C" fn(*mut c_void, u32, *const Pod)>,
    add_buffer: Option<unsafe extern "C" fn(*mut c_void, *mut BufferPw)>,
    remove_buffer: Option<unsafe extern "C" fn(*mut c_void, *mut BufferPw)>,
    process: Option<unsafe extern "C" fn(*mut c_void)>,
    drained: Option<unsafe extern "C" fn(*mut c_void)>,
    command: Option<unsafe extern "C" fn(*mut c_void, *const c_void)>,
    trigger_done: Option<unsafe extern "C" fn(*mut c_void)>,
}
// Opaque pointers: no SPA table is read from Rust.
type LoopPw = c_void;

#[repr(C)]
struct HookSpa {
    link: [*mut c_void; 2],
    funcs: *const c_void,
    data: *mut c_void,
    removed: *const c_void,
    priv_: *mut c_void,
}

// SAFETY: The C bridge receives a stable Context with a matching callback prefix until join and destruction.
unsafe extern "C" {
    fn blindtext_bridge_process(data: *mut c_void);
}

// LP64 expectations; check against the C probes on each architecture and version.
const _: () = {
    assert!(mem::size_of::<TimeOutput>() == 64);
    assert!(mem::offset_of!(TimeOutput, now) == 0);
    assert!(mem::offset_of!(TimeOutput, rate_num) == 8);
    assert!(mem::offset_of!(TimeOutput, rate_denom) == 12);
    assert!(mem::offset_of!(TimeOutput, ticks) == 16);
    assert!(mem::offset_of!(TimeOutput, delay) == 24);
    assert!(mem::offset_of!(TimeOutput, queued) == 32);
    assert!(mem::offset_of!(TimeOutput, buffered) == 40);
    assert!(mem::offset_of!(TimeOutput, queued_buffers) == 48);
    assert!(mem::offset_of!(TimeOutput, avail_buffers) == 52);
    assert!(mem::offset_of!(TimeOutput, size) == 56);
    assert!(mem::size_of::<Events>() == 96);
    assert!(mem::offset_of!(Events, process) == 64);
    assert!(mem::size_of::<BufferPw>() == 40);
    assert!(mem::offset_of!(BufferPw, requested) == 24);
    assert!(mem::size_of::<BufferSpa>() == 24);
    assert!(mem::size_of::<Dataset>() == 40);
    assert!(mem::offset_of!(Dataset, data) == 24);
    assert!(mem::size_of::<Chunk>() == 16);
    assert!(mem::offset_of!(Context<u8>, input_entry) == 0);
    assert!(mem::offset_of!(Context<u8>, failure_bridge) == 8);
    assert!(mem::offset_of!(Events, version) == 0);
    assert!(mem::offset_of!(Events, destroy) == 8);
    assert!(mem::offset_of!(Events, state_changed) == 16);
    assert!(mem::offset_of!(Events, control_info) == 24);
    assert!(mem::offset_of!(Events, io_changed) == 32);
    assert!(mem::offset_of!(Events, param_changed) == 40);
    assert!(mem::offset_of!(Events, add_buffer) == 48);
    assert!(mem::offset_of!(Events, remove_buffer) == 56);
    assert!(mem::offset_of!(Events, drained) == 72);
    assert!(mem::offset_of!(Events, command) == 80);
    assert!(mem::offset_of!(Events, trigger_done) == 88);
    assert!(mem::offset_of!(BufferPw, buffer) == 0);
    assert!(mem::offset_of!(BufferPw, user_data) == 8);
    assert!(mem::offset_of!(BufferPw, size) == 16);
    assert!(mem::offset_of!(BufferPw, time) == 32);
    assert!(mem::offset_of!(BufferSpa, n_goals) == 0);
    assert!(mem::offset_of!(BufferSpa, n_datas) == 4);
    assert!(mem::offset_of!(BufferSpa, goals) == 8);
    assert!(mem::offset_of!(BufferSpa, datas) == 16);
    assert!(mem::offset_of!(Dataset, value_type) == 0);
    assert!(mem::offset_of!(Dataset, flags) == 4);
    assert!(mem::offset_of!(Dataset, fd) == 8);
    assert!(mem::offset_of!(Dataset, mapoffset) == 16);
    assert!(mem::offset_of!(Dataset, maxsize) == 20);
    assert!(mem::offset_of!(Dataset, chunk) == 32);
    assert!(mem::offset_of!(Chunk, offset) == 0);
    assert!(mem::offset_of!(Chunk, size) == 4);
    assert!(mem::offset_of!(Chunk, stride) == 8);
    assert!(mem::offset_of!(Chunk, flags) == 12);
    assert!(mem::size_of::<Pod>() == 8);
    assert!(mem::offset_of!(Pod, size) == 0);
    assert!(mem::offset_of!(Pod, value_type) == 4);
    assert!(mem::offset_of!(HookSpa, link) == 0);
    assert!(mem::offset_of!(HookSpa, data) == 24);
    assert!(mem::offset_of!(HookSpa, removed) == 32);
    assert!(mem::offset_of!(HookSpa, priv_) == 40);
    assert!(mem::size_of::<HookSpa>() == 48);
    assert!(mem::offset_of!(HookSpa, funcs) == 16);
};

// Public prefix SPA ThreadUtils v0 until join; it is installed only when closing, after control is
// joined. No start or provider change is allowed in that stretch.
type CreateThreadSpa = unsafe extern "C" fn(
    *mut c_void,
    *const Dictionary,
    unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    *mut c_void,
) -> *mut c_void;
type JoinThreadSpa = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> c_int;
#[repr(C)]
struct ReturnsSpa {
    functions: *const c_void,
    project_data: *mut c_void,
}
#[repr(C)]
struct UtilitiesThreadSpa {
    value_type: *const c_char,
    version: u32,
    returns: ReturnsSpa,
}
#[repr(C)]
struct MethodsThreadSpa {
    version: u32,
    make: Option<CreateThreadSpa>,
    combine: Option<JoinThreadSpa>,
}
const _: () = {
    assert!(mem::size_of::<UtilitiesThreadSpa>() == 32);
    assert!(mem::offset_of!(UtilitiesThreadSpa, version) == 8);
    assert!(mem::offset_of!(UtilitiesThreadSpa, returns) == 16);
    assert!(mem::size_of::<MethodsThreadSpa>() == 24);
    assert!(mem::offset_of!(MethodsThreadSpa, make) == 8);
    assert!(mem::offset_of!(MethodsThreadSpa, combine) == 16);
};
static METHODS_UNION: MethodsThreadSpa = MethodsThreadSpa {
    version: 0,
    make: None,
    combine: Some(join_registered),
};

#[repr(C)]
struct UnionThread {
    interface: UtilitiesThreadSpa,
    original: JoinThreadSpa,
    accessible_object: *mut c_void,
    threadlet: NonNull<c_void>,
    attempt: AtomicBool,
    invalid_value: AtomicBool,
    outcome: AtomicI32,
}
impl UnionThread {
    fn new_instance(
        original: JoinThreadSpa,
        accessible_object: *mut c_void,
        threadlet: NonNull<c_void>,
    ) -> Published<Self> {
        let mut union = Box::new(Self {
            interface: UtilitiesThreadSpa {
                value_type: c"Spa:Pointer:Interface:ThreadUtils".as_ptr(),
                version: 0,
                returns: ReturnsSpa {
                    functions: (&raw const METHODS_UNION).cast(),
                    project_data: ptr::null_mut(),
                },
            },
            original,
            accessible_object,
            threadlet,
            attempt: AtomicBool::new(false),
            invalid_value: AtomicBool::new(false),
            outcome: AtomicI32::new(i32::MIN),
        });
        union.interface.returns.project_data = ptr::from_mut(&mut *union).cast();
        Published::new_item(union)
    }

    // stop may skip join if running is already false; keeping the early handle allows joining that
    // thread while still in cleanup. A failed attempt is not retried.
    unsafe fn finish_work(&self) -> bool {
        if !self.attempt.load(Ordering::Acquire) {
            // SAFETY: the object is published stably and the provider/thread remain alive.
            unsafe {
                join_registered(
                    ptr::from_ref(self).cast_mut().cast(),
                    self.threadlet.as_ptr(),
                    ptr::null_mut(),
                );
            }
        }
        !self.invalid_value.load(Ordering::Acquire) && self.outcome.load(Ordering::Acquire) == 0
    }
}
unsafe extern "C" fn join_registered(
    project_data: *mut c_void,
    threadlet: *mut c_void,
    return_code: *mut *mut c_void,
) -> c_int {
    // SAFETY: cb.data points to the stable UnionHilo installed by the exclusive owner.
    let union = unsafe { &*project_data.cast::<UnionThread>() };
    if union.attempt.swap(true, Ordering::AcqRel) || threadlet != union.threadlet.as_ptr() {
        union.invalid_value.store(true, Ordering::Release);
        return -22;
    }
    // SAFETY: SPA public signature and original provider alive until the context is destroyed;
    // delegated only once, keeping its bookkeeping and native return.
    let outcome = unsafe { (union.original)(union.accessible_object, threadlet, return_code) };
    union.outcome.store(outcome, Ordering::Release);
    outcome
}

// The wrapper is leaked with the quarantine if join is not credited. A pointer to a stack installed
// in C is never left, and it is not freed automatically on exit by error.
unsafe fn stop_and_join(
    api: &ApiOutput,
    native: NonNull<c_void>,
    data: NonNull<c_void>,
    threadlet: NonNull<c_void>,
) -> bool {
    // SAFETY: private context alive and control stopped, with no provider changes.
    let mut original = unsafe {
        (api.context_object)(
            native.as_ptr(),
            c"Spa:Pointer:Interface:ThreadUtils".as_ptr(),
        )
    }
    .cast::<UtilitiesThreadSpa>();
    if original.is_null() {
        // SAFETY: standard global provider, lent and static.
        original = unsafe { (api.utilities_thread)() };
    }
    let Some(original) = NonNull::new(original) else {
        return false;
    };
    // SAFETY: public provider interface conforming, stable until the context is destroyed.
    let interface = unsafe { original.as_ref() };
    if interface.value_type.is_null() || interface.version != 0 || interface.returns.functions.is_null()
        // SAFETY: type is the public static C string of the conforming interface.
        || unsafe { CStr::from_ptr(interface.value_type) } != c"Spa:Pointer:Interface:ThreadUtils"
    {
        return false;
    }
    // SAFETY: ThreadUtils v0 keeps this public prefix; no private state is read.
    let methods = unsafe { &*interface.returns.functions.cast::<MethodsThreadSpa>() };
    if methods.version != 0 {
        return false;
    }
    let Some(combine) = methods.combine else {
        return false;
    };
    let union = UnionThread::new_instance(combine, interface.returns.project_data, threadlet);
    // SAFETY: stable wrapper; stop may access join only in this exclusive stretch.
    let stopped = unsafe {
        (api.data_utilities)(data.as_ptr(), union.0.as_ptr().cast::<UtilitiesThreadSpa>());
        (api.data_stop)(data.as_ptr())
    };
    if stopped != 0 {
        // Not even the stop request was credited: do not block trying to join a thread that might
        // still be running. Keep the quarantine.
        return false;
    }
    // SAFETY: the early handle belongs to the single cycle, with no own prior join.
    if !unsafe { union.0.as_ref().finish_work() } {
        return false;
    }
    // SAFETY: the thread has ended and the provider is alive; the wrapper goes first.
    unsafe {
        (api.data_utilities)(data.as_ptr(), original.as_ptr());
        union.release_resource();
    }
    true
}

struct ApiOutput {
    get_loop: unsafe extern "C" fn(*mut c_void) -> *mut LoopPw,
    lock: unsafe extern "C" fn(*mut c_void),
    unlock: unsafe extern "C" fn(*mut c_void),
    props_new: unsafe extern "C" fn(*const c_char, ...) -> *mut c_void,
    props_set: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    props_free: unsafe extern "C" fn(*mut c_void),
    context_create: unsafe extern "C" fn(*mut LoopPw, *mut c_void, usize) -> *mut c_void,
    context_destroy: unsafe extern "C" fn(*mut c_void),
    context_connect: unsafe extern "C" fn(*mut c_void, *mut c_void, usize) -> *mut c_void,
    context_loop: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    context_properties: unsafe extern "C" fn(*mut c_void) -> *const c_void,
    context_object: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    utilities_thread: unsafe extern "C" fn() -> *mut UtilitiesThreadSpa,
    data_thread: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    data_utilities: unsafe extern "C" fn(*mut c_void, *mut UtilitiesThreadSpa),
    data_get_loop: unsafe extern "C" fn(*mut c_void) -> *mut LoopPw,
    data_stop: unsafe extern "C" fn(*mut c_void) -> c_int,
    make: unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void) -> *mut c_void,
    add_events: unsafe extern "C" fn(*mut c_void, *mut HookSpa, *const Events, *mut c_void),
    establish_connection:
        unsafe extern "C" fn(*mut c_void, c_int, u32, u32, *const *const Pod, u32) -> c_int,
    destroy_value: unsafe extern "C" fn(*mut c_void),
    update_properties: unsafe extern "C" fn(*mut c_void, *const Dictionary) -> c_int,
    establish_active: unsafe extern "C" fn(*mut c_void, bool) -> c_int,
    get_time: unsafe extern "C" fn(*mut c_void, *mut TimeOutput, usize) -> c_int,
    get_properties: unsafe extern "C" fn(*mut c_void) -> *const c_void,
    fetch_property: unsafe extern "C" fn(*const c_void, *const c_char) -> *const c_char,
    data_loop: unsafe extern "C" fn(*mut c_void) -> *mut LoopPw,
    dequeue: unsafe extern "C" fn(*mut c_void) -> *mut BufferPw,
    queue: unsafe extern "C" fn(*mut c_void, *mut BufferPw) -> c_int,
    return_result: unsafe extern "C" fn(*mut c_void, *mut BufferPw) -> c_int,
}
#[derive(Clone)]
enum ErrorLoadOutput {
    Version,
    Symbol(Arc<libloading::Error>),
}
// Accept 1.4 and every later 1.x: `PipeWire` keeps the ABI of this library, and each symbol
// is checked when it loads.
fn version_admitted(version: &[u8]) -> bool {
    fn number(part: &[u8]) -> Option<u32> {
        if part.is_empty() || (part.len() > 1 && part[0] == b'0') {
            return None;
        }
        part.iter().try_fold(0_u32, |number, &numeral| {
            if !numeral.is_ascii_digit() {
                return None;
            }
            number
                .checked_mul(10)?
                .checked_add(u32::from(numeral - b'0'))
        })
    }
    let mut parts = version.split(|&byte| byte == b'.');
    let (Some(greater), Some(lesser), Some(fix), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    matches!(
        (number(greater), number(lesser), number(fix)),
        (Some(1), Some(4..), Some(_))
    )
}

// setup_data_loops of 1.4.2/1.6.11: an array present replaces the count; without an array,
// DEFAULT_DATA_LOOPS is 1. Accept only this credited form.
fn configuration_loop_unique(loops: Option<&[u8]>, quantity: Option<&[u8]>) -> bool {
    loops.is_none() && matches!(quantity, None | Some(b"1"))
}

unsafe fn context_loop_unique(api: &ApiOutput, context: NonNull<c_void>) -> bool {
    // SAFETY: private context alive, before starting control and without mutating properties.
    let properties = unsafe { (api.context_properties)(context.as_ptr()) };
    if properties.is_null() {
        return false;
    }
    // SAFETY: properties belong to the live context and the keys are static.
    let loops = unsafe { (api.fetch_property)(properties, c"context.data-loops".as_ptr()) };
    // SAFETY: same properties table, without mutations between both queries.
    let quantity = unsafe { (api.fetch_property)(properties, c"context.num-data-loops".as_ptr()) };
    // SAFETY: the conforming provider returns NUL-terminated strings, valid while its properties do
    // not change; here they are lent only for validation.
    let loops = if loops.is_null() {
        None
    } else {
        // SAFETY: lent property, NUL-terminated and alive during this read.
        Some(unsafe { CStr::from_ptr(loops) }.to_bytes())
    };
    // SAFETY: the same native guarantee of duration and termination for count.
    let quantity = if quantity.is_null() {
        None
    } else {
        // SAFETY: lent property, NUL-terminated and alive during this read.
        Some(unsafe { CStr::from_ptr(quantity) }.to_bytes())
    };
    configuration_loop_unique(loops, quantity)
}

static API_OUTPUT: OnceLock<Result<ApiOutput, ErrorLoadOutput>> = OnceLock::new();
fn api(library: &LibraryPipewire) -> Result<&'static ApiOutput, ErrorStream> {
    let outcome = API_OUTPUT.get_or_init(|| {
        let lib = &library.0.library;
        macro_rules! symbol { ($object_name:literal) => {{
            // SAFETY: name and signature come from the 1.6.11 headers; the library is a singleton.
            unsafe { *lib.get(concat!($object_name, "\0").as_bytes()).map_err(|error| ErrorLoadOutput::Symbol(Arc::new(error)))? }
        }}; }
        let version_fn: unsafe extern "C" fn() -> *const c_char = symbol!("pw_get_library_version");
        // SAFETY: native contract: returns a static string or null.
        let version = unsafe { version_fn() };
        // SAFETY: the provider documents a static NUL-terminated string when not null.
        if version.is_null() || !version_admitted(unsafe { CStr::from_ptr(version) }.to_bytes()) {
            return Err(ErrorLoadOutput::Version);
        }
        let api = ApiOutput {
            get_loop: symbol!("pw_thread_loop_get_loop"),
            lock: symbol!("pw_thread_loop_lock"),
            unlock: symbol!("pw_thread_loop_unlock"),
            props_new: symbol!("pw_properties_new"),
            props_set: symbol!("pw_properties_set"),
            props_free: symbol!("pw_properties_free"),
            context_create: symbol!("pw_context_new"),
            context_destroy: symbol!("pw_context_destroy"),
            context_connect: symbol!("pw_context_connect"),
            context_loop: symbol!("pw_context_get_data_loop"),
            context_properties: symbol!("pw_context_get_properties"),
            context_object: symbol!("pw_context_get_object"),
            utilities_thread: symbol!("pw_thread_utils_get"),
            data_thread: symbol!("pw_data_loop_get_thread"),
            data_utilities: symbol!("pw_data_loop_set_thread_utils"),
            data_get_loop: symbol!("pw_data_loop_get_loop"),
            data_stop: symbol!("pw_data_loop_stop"),
            make: symbol!("pw_stream_new"),
            add_events: symbol!("pw_stream_add_listener"),
            establish_connection: symbol!("pw_stream_connect"),
            destroy_value: symbol!("pw_stream_destroy"),
            update_properties: symbol!("pw_stream_update_properties"),
            establish_active: symbol!("pw_stream_set_active"),
            get_time: symbol!("pw_stream_get_time_n"),
            get_properties: symbol!("pw_stream_get_properties"),
            fetch_property: symbol!("pw_properties_get"),
            data_loop: symbol!("pw_stream_get_data_loop"),
            dequeue: symbol!("pw_stream_dequeue_buffer"),
            queue: symbol!("pw_stream_queue_buffer"),
            return_result: symbol!("pw_stream_return_buffer"),
        };
        Ok(api)
    });
    match outcome {
        Ok(api) => Ok(api),
        Err(ErrorLoadOutput::Version) => Err(ErrorStream::RuntimeIncompatible),
        Err(ErrorLoadOutput::Symbol(error)) => Err(ErrorStream::Symbol(Arc::clone(error))),
    }
}

// The number that `pw_stream_state` gives to a stream in use by the graph.
const STATE_PLAYING: c_int = 3;

#[repr(C)]
struct Context<P> {
    input_entry: unsafe extern "C" fn(*mut c_void),
    failure_bridge: AtomicI32,
    processor: UnsafeCell<P>,
    crash: UnsafeCell<Option<Box<dyn Any + Send>>>,
    close_out: AtomicBool,
    failure: AtomicBool,
    cause: AtomicU64,
    busy: AtomicBool,
    value_format: AtomicBool,
    current_status: AtomicI32,
    starts: AtomicU32,
    processed_items: AtomicU64,
    provided: AtomicU64,
    errors_processor: Option<Arc<AtomicU64>>,
    errors_initial: u64,
    stream: AtomicPtr<c_void>,
    frequency: u32,
    greatest: usize,
    channels: u8,
    api: Option<&'static ApiOutput>,
}
impl<P> Context<P> {
    fn errors_processor(&self) -> u64 {
        self.errors_processor.as_ref().map_or(0, |counter| {
            counter
                .load(Ordering::Relaxed)
                .wrapping_sub(self.errors_initial)
        })
    }

    fn register_entry(&self, cause: FailureOutput) {
        self.cause.fetch_max(cause.source_code(), Ordering::AcqRel);
    }

    fn cause_failure(&self) -> Option<FailureOutput> {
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

    fn state_current(&self) -> StateOutput {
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

unsafe extern "C" fn state_transition<P>(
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
unsafe extern "C" fn change_format<P>(data: *mut c_void, id: u32, pod: *const Pod) {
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

struct Guard<'a>(&'a AtomicBool);
impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

unsafe extern "C" fn execute_processing<P: ProcessAudio>(data: *mut c_void) {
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
fn deliver_buffer(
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

fn register_result_buffer<P>(
    context: &Context<P>,
    valid_state: bool,
    outcome: c_int,
    processed_item: bool,
) {
    // Only a confirmed delivery of executed DSP credits output progress.
    if valid_state && processed_item && outcome >= 0 {
        context.provided.fetch_add(1, Ordering::Release);
    }
    if outcome < 0 {
        // queue may have enqueued before the error: do not touch or return it again.
        let cause = if !valid_state {
            FailureOutput::Return(outcome)
        } else if outcome == -22 {
            FailureOutput::QueueInvalidates(outcome)
        } else {
            FailureOutput::Queue(outcome)
        };
        context.register_entry(cause);
    }
}

unsafe fn populate<P: ProcessAudio>(context: &Context<P>, buffer: *mut BufferPw) -> bool {
    // SAFETY: buffer was lent exclusively until queue/return.
    let b = unsafe { &mut *buffer };
    if b.buffer.is_null() {
        context.register_entry(FailureOutput::Protocol);
        return false;
    }
    // SAFETY: the non-null buffer belongs to the current extraction.
    let spa = unsafe { &mut *b.buffer };
    if spa.n_datas != 1 || spa.datas.is_null() {
        context.register_entry(FailureOutput::Protocol);
        return false;
    }
    // SAFETY: a non-null plane is part of the exclusive buffer.
    let flat = unsafe { &mut *spa.datas };
    if flat.data.is_null()
        || flat.chunk.is_null()
        || !matches!(flat.value_type, 1 | 2)
        || !(flat.data as usize).is_multiple_of(mem::align_of::<f32>())
    {
        context.register_entry(FailureOutput::Protocol);
        return false;
    }
    if flat.flags & 2 == 0 {
        context.register_entry(FailureOutput::BufferNotWritable);
        return false;
    }
    // Bound the writable region before touching the plane or chunk.
    let Some(dimension) = dimension_output(
        flat.maxsize,
        b.requested,
        context.greatest,
        context.channels,
    ) else {
        context.register_entry(FailureOutput::Protocol);
        return false;
    };
    // SAFETY: Initialize the bounded, aligned, exclusive plane before borrowing floats.
    let destination = unsafe {
        flat.data.cast::<f32>().write_bytes(0, dimension.samples);
        std::slice::from_raw_parts_mut(flat.data.cast::<f32>(), dimension.samples)
    };
    if context.value_format.load(Ordering::Acquire) && !context.failure.load(Ordering::Acquire) {
        // Only captures with panic=unwind (tests and development). In release the workspace uses
        // panic=abort: a panic ends the process and does not reach here. SAFETY: the atomic guard
        // excludes any other access to the processor.
        let outcome = catch_unwind(AssertUnwindSafe(|| unsafe {
            (&mut *context.processor.get()).execute_processing(destination);
        }));
        if let Err(payload) = outcome {
            // SAFETY: the guard makes the slot exclusive, also after a failure.
            unsafe {
                *context.crash.get() = Some(payload);
            }
            destination.fill(0.0);
            context.register_entry(FailureOutput::Panic);
            context.failure.store(true, Ordering::Release);
        } else {
            context.processed_items.fetch_add(1, Ordering::Relaxed);
        }
    }
    // SAFETY: non-null chunk lent together with the plane and only used before returning buffer.
    let chunk = unsafe { &mut *flat.chunk };
    chunk.offset = 0;
    chunk.size = dimension.bytes;
    chunk.stride = dimension.stride;
    chunk.flags = 0;
    b.size = dimension.pictures as u64;
    true
}

// Builds properties outside the callback; pipewire takes ownership when creating the stream.
fn create_properties(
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

fn read_time_with(
    read_from: impl FnOnce(&mut TimeOutput) -> c_int,
) -> Result<TimeOutput, ErrorStream> {
    let mut time_elapsed = TimeOutput::default();
    let outcome = read_from(&mut time_elapsed);
    if outcome < 0 {
        Err(ErrorStream::Operation(outcome))
    } else {
        Ok(time_elapsed)
    }
}

// Reserves context and event table before lending their addresses to the provider.
fn prepare_callbacks<P: ProcessAudio>(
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

// Only after quiescence or before connecting: consumes the context in control.
fn recover_processor<P>(context: Context<P>) -> P {
    let Context { processor, .. } = context;
    processor.into_inner()
}

// The pointer published to C is never again represented by a Box until closing.
struct ContextPublished<P>(NonNull<Context<P>>);
impl<P> ContextPublished<P> {
    fn publish_value(context: Box<Context<P>>) -> Self {
        Self(NonNull::from(Box::leak(context)))
    }
    fn retrieve(self) -> Context<P> {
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
// Without explicit recovery it is left alive: C may keep the pointer.

struct Published<T>(NonNull<T>);
impl<T> Published<T> {
    fn new_item(input_value: Box<T>) -> Self {
        Self(NonNull::from(Box::leak(input_value)))
    }
}
impl<T> Published<T> {
    unsafe fn release_resource(self) {
        // SAFETY: caller credits that the stream no longer uses the address.
        unsafe {
            drop(Box::from_raw(self.0.as_ptr()));
        }
    }
}

// If the native context stays alive on unwind, the loop must stay alive too.
struct LoopInConstruction {
    event_loop: mem::ManuallyDrop<LoopThread>,
    exposed: bool,
}
impl LoopInConstruction {
    fn new_item(event_loop: LoopThread) -> Self {
        Self {
            event_loop: mem::ManuallyDrop::new(event_loop),
            exposed: false,
        }
    }
    fn transfer(mut self) -> mem::ManuallyDrop<LoopThread> {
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

struct Resources<P: ProcessAudio> {
    event_loop: mem::ManuallyDrop<LoopThread>,
    api: &'static ApiOutput,
    stream: NonNull<c_void>,
    context: ContextPublished<P>,
    native: NonNull<c_void>,
    data: NonNull<c_void>,
    thread_rt: NonNull<c_void>,
    hook: Published<HookSpa>,
    events: Published<Events>,
}

pub struct StreamOutput<P: ProcessAudio> {
    resources: Option<Resources<P>>,
    quarantine: bool,
    failure_final: Option<FailureOutput>,
    processed_final: u64,
    delivered_final: u64,
}

// Handles of a native stage; explicit close credits join before freeing.
struct ContextNative {
    native: NonNull<c_void>,
    data: NonNull<c_void>,
    thread_rt: NonNull<c_void>,
}

// A single native cycle is acquired before publishing Rust callbacks.
fn create_context_native(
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

impl<P: ProcessAudio> StreamOutput<P> {
    /// Prepares resources outside the callback. Does not wait for the server to link the node.
    /// Accepts `PipeWire` 1.4 and later 1.x versions with their own plugins.
    /// # Errors
    /// Returns library, configuration, connection or native resource errors. Rejects a processor
    /// with a different channel count before creating resources.
    pub fn new_item(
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
        let api = match api(library) {
            Ok(api) => api,
            Err(error) => return Err(error_creation(error, processor)),
        };
        let event_loop = match LoopThread::new_item(library, c"blindtext-salida") {
            Ok(event_loop) => event_loop,
            Err(error) => return Err(error_creation(error.into(), processor)),
        };
        let mut guard_loop = LoopInConstruction::new_item(event_loop);
        let (context, events) = prepare_callbacks(config, processor, api);
        let props = match create_properties(api, config) {
            Ok(props) => props,
            Err(error) => return Err(error_creation(error, recover_processor(*context))),
        };
        let ContextNative {
            native,
            data,
            thread_rt,
        } = match create_context_native(api, &mut guard_loop) {
            Ok(native) => native,
            Err(error) => {
                // SAFETY: props is still owned and was not delivered to the stream.
                unsafe { (api.props_free)(props) };
                return Err(error_creation(error, recover_processor(*context)));
            }
        };
        // SAFETY: context and loop live, there is no other control thread.
        let core = unsafe { (api.context_connect)(native.as_ptr(), ptr::null_mut(), 0) };
        if core.is_null() {
            let error = std::io::Error::last_os_error();
            // SAFETY: no userdata yet, control has not started and the handle was retained.
            let joined = unsafe { stop_and_join(api, native, data, thread_rt) };
            // SAFETY: props is still owned; destroy the context only after a verified join.
            unsafe {
                if joined {
                    (api.context_destroy)(native.as_ptr());
                }
                (api.props_free)(props);
            }
            guard_loop.exposed = !joined;
            return Err(error_creation(
                ErrorStream::Creation(error),
                recover_processor(*context),
            ));
        }
        // SAFETY: core is valid; the call takes ownership of props.
        let stream = unsafe { (api.make)(core, c"blindtext".as_ptr(), props) };
        let Some(stream) = NonNull::new(stream) else {
            let error = std::io::Error::last_os_error();
            // SAFETY: no userdata is registered and no control is started.
            let joined = unsafe { stop_and_join(api, native, data, thread_rt) };
            if joined {
                // SAFETY: RT joined, no stream was created, and the context owns the core.
                unsafe { (api.context_destroy)(native.as_ptr()) };
            }
            guard_loop.exposed = !joined;
            return Err(error_creation(
                ErrorStream::Creation(error),
                recover_processor(*context),
            ));
        };
        let hook = Published::new_item(Box::new(HookSpa {
            link: [ptr::null_mut(); 2],
            funcs: ptr::null(),
            data: ptr::null_mut(),
            removed: ptr::null(),
            priv_: ptr::null_mut(),
        }));
        let events = Published::new_item(events);
        let context = ContextPublished::publish_value(context);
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
        let resources = Resources {
            event_loop: guard_loop.transfer(),
            api,
            stream,
            context,
            native,
            data,
            thread_rt,
            hook,
            events,
        };
        Self::connect_resources(resources, config)
    }

    fn connect_resources(
        mut resources: Resources<P>,
        config: ConfigurationOutput,
    ) -> Result<Self, ErrorCreationOutput<P>> {
        let api = resources.api;
        let stream = resources.stream;
        let native = resources.native;
        let data = resources.data;
        let thread_rt = resources.thread_rt;
        if let Err(error) = resources.event_loop.launch() {
            // SAFETY: control did not start; wrapper and handle verify RT before the rollback.
            if !unsafe { stop_and_join(api, native, data, thread_rt) } {
                return Err(ErrorCreationOutput {
                    error: ErrorStream::Obstacle,
                    processor: None,
                });
            }
            // SAFETY: the stream was never connected or activated, and userdata is still alive.
            unsafe {
                (api.destroy_value)(stream.as_ptr());
                (api.context_destroy)(native.as_ptr());
            }
            // SAFETY: the inactive stream and the context were destroyed.
            unsafe {
                mem::ManuallyDrop::drop(&mut resources.event_loop);
            }
            let Resources {
                context,
                hook,
                events,
                ..
            } = resources;
            // SAFETY: the stream no longer holds a hook or event table.
            unsafe {
                hook.release_resource();
                events.release_resource();
            }
            return Err(error_creation(
                error.into(),
                recover_processor(context.retrieve()),
            ));
        }
        // SAFETY: the loop is started, and only the owner uses its lock.
        unsafe { (api.lock)(resources.event_loop.event_loop.as_ptr()) };
        let value_format = if config.channels == 2 {
            FormatAudio::stereo(config.frequency)
        } else {
            FormatAudio::new_item(config.frequency)
        };
        let pod = value_format.words().as_ptr().cast::<Pod>();
        // It connects inactive and is activated only after verifying the real loop. SAFETY: stream
        // and pod are alive under the lock; the stream starts inactive.
        let mut outcome = unsafe {
            (api.establish_connection)(
                stream.as_ptr(),
                1,
                u32::MAX,
                1 | 2 | 4 | 16,
                &raw const pod,
                1,
            )
        };
        // SAFETY: stream and context remain alive under the control lock.
        let real = unsafe { (api.data_loop)(stream.as_ptr()) };
        // SAFETY: data belongs to the live private context.
        let anticipated = unsafe { (api.data_get_loop)(data.as_ptr()) };
        let identity = !real.is_null() && real == anticipated;
        if outcome >= 0 && identity {
            // SAFETY: only the stream whose loop matches is activated.
            outcome = unsafe { (api.establish_active)(stream.as_ptr(), true) };
        }
        // SAFETY: pairs with the lock acquired on this thread.
        unsafe { (api.unlock)(resources.event_loop.event_loop.as_ptr()) };
        if !identity {
            // Without a verified identity, no reachable resource is destroyed.
            resources.context.close_out.store(true, Ordering::Release);
            resources.event_loop.halt();
            return Err(ErrorCreationOutput {
                error: ErrorStream::Obstacle,
                processor: None,
            });
        }
        if outcome < 0 {
            // Closing can join the same loop even if connect partially failed.
            let mut audio_stream = Self {
                resources: Some(resources),
                quarantine: false,
                failure_final: None,
                processed_final: 0,
                delivered_final: 0,
            };
            let processor = audio_stream.close_and_recover().ok().flatten();
            return Err(ErrorCreationOutput {
                error: if audio_stream.quarantine {
                    ErrorStream::Obstacle
                } else {
                    ErrorStream::Operation(outcome)
                },
                processor,
            });
        }
        Ok(Self {
            resources: Some(resources),
            quarantine: false,
            failure_final: None,
            processed_final: 0,
            delivered_final: 0,
        })
    }

    #[must_use]
    pub fn current_status(&self) -> StateOutput {
        if self.quarantine {
            return StateOutput::Error;
        }
        self.resources
            .as_ref()
            .map_or(StateOutput::ClosedItem, |r| r.context.state_current())
    }

    /// How many times the stream started. The graph starts it again when it moves to
    /// another output, and so does [`Self::set_active`].
    #[must_use]
    pub fn starts(&self) -> u32 {
        self.resources
            .as_ref()
            .map_or(0, |r| r.context.starts.load(Ordering::Acquire))
    }

    /// Updates the processing request without links from the control thread. Does not guarantee
    /// processing without an available driver and does not change `set_active`. Success confirms
    /// only the local properties; it does not confirm propagation to the server nor audio activity
    /// or scheduling. It may allocate and block; do not use it in a callback.
    /// # Errors
    /// Rejects a closed, failed or quarantined stream, keeps negative `PipeWire` errors, and reports
    /// whether the local properties do not reflect the requested values.
    pub fn maintain_awake(&mut self, maintain: bool) -> Result<(), ErrorStream> {
        if self.quarantine {
            return Err(ErrorStream::Obstacle);
        }
        if matches!(
            self.current_status(),
            StateOutput::ClosedItem | StateOutput::Error
        ) {
            return Err(ErrorStream::NoAvailable);
        }
        let r = self.resources.as_ref().ok_or(ErrorStream::NoAvailable)?;
        let mut no_available = false;
        let mut no_applied = false;
        let outcome = with_properties_awake(maintain, |dict| {
            // SAFETY: the control thread owns the stream and the loop is alive.
            unsafe { (r.api.lock)(r.event_loop.event_loop.as_ptr()) };
            // The state may have changed before the lock was obtained.
            let available_item = r.context.cause_failure().is_none()
                && r.context.failure_bridge.load(Ordering::Acquire) == 0
                && matches!(r.context.current_status.load(Ordering::Acquire), 1..=3);
            let outcome = if available_item {
                // SAFETY: stream stays alive under lock; dict and its strings live during the
                // synchronous call. stream.c:1870 and properties.c:480 copy their values.
                let current_status = unsafe { (r.api.update_properties)(r.stream.as_ptr(), dict) };
                if current_status >= 0 {
                    // SAFETY: the stream remains alive under lock; the pointer is borrowed.
                    let properties = unsafe { (r.api.get_properties)(r.stream.as_ptr()) };
                    no_applied = properties.is_null()
                        || !properties_awake_match(maintain, |keycode, anticipated| {
                            // SAFETY: properties is not null and stays alive under the same lock;
                            // the key is a static C string.
                            let input_value =
                                unsafe { (r.api.fetch_property)(properties, keycode.as_ptr()) };
                            // SAFETY: the native provider returns a borrowed C string valid until
                            // the next modification; no modifications are made here.
                            !input_value.is_null()
                                && unsafe { CStr::from_ptr(input_value) } == anticipated
                        });
                }
                current_status
            } else {
                // No attempt is made to recover a stream that failed to obtain the lock.
                no_available = true;
                0
            };
            // SAFETY: pairs with the previous lock even if the update fails.
            unsafe { (r.api.unlock)(r.event_loop.event_loop.as_ptr()) };
            outcome
        });
        if no_available {
            Err(ErrorStream::NoAvailable)
        } else if no_applied {
            Err(ErrorStream::PropertyNoApplied)
        } else {
            outcome
        }
    }

    /// Pause the stream or start it again. Its queues keep their contents. It can
    /// block, so it does not belong in the callback.
    /// # Errors
    /// The stream is closed or failed, or `PipeWire` rejects the change.
    pub fn set_active(&mut self, active: bool) -> Result<(), ErrorStream> {
        if self.quarantine {
            return Err(ErrorStream::Obstacle);
        }
        if matches!(
            self.current_status(),
            StateOutput::ClosedItem | StateOutput::Error
        ) {
            return Err(ErrorStream::NoAvailable);
        }
        let r = self.resources.as_ref().ok_or(ErrorStream::NoAvailable)?;
        // SAFETY: exclusive control and live resources; the provider synchronizes its data loop.
        unsafe { (r.api.lock)(r.event_loop.event_loop.as_ptr()) };
        let available_item = r.context.cause_failure().is_none()
            && r.context.failure_bridge.load(Ordering::Acquire) == 0
            && matches!(r.context.current_status.load(Ordering::Acquire), 1..=3);
        let outcome = if available_item {
            // SAFETY: stream alive under lock, signature from stream.h 1.6.11; no borrowed memory.
            unsafe { (r.api.establish_active)(r.stream.as_ptr(), active) }
        } else {
            0
        };
        // SAFETY: pairs with the lock even if the native operation reports an error.
        unsafe { (r.api.unlock)(r.event_loop.event_loop.as_ptr()) };
        if !available_item {
            return Err(ErrorStream::NoAvailable);
        }
        if outcome < 0 {
            Err(ErrorStream::Operation(outcome))
        } else {
            Ok(())
        }
    }

    /// Obtains a native snapshot from control; it may block and is not for a callback. These are
    /// raw graph values; they do not measure key-to-audio or physical latency.
    /// # Errors
    /// Rejects a closed, failed or quarantined stream; `PipeWire` may reject if it is not playing.
    pub fn time_elapsed(&mut self) -> Result<TimeOutput, ErrorStream> {
        if self.quarantine {
            return Err(ErrorStream::Obstacle);
        }
        if matches!(
            self.current_status(),
            StateOutput::ClosedItem | StateOutput::Error
        ) {
            return Err(ErrorStream::NoAvailable);
        }
        let r = self.resources.as_ref().ok_or(ErrorStream::NoAvailable)?;
        // SAFETY: only control uses this method; the stream and loop remain alive.
        unsafe { (r.api.lock)(r.event_loop.event_loop.as_ptr()) };
        let available_item = r.context.cause_failure().is_none()
            && r.context.failure_bridge.load(Ordering::Acquire) == 0
            && matches!(r.context.current_status.load(Ordering::Acquire), 1..=3);
        let outcome = if available_item {
            read_time_with(|time_elapsed| {
                // SAFETY: stream alive under lock; struct initialized with the size and layout of
                // pw_time in stream.h 1.6.11, valid during the entire synchronous call.
                unsafe {
                    (r.api.get_time)(
                        r.stream.as_ptr(),
                        time_elapsed,
                        mem::size_of::<TimeOutput>(),
                    )
                }
            })
        } else {
            Err(ErrorStream::NoAvailable)
        };
        // SAFETY: pairs with the lock even if the query fails.
        unsafe { (r.api.unlock)(r.event_loop.event_loop.as_ptr()) };
        outcome
    }

    #[must_use]
    pub fn processed_items(&self) -> u64 {
        self.resources.as_ref().map_or(self.processed_final, |r| {
            r.context.processed_items.load(Ordering::Acquire)
        })
    }

    /// Buffers with executed DSP and confirmed queue, even after closing. A negative queue does not
    /// confirm progress even if it transferred the buffer.
    #[must_use]
    pub fn provided(&self) -> u64 {
        self.resources.as_ref().map_or(self.delivered_final, |r| {
            r.context.provided.load(Ordering::Acquire)
        })
    }

    /// Returns the specific cause without accessing the RT thread's processor. Includes DSP
    /// failures since the current transport was created, not those of earlier streams.
    #[must_use]
    pub fn cause_failure(&self) -> Option<FailureOutput> {
        if self.quarantine {
            return Some(FailureOutput::Protocol);
        }
        self.resources
            .as_ref()
            .and_then(|r| r.context.cause_failure())
            .or(self.failure_final)
    }

    /// # Errors
    /// If the barrier is not confirmed, keeps all resources in quarantine. May wait for the native
    /// thread or the processor and does not offer a hard deadline. The same RT cycle captured at
    /// creation must be kept without foreign start/stop; the contextual `ThreadUtils` provider
    /// remains alive until the join finishes.
    pub fn shut(&mut self) -> Result<(), ErrorStream> {
        self.close_and_recover().map(drop)
    }

    /// Closes with the same barrier as `cerrar` and returns the processor once.
    /// # Errors
    /// If the barrier is not confirmed, does not return the processor and keeps quarantine. May
    /// block and does not offer a hard deadline. Does not interpret processor failures.
    pub fn close_and_recover(&mut self) -> Result<Option<P>, ErrorStream> {
        if self.quarantine {
            return Err(ErrorStream::Obstacle);
        }
        let Some(mut r) = self.resources.take() else {
            return Ok(None);
        };
        r.context.close_out.store(true, Ordering::Release);
        // No control lock is held during the joins.
        r.event_loop.halt();
        // SAFETY: stream alive and the control thread has already joined.
        let real = unsafe { (r.api.data_loop)(r.stream.as_ptr()) };
        // SAFETY: data belongs to the still-alive owned context.
        let anticipated = unsafe { (r.api.data_get_loop)(r.data.as_ptr()) };
        if real.is_null() || real != anticipated {
            // The ordinary drop keeps the full native set.
            self.quarantine = true;
            return Err(ErrorStream::Obstacle);
        }
        // SAFETY: data matches the stream's loop and no control lock is held.
        let joined = unsafe { stop_and_join(r.api, r.native, r.data, r.thread_rt) };
        if !joined {
            // The ordinary drop keeps the full native set.
            self.quarantine = true;
            return Err(ErrorStream::Obstacle);
        }
        // SAFETY: both threads joined and userdata lives during destroy.
        unsafe {
            (r.api.destroy_value)(r.stream.as_ptr());
            (r.api.context_destroy)(r.native.as_ptr());
        }
        // After all callbacks, keep the more serious simultaneous errors.
        self.failure_final = r.context.cause_failure();
        self.processed_final = r.context.processed_items.load(Ordering::Acquire);
        self.delivered_final = r.context.provided.load(Ordering::Acquire);
        // SAFETY: stream and context no longer hold the loop, events or userdata.
        unsafe {
            mem::ManuallyDrop::drop(&mut r.event_loop);
        }
        let Resources {
            context,
            hook,
            events,
            ..
        } = r;
        // SAFETY: the stream holds no hook or table.
        unsafe {
            hook.release_resource();
            events.release_resource();
        }
        Ok(Some(recover_processor(context.retrieve())))
    }
}
impl<P: ProcessAudio> Drop for StreamOutput<P> {
    fn drop(&mut self) {
        let _ = self.shut();
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod test_suite {
    use super::*;

    #[test]
    fn single_loop_accepts_canonical_default() {
        assert!(configuration_loop_unique(None, None));
        assert!(configuration_loop_unique(None, Some(b"1")));
    }

    #[test]
    fn unique_loop_rejects_arrays_and_unverified_counts() {
        for array in [b"".as_slice(), b"[]", b"[{}]", b"[{},{}]"] {
            assert!(!configuration_loop_unique(Some(array), None));
            assert!(!configuration_loop_unique(Some(array), Some(b"1")));
        }
        let quantities: &[&[u8]] = &[
            b"",
            b"0",
            b"2",
            b"-1",
            b"01",
            b"+1",
            b" 1",
            b"1 ",
            b"1.0",
            b"999999999999999999999",
        ];
        for quantity in quantities {
            assert!(!configuration_loop_unique(None, Some(quantity)));
        }
    }

    struct ProviderUnion {
        calls: AtomicU64,
        outcome: c_int,
    }
    unsafe extern "C" fn join_test(
        project_data: *mut c_void,
        _thread: *mut c_void,
        _return: *mut *mut c_void,
    ) -> c_int {
        // SAFETY: each test keeps the local provider alive during all calls.
        let provider = unsafe { &*project_data.cast::<ProviderUnion>() };
        provider.calls.fetch_add(1, Ordering::Relaxed);
        provider.outcome
    }
    fn union_test(provider: &ProviderUnion) -> Published<UnionThread> {
        UnionThread::new_instance(
            join_test,
            ptr::from_ref(provider).cast_mut().cast(),
            NonNull::dangling(),
        )
    }
    // Double of the native behavior: uses the installed public interface and discards the
    // provider's return value, as pw_data_loop_stop 1.4/1.6 does.
    unsafe fn stop_test(union: &Published<UnionThread>, attempts_join: bool) -> c_int {
        if attempts_join {
            // SAFETY: stable wrapper still alive; table is our own SPA v0 prefix.
            let interface = unsafe { &union.0.as_ref().interface };
            // SAFETY: functions points to the static METODOS_UNION with this layout.
            let methods = unsafe { &*interface.returns.functions.cast::<MethodsThreadSpa>() };
            // SAFETY: join exists in our table, and the handle is opaque and owned.
            unsafe {
                methods.combine.expect("join instalado")(
                    interface.returns.project_data,
                    union.0.as_ref().threadlet.as_ptr(),
                    ptr::null_mut(),
                );
            }
        }
        0
    }

    #[test]
    fn native_exit_uses_single_fallback_when_stop_skips_join() {
        let provider = ProviderUnion {
            calls: AtomicU64::new(0),
            outcome: 0,
        };
        let union = union_test(&provider);
        // SAFETY: the test objects are alive and there is no real thread to cancel.
        unsafe {
            assert_eq!(stop_test(&union, false), 0);
            assert!(union.0.as_ref().finish_work());
            assert!(union.0.as_ref().finish_work());
            union.release_resource();
        }
        assert_eq!(provider.calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn already_joined_stop_skips_fallback_and_double_join() {
        let provider = ProviderUnion {
            calls: AtomicU64::new(0),
            outcome: 0,
        };
        let union = union_test(&provider);
        // SAFETY: local provider alive; the test stop only queries its own table.
        unsafe {
            assert_eq!(stop_test(&union, true), 0);
            assert!(union.0.as_ref().finish_work());
            let threadlet = union.0.as_ref().threadlet.as_ptr();
            assert_eq!(
                join_registered(union.0.as_ptr().cast(), threadlet, ptr::null_mut()),
                -22
            );
            assert!(!union.0.as_ref().finish_work());
            union.release_resource();
        }
        assert_eq!(provider.calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn ignored_stop_error_is_not_retried_or_counted_as_barrier() {
        let provider = ProviderUnion {
            calls: AtomicU64::new(0),
            outcome: -5,
        };
        let union = union_test(&provider);
        // SAFETY: no C code holds the wrapper; only the provider join is simulated.
        unsafe {
            assert_eq!(stop_test(&union, true), 0);
            assert!(!union.0.as_ref().finish_work());
            assert!(!union.0.as_ref().finish_work());
            union.release_resource();
        }
        assert_eq!(provider.calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn different_thread_union_is_not_delegated_and_remains_invalid() {
        let provider = ProviderUnion {
            calls: AtomicU64::new(0),
            outcome: 0,
        };
        let union = union_test(&provider);
        // SAFETY: the null handle is compared, never dereferenced or joined.
        unsafe {
            assert_eq!(
                join_registered(union.0.as_ptr().cast(), ptr::null_mut(), ptr::null_mut()),
                -22
            );
            assert!(!union.0.as_ref().finish_work());
            union.release_resource();
        }
        assert_eq!(provider.calls.load(Ordering::Relaxed), 0);
    }
    #[test]
    fn versions_from_1_4_are_accepted() {
        for version in [
            b"1.4.0".as_slice(),
            b"1.4.2",
            b"1.4.99",
            b"1.5.84",
            b"1.6.0",
            b"1.6.11",
            b"1.6.12",
            b"1.6.4294967295",
            b"1.8.0",
            b"1.10.2",
        ] {
            assert!(version_admitted(version));
        }
        for version in [
            b"1.3.0".as_slice(),
            b"1.6.11-custom",
            b"1.6",
            b"1.6.1.0",
            b"1.6.01",
            b"1.6.4294967296",
            b"0.3.0",
            b"2.0.0",
            b"",
        ] {
            assert!(!version_admitted(version));
        }
    }
    #[test]
    fn published_memory_survives_unwind_until_explicit_release() {
        use std::sync::atomic::AtomicUsize;
        struct Tally<'a>(&'a AtomicUsize);
        impl Drop for Tally<'_> {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let released_items = AtomicUsize::new(0);
        let published = Published::new_item(Box::new(Tally(&released_items)));
        let pointer = published.0;
        let outcome = std::panic::catch_unwind(|| {
            let property = published;
            std::hint::black_box(&property);
            panic!("simular error de control");
        });
        assert!(outcome.is_err());
        assert_eq!(released_items.load(Ordering::SeqCst), 0);
        // SAFETY: the test is the exclusive owner and did not publish the pointer to C.
        unsafe {
            drop(Box::from_raw(pointer.as_ptr()));
        }
        assert_eq!(released_items.load(Ordering::SeqCst), 1);
    }
    #[test]
    fn wake_rejects_closed_and_quarantined_without_native_calls() {
        let mut audio_stream: StreamOutput<Tone> = StreamOutput {
            resources: None,
            quarantine: false,
            failure_final: None,
            processed_final: 0,
            delivered_final: 0,
        };
        assert!(matches!(
            audio_stream.maintain_awake(true),
            Err(ErrorStream::NoAvailable)
        ));
        assert!(matches!(
            audio_stream.set_active(true),
            Err(ErrorStream::NoAvailable)
        ));
        audio_stream.quarantine = true;
        assert!(matches!(
            audio_stream.maintain_awake(false),
            Err(ErrorStream::Obstacle)
        ));
    }
    #[test]
    fn time_layout_and_native_result() {
        assert_eq!(mem::size_of::<TimeOutput>(), 64);
        let time_elapsed = read_time_with(|t| {
            t.now = -1;
            t.rate_num = 1;
            t.rate_denom = 48_000;
            t.ticks = 42;
            0
        })
        .expect("tiempo");
        assert_eq!(
            (
                time_elapsed.now,
                time_elapsed.rate_num,
                time_elapsed.rate_denom,
                time_elapsed.ticks
            ),
            (-1, 1, 48_000, 42)
        );
        assert!(matches!(
            read_time_with(|_| -5),
            Err(ErrorStream::Operation(-5))
        ));
    }
    #[test]
    fn timing_rejects_shutdown_and_quarantine() {
        let mut audio_stream: StreamOutput<Tone> = StreamOutput {
            resources: None,
            quarantine: false,
            failure_final: None,
            processed_final: 0,
            delivered_final: 0,
        };
        assert!(matches!(
            audio_stream.time_elapsed(),
            Err(ErrorStream::NoAvailable)
        ));
        audio_stream.quarantine = true;
        assert!(matches!(
            audio_stream.time_elapsed(),
            Err(ErrorStream::Obstacle)
        ));
    }
    #[test]
    fn rejects_out_of_range_configuration() {
        assert_eq!(
            ConfigurationOutput::new_instance(48000, 128, 8192)
                .expect("mono")
                .channels(),
            1
        );
        assert_eq!(
            ConfigurationOutput::stereo(48000, 128, 8192)
                .expect("estéreo")
                .channels(),
            2
        );
        assert!(ConfigurationOutput::stereo(0, 128, 8192).is_err());
        assert!(ConfigurationOutput::stereo(48000, 0, 8192).is_err());
        assert!(ConfigurationOutput::stereo(48000, 128, 8193).is_err());
        assert!(ConfigurationOutput::new_instance(0, 128, 8192).is_err());
        assert!(ConfigurationOutput::new_instance(48000, 0, 8192).is_err());
        assert!(ConfigurationOutput::new_instance(48000, 128, 8193).is_err());
    }
    #[test]
    fn wake_output_is_optional_and_preserves_dimensions() {
        for (channels, config) in [
            (
                1,
                ConfigurationOutput::new_instance(48_000, 128, 4096).expect("mono"),
            ),
            (
                2,
                ConfigurationOutput::stereo(48_000, 128, 4096).expect("estéreo"),
            ),
        ] {
            assert!(!config.maintains_awake());
            let awake = config.with_maintain_awake(true);
            assert!(awake.maintains_awake());
            assert_eq!(awake.channels(), channels);
            assert_eq!(awake.frequency, 48_000);
            assert_eq!(awake.latency_frames, 128);
            assert_eq!(awake.maximum_frames, 4096);
            assert!(!awake.with_maintain_awake(false).maintains_awake());
        }
    }

    #[test]
    fn prevalidation_returns_same_processor_without_destroying_it() {
        use std::sync::atomic::AtomicUsize;
        struct Proprietor(Arc<AtomicUsize>);
        impl ProcessAudio for Proprietor {
            fn execute_processing(&mut self, _: &mut [f32]) {}
        }
        impl Drop for Proprietor {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        let destructions = Arc::new(AtomicUsize::new(0));
        let config = ConfigurationOutput::stereo(48_000, 128, 4096).expect("estereo");
        let failure = validate_processor(config, Proprietor(Arc::clone(&destructions)))
            .err()
            .expect("canales incompatibles");
        assert!(matches!(failure.error, ErrorStream::Configuration));
        assert_eq!(destructions.load(Ordering::Relaxed), 0);
        let asset_owner = failure.processor.expect("procesador conservado");
        assert!(Arc::ptr_eq(&asset_owner.0, &destructions));
        drop(asset_owner);
        assert_eq!(destructions.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn recovering_context_transfers_ownership_once() {
        use std::sync::atomic::AtomicUsize;
        struct Proprietor(Arc<AtomicUsize>);
        impl Drop for Proprietor {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        impl ProcessAudio for Proprietor {
            fn execute_processing(&mut self, _: &mut [f32]) {}
        }
        let destructions = Arc::new(AtomicUsize::new(0));
        let ctx = Box::new(context(Proprietor(Arc::clone(&destructions)), 16));
        let asset_owner = recover_processor(*ctx);
        assert!(Arc::ptr_eq(&asset_owner.0, &destructions));
        assert_eq!(destructions.load(Ordering::Relaxed), 0);
        drop(asset_owner);
        assert_eq!(destructions.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn closed_or_quarantined_recovery_returns_no_processor() {
        let mut audio_stream: StreamOutput<Tone> = StreamOutput {
            resources: None,
            quarantine: false,
            failure_final: None,
            processed_final: 0,
            delivered_final: 0,
        };
        assert!(matches!(audio_stream.close_and_recover(), Ok(None)));
        assert!(matches!(audio_stream.close_and_recover(), Ok(None)));
        audio_stream.quarantine = true;
        assert!(matches!(
            audio_stream.close_and_recover(),
            Err(ErrorStream::Obstacle)
        ));
        assert!(matches!(audio_stream.shut(), Err(ErrorStream::Obstacle)));
    }

    struct CapacityTest {
        greatest: usize,
    }
    impl ProcessAudio for CapacityTest {
        fn maximum_frames(&self) -> usize {
            self.greatest
        }
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            output_result.fill(0.0);
        }
    }
    #[test]
    fn only_dsp_confirmed_queue_counts_as_progress() {
        let ctx = context(Tone, 2);
        register_result_buffer(&ctx, true, -32, true);
        assert_eq!(ctx.provided.load(Ordering::Acquire), 0);
        register_result_buffer(&ctx, false, 0, true);
        register_result_buffer(&ctx, true, 0, false);
        assert_eq!(ctx.provided.load(Ordering::Acquire), 0);
        register_result_buffer(&ctx, true, 0, true);
        assert_eq!(ctx.provided.load(Ordering::Acquire), 1);
    }

    #[test]
    fn dsp_capacity_is_checked_before_api_and_preserves_processor() {
        let config =
            ConfigurationOutput::new_instance(48_000, 128, 4).expect("configuración válida");
        let Err(failure) = validate_processor(config, CapacityTest { greatest: 3 }) else {
            panic!("no se rechazó capacidad insuficiente");
        };
        assert!(matches!(failure.error, ErrorStream::Configuration));
        assert_eq!(
            failure.processor.expect("procesador conservado").greatest,
            3
        );
        assert!(validate_processor(config, CapacityTest { greatest: 4 }).is_ok());
        assert!(validate_processor(config, CapacityTest { greatest: 8 }).is_ok());
    }

    struct WithErrors(Arc<AtomicU64>);
    impl ProcessAudio for WithErrors {
        fn counter_errors_callback(&self) -> Option<Arc<AtomicU64>> {
            Some(Arc::clone(&self.0))
        }
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            output_result.fill(0.0);
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    #[test]
    fn separate_diagnostic_observes_callback_and_resets_baseline_per_stream() {
        let counter = Arc::new(AtomicU64::new(7));
        let ctx = context(WithErrors(Arc::clone(&counter)), 2);
        assert_eq!(ctx.errors_processor(), 0);
        assert_eq!(ctx.state_current(), StateOutput::Playing);
        let mut output_result = [9.0_f32; 2];
        let mut c = chunk();
        let mut d = project_data(&mut output_result, &mut c);
        assert!(execute(&ctx, &mut d, 2, 1).0);
        assert_eq!(ctx.errors_processor(), 1);
        assert_eq!(ctx.state_current(), StateOutput::Error);
        drop(ctx);
        let new_item = context(WithErrors(Arc::clone(&counter)), 2);
        assert_eq!(new_item.errors_processor(), 0);
        assert_eq!(new_item.state_current(), StateOutput::Playing);
    }

    #[test]
    fn callback_delta_preserves_error_across_counter_wrap() {
        let counter = Arc::new(AtomicU64::new(u64::MAX));
        let ctx = context(WithErrors(Arc::clone(&counter)), 2);
        counter.fetch_add(1, Ordering::Relaxed);
        assert_eq!(ctx.errors_processor(), 1);
        assert_eq!(ctx.state_current(), StateOutput::Error);
    }

    struct Tone;
    impl ProcessAudio for Tone {
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            output_result.fill(0.75);
        }
    }
    // Only the change to playing counts as a start.
    #[test]
    fn counts_each_start_of_the_stream() {
        let ctx = context(Tone, 2);
        for state in [1, 2, STATE_PLAYING, 2, STATE_PLAYING, -1] {
            // SAFETY: the context lives during the call, and the error is not read.
            unsafe {
                state_transition::<Tone>((&raw const ctx).cast_mut().cast(), 0, state, ptr::null());
            }
        }
        assert_eq!(ctx.starts.load(Ordering::Acquire), 2);
    }

    #[test]
    fn format_callback_publishes_distinct_and_invalidates_structure() {
        let ctx = context(Tone, 2);
        let value_format = FormatAudio::new_item(44_100);
        let pod = value_format.words().as_ptr().cast::<Pod>();
        // SAFETY: ctx and the full pod live during the synchronous callback.
        unsafe {
            change_format::<Tone>((&raw const ctx).cast_mut().cast(), 4, pod);
        }
        assert_eq!(ctx.cause_failure(), Some(FailureOutput::FormatDifferent));
        let ctx = context(Tone, 2);
        let words = [0_u32, 15, 0, 0];
        // SAFETY: the readable pod header indicates a body of size zero and the fixture lives.
        unsafe {
            change_format::<Tone>((&raw const ctx).cast_mut().cast(), 4, words.as_ptr().cast());
        }
        assert_eq!(ctx.cause_failure(), Some(FailureOutput::Protocol));
    }

    #[test]
    fn buffer_is_delivered_once_even_on_error() {
        use std::cell::Cell;
        let pending_queue = Cell::new(0);
        let return_code = Cell::new(0);
        let outcome = deliver_buffer(
            true,
            || {
                pending_queue.set(pending_queue.get() + 1);
                -32
            },
            || {
                return_code.set(return_code.get() + 1);
                0
            },
        );
        assert_eq!(outcome, -32);
        assert_eq!((pending_queue.get(), return_code.get()), (1, 0));
        let ctx = context(Tone, 2);
        register_result_buffer(&ctx, true, outcome, true);
        assert_eq!(ctx.cause_failure(), Some(FailureOutput::Queue(-32)));
        let outcome = deliver_buffer(
            false,
            || {
                pending_queue.set(pending_queue.get() + 1);
                0
            },
            || {
                return_code.set(return_code.get() + 1);
                -5
            },
        );
        register_result_buffer(&ctx, false, outcome, true);
        assert_eq!((pending_queue.get(), return_code.get()), (1, 1));
        assert_eq!(ctx.cause_failure(), Some(FailureOutput::Return(-5)));
    }

    #[test]
    fn invalid_queue_is_terminal_and_keeps_most_severe_cause() {
        let ctx = context(Tone, 2);
        register_result_buffer(&ctx, true, -22, true);
        assert_eq!(
            ctx.cause_failure(),
            Some(FailureOutput::QueueInvalidates(-22))
        );
        register_result_buffer(&ctx, true, -32, true);
        assert_eq!(
            ctx.cause_failure(),
            Some(FailureOutput::QueueInvalidates(-22))
        );
        assert!(!FailureOutput::Queue(-22).recoverable());
    }

    #[test]
    fn write_disabled_buffer_is_remote_and_memory_is_untouched() {
        let ctx = context(Tone, 2);
        let mut memory = [0.25_f32; 2];
        let mut chunk = chunk();
        let mut flat = project_data(&mut memory, &mut chunk);
        flat.flags &= !2;
        assert!(!execute(&ctx, &mut flat, 2, 1).0);
        assert_eq!(memory, [0.25; 2]);
        assert_eq!(ctx.cause_failure(), Some(FailureOutput::BufferNotWritable));
        assert!(ctx.cause_failure().is_some_and(FailureOutput::recoverable));
    }

    #[test]
    fn processor_and_bridge_errors_take_precedence_over_remote_error() {
        let counter = Arc::new(AtomicU64::new(0));
        let ctx = context(WithErrors(Arc::clone(&counter)), 2);
        ctx.register_entry(FailureOutput::FormatDifferent);
        ctx.failure_bridge.store(1, Ordering::Release);
        assert_eq!(ctx.cause_failure(), Some(FailureOutput::Bridge));
        counter.fetch_add(1, Ordering::Relaxed);
        assert_eq!(
            ctx.cause_failure(),
            Some(FailureOutput::Processor { faults: 1 })
        );
    }

    fn context<P: ProcessAudio>(processor: P, greatest: usize) -> Context<P> {
        let errors_processor = processor.counter_errors_callback();
        let errors_initial = errors_processor
            .as_ref()
            .map_or(0, |counter| counter.load(Ordering::Relaxed));
        Context {
            input_entry: execute_processing::<P>,
            failure_bridge: AtomicI32::new(0),
            processor: UnsafeCell::new(processor),
            crash: UnsafeCell::new(None),
            close_out: AtomicBool::new(false),
            failure: AtomicBool::new(false),
            cause: AtomicU64::new(0),
            busy: AtomicBool::new(true),
            value_format: AtomicBool::new(true),
            current_status: AtomicI32::new(STATE_PLAYING),
            starts: AtomicU32::new(0),
            processed_items: AtomicU64::new(0),
            provided: AtomicU64::new(0),
            errors_processor,
            errors_initial,
            stream: AtomicPtr::new(ptr::null_mut()),
            frequency: 48_000,
            greatest,
            channels: 1,
            api: None,
        }
    }
    fn execute<P: ProcessAudio>(
        ctx: &Context<P>,
        project_data: &mut Dataset,
        requested: u64,
        planes: u32,
    ) -> (bool, u64) {
        let mut spa = BufferSpa {
            n_goals: 0,
            n_datas: planes,
            goals: ptr::null_mut(),
            datas: project_data,
        };
        let mut buffer = BufferPw {
            buffer: &raw mut spa,
            user_data: ptr::null_mut(),
            size: 0,
            requested,
            time: 0,
        };
        // SAFETY: fixture owns buffer, plane, chunk and memory during the whole call; busy is set
        // as if the trampoline had acquired its guard.
        let outcome = unsafe { populate(ctx, &raw mut buffer) };
        (outcome, buffer.size)
    }
    fn chunk() -> Chunk {
        Chunk {
            offset: 77,
            size: 99,
            stride: 0,
            flags: 1,
        }
    }
    fn project_data(memory: &mut [f32], chunk: &mut Chunk) -> Dataset {
        Dataset {
            value_type: 1,
            flags: 2,
            fd: -1,
            mapoffset: 0,
            maxsize: u32::try_from(memory.len() * 4).expect("fixture menor que u32"),
            data: memory.as_mut_ptr().cast(),
            chunk,
        }
    }
    // Until negotiation completes, only the requested frames become silence.
    #[test]
    fn initializes_pending_output() {
        let ctx = context(Tone, 3);
        ctx.value_format.store(false, Ordering::Release);
        let mut memory = [9.0_f32; 4];
        let mut c = chunk();
        let mut d = project_data(&mut memory, &mut c);
        assert_eq!(execute(&ctx, &mut d, 2, 1), (true, 2));
        assert_eq!(memory, [0.0, 0.0, 9.0, 9.0]);
        assert_eq!(ctx.processed_items.load(Ordering::Acquire), 0);
    }

    #[test]
    fn mono_buffer_respects_requested_capacity_and_budget() {
        let ctx = context(Tone, 3);
        let mut memory = [9.0_f32; 5];
        let mut c = chunk();
        let mut d = project_data(&mut memory, &mut c);
        assert_eq!(execute(&ctx, &mut d, 2, 1), (true, 2));
        assert_eq!(memory, [0.75, 0.75, 9.0, 9.0, 9.0]);
        assert_eq!((c.offset, c.size, c.stride, c.flags), (0, 8, 4, 0));
        assert_eq!(execute(&ctx, &mut d, 0, 1), (true, 3));
        assert_eq!(execute(&ctx, &mut d, u64::MAX, 1), (true, 3));
        assert_eq!(ctx.processed_items.load(Ordering::Acquire), 3);
    }
    struct Alternated;
    impl ProcessAudio for Alternated {
        fn channels(&self) -> u8 {
            2
        }
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            for frame_state in output_result.as_chunks_mut::<2>().0 {
                frame_state[0] = 0.25;
                frame_state[1] = -0.5;
            }
        }
    }
    #[test]
    fn rejects_processor_with_mismatched_dimensions() {
        let mono = ConfigurationOutput::new_instance(48_000, 128, 128).expect("mono");
        let stereo = ConfigurationOutput::stereo(48_000, 128, 128).expect("estéreo");
        assert!(check_processor(mono, &Tone).is_ok());
        assert!(check_processor(stereo, &Alternated).is_ok());
        assert!(matches!(
            check_processor(stereo, &Tone),
            Err(ErrorStream::Configuration)
        ));
        assert!(matches!(
            check_processor(mono, &Alternated),
            Err(ErrorStream::Configuration)
        ));
    }
    #[test]
    fn interleaved_stereo_buffer_preserves_frames_and_canaries() {
        let mut ctx = context(Alternated, 3);
        ctx.channels = 2;
        let mut memory = [9.0_f32; 9];
        let mut c = chunk();
        let mut d = project_data(&mut memory[1..8], &mut c);
        assert_eq!(execute(&ctx, &mut d, 2, 1), (true, 2));
        assert_eq!(memory, [9.0, 0.25, -0.5, 0.25, -0.5, 9.0, 9.0, 9.0, 9.0]);
        assert_eq!((c.offset, c.size, c.stride, c.flags), (0, 16, 8, 0));
        assert_eq!(execute(&ctx, &mut d, 0, 1), (true, 3));
        assert_eq!(memory, [9.0, 0.25, -0.5, 0.25, -0.5, 0.25, -0.5, 9.0, 9.0]);
        assert_eq!((c.size, c.stride), (24, 8));
        d.maxsize = 7;
        let previous = memory;
        let chunk_previous = (c.offset, c.size, c.stride, c.flags);
        let processed_items = ctx.processed_items.load(Ordering::Acquire);
        assert!(!execute(&ctx, &mut d, 1, 1).0);
        assert_eq!(memory, previous);
        assert_eq!((c.offset, c.size, c.stride, c.flags), chunk_previous);
        assert_eq!(ctx.processed_items.load(Ordering::Acquire), processed_items);
    }
    #[test]
    fn caps_at_8192_even_when_buffer_is_larger() {
        let ctx = context(Tone, 8192);
        let mut memory = vec![9.0_f32; 9000];
        let mut c = chunk();
        let mut d = project_data(&mut memory, &mut c);
        assert_eq!(execute(&ctx, &mut d, 9000, 1), (true, 8192));
        assert!(
            memory[..8192]
                .iter()
                .all(|demonstration| demonstration.to_bits() == 0.75_f32.to_bits())
        );
        assert!(
            memory[8192..]
                .iter()
                .all(|demonstration| demonstration.to_bits() == 9.0_f32.to_bits())
        );
        assert_eq!(c.size, 8192 * 4);
    }
    #[test]
    fn rejects_buffer_without_spa() {
        let ctx = context(Tone, 8);
        let mut b = BufferPw {
            buffer: ptr::null_mut(),
            user_data: ptr::null_mut(),
            size: 0,
            requested: 0,
            time: 0,
        };
        // SAFETY: buffer is initialized and the test holds the exclusive guard.
        assert!(!unsafe { populate(&ctx, &raw mut b) });
    }
    #[test]
    fn invalid_buffer_does_not_touch_samples_or_call_processor() {
        let ctx = context(Tone, 8192);
        let mut memory = [9.0_f32; 4];
        let mut c = chunk();
        let mut d = project_data(&mut memory, &mut c);
        assert!(!execute(&ctx, &mut d, 0, 2).0);
        d.flags = 0;
        assert!(!execute(&ctx, &mut d, 0, 1).0);
        d.flags = 2;
        d.data = ptr::null_mut();
        assert!(!execute(&ctx, &mut d, 0, 1).0);
        d.data = memory.as_mut_ptr().cast::<u8>().wrapping_add(1).cast();
        assert!(!execute(&ctx, &mut d, 0, 1).0);
        d.data = memory.as_mut_ptr().cast();
        d.chunk = ptr::null_mut();
        assert!(!execute(&ctx, &mut d, 0, 1).0);
        d.chunk = &raw mut c;
        d.maxsize = 0;
        assert!(!execute(&ctx, &mut d, 0, 1).0);
        assert_eq!(memory, [9.0; 4]);
        assert_eq!(ctx.processed_items.load(Ordering::Acquire), 0);
    }
    struct Payload(std::sync::Arc<AtomicBool>);
    impl Drop for Payload {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    struct Fails(std::sync::Arc<AtomicBool>);
    impl ProcessAudio for Fails {
        fn execute_processing(&mut self, _: &mut [f32]) {
            std::panic::panic_any(Payload(self.0.clone()));
        }
    }
    #[test]
    fn panic_is_deferred_until_control_context_is_destroyed() {
        let erased = Arc::new(AtomicBool::new(false));
        let ctx = context(Fails(Arc::clone(&erased)), 16);
        let mut memory = [4.0_f32; 2];
        let mut c = chunk();
        let mut d = project_data(&mut memory, &mut c);
        assert!(execute(&ctx, &mut d, 0, 1).0);
        assert_eq!(memory, [0.0; 2]);
        assert!(ctx.failure.load(Ordering::Acquire));
        assert!(!erased.load(Ordering::Acquire));
        assert!(execute(&ctx, &mut d, 0, 1).0);
        drop(ctx);
        assert!(erased.load(Ordering::Acquire));
    }
    #[test]
    fn reentry_leaves_state_untouched_and_quarantine_is_not_shutdown() {
        let ctx = context(Tone, 16);
        // SAFETY: the guard is already busy; the trampoline exits before accessing C.
        unsafe { execute_processing::<Tone>((&raw const ctx).cast_mut().cast()) };
        assert!(ctx.busy.load(Ordering::Acquire));
        assert_eq!(ctx.processed_items.load(Ordering::Acquire), 0);
        let mut audio_stream: StreamOutput<Tone> = StreamOutput {
            resources: None,
            quarantine: true,
            failure_final: None,
            processed_final: 0,
            delivered_final: 0,
        };
        assert_eq!(audio_stream.current_status(), StateOutput::Error);
        assert!(matches!(audio_stream.shut(), Err(ErrorStream::Obstacle)));
        assert!(matches!(audio_stream.shut(), Err(ErrorStream::Obstacle)));
    }
}
