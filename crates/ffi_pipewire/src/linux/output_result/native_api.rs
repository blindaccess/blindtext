//! The functions of the library, loaded once, and the versions that are accepted.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::NonNull;
use std::sync::{Arc, OnceLock};

use super::abi::{BufferPw, Events, HookSpa, LoopPw, Pod};
use super::thread_join::UtilitiesThreadSpa;
use super::types::{ErrorStream, TimeOutput};
use crate::linux::LibraryPipewire;
use crate::linux::dictionary::Dictionary;
use libloading::Library;

pub(super) struct ApiOutput {
    pub(super) get_loop: unsafe extern "C" fn(*mut c_void) -> *mut LoopPw,
    pub(super) lock: unsafe extern "C" fn(*mut c_void),
    pub(super) unlock: unsafe extern "C" fn(*mut c_void),
    pub(super) props_new: unsafe extern "C" fn(*const c_char, ...) -> *mut c_void,
    pub(super) props_set: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    pub(super) props_free: unsafe extern "C" fn(*mut c_void),
    pub(super) context_create: unsafe extern "C" fn(*mut LoopPw, *mut c_void, usize) -> *mut c_void,
    pub(super) context_destroy: unsafe extern "C" fn(*mut c_void),
    pub(super) context_connect:
        unsafe extern "C" fn(*mut c_void, *mut c_void, usize) -> *mut c_void,
    pub(super) context_loop: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub(super) context_properties: unsafe extern "C" fn(*mut c_void) -> *const c_void,
    pub(super) context_object: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    pub(super) utilities_thread: unsafe extern "C" fn() -> *mut UtilitiesThreadSpa,
    pub(super) data_thread: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub(super) data_utilities: unsafe extern "C" fn(*mut c_void, *mut UtilitiesThreadSpa),
    pub(super) data_get_loop: unsafe extern "C" fn(*mut c_void) -> *mut LoopPw,
    pub(super) data_stop: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub(super) make: unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void) -> *mut c_void,
    pub(super) add_events:
        unsafe extern "C" fn(*mut c_void, *mut HookSpa, *const Events, *mut c_void),
    pub(super) establish_connection:
        unsafe extern "C" fn(*mut c_void, c_int, u32, u32, *const *const Pod, u32) -> c_int,
    pub(super) destroy_value: unsafe extern "C" fn(*mut c_void),
    pub(super) update_properties: unsafe extern "C" fn(*mut c_void, *const Dictionary) -> c_int,
    pub(super) establish_active: unsafe extern "C" fn(*mut c_void, bool) -> c_int,
    pub(super) get_time: unsafe extern "C" fn(*mut c_void, *mut TimeOutput, usize) -> c_int,
    pub(super) get_properties: unsafe extern "C" fn(*mut c_void) -> *const c_void,
    pub(super) fetch_property: unsafe extern "C" fn(*const c_void, *const c_char) -> *const c_char,
    pub(super) data_loop: unsafe extern "C" fn(*mut c_void) -> *mut LoopPw,
    pub(super) dequeue: unsafe extern "C" fn(*mut c_void) -> *mut BufferPw,
    pub(super) queue: unsafe extern "C" fn(*mut c_void, *mut BufferPw) -> c_int,
    pub(super) return_result: unsafe extern "C" fn(*mut c_void, *mut BufferPw) -> c_int,
}
#[derive(Clone)]
pub(super) enum ErrorLoadOutput {
    Version,
    Symbol(Arc<libloading::Error>),
}
// Accept 1.4 and every later 1.x: `PipeWire` keeps the ABI of this library, and each symbol
// is checked when it loads.
pub(super) fn version_admitted(version: &[u8]) -> bool {
    pub(super) fn number(part: &[u8]) -> Option<u32> {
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
pub(super) fn configuration_loop_unique(loops: Option<&[u8]>, quantity: Option<&[u8]>) -> bool {
    loops.is_none() && matches!(quantity, None | Some(b"1"))
}

pub(super) unsafe fn context_loop_unique(api: &ApiOutput, context: NonNull<c_void>) -> bool {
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

pub(super) static API_OUTPUT: OnceLock<Result<ApiOutput, ErrorLoadOutput>> = OnceLock::new();
/// Takes a symbol of the library with the signature that its use fixes.
macro_rules! symbol {
    ($library:expr, $object_name:literal) => {
        // SAFETY: name and signature come from the 1.6.11 headers; the library is a singleton.
        unsafe {
            *$library
                .get(concat!($object_name, "\0").as_bytes())
                .map_err(|error| ErrorLoadOutput::Symbol(Arc::new(error)))?
        }
    };
}

pub(super) fn api(library: LibraryPipewire) -> Result<&'static ApiOutput, ErrorStream> {
    let outcome = API_OUTPUT.get_or_init(|| {
        check_version(&library.0.library)?;
        load_symbols(&library.0.library)
    });
    match outcome {
        Ok(api) => Ok(api),
        Err(ErrorLoadOutput::Version) => Err(ErrorStream::RuntimeIncompatible),
        Err(ErrorLoadOutput::Symbol(error)) => Err(ErrorStream::Symbol(Arc::clone(error))),
    }
}

pub(super) fn check_version(lib: &Library) -> Result<(), ErrorLoadOutput> {
    let version_fn: unsafe extern "C" fn() -> *const c_char =
        symbol!(lib, "pw_get_library_version");
    // SAFETY: native contract: returns a static string or null.
    let version = unsafe { version_fn() };
    // SAFETY: the provider documents a static NUL-terminated string when not null.
    if version.is_null() || !version_admitted(unsafe { CStr::from_ptr(version) }.to_bytes()) {
        return Err(ErrorLoadOutput::Version);
    }
    Ok(())
}

pub(super) fn load_symbols(lib: &Library) -> Result<ApiOutput, ErrorLoadOutput> {
    Ok(ApiOutput {
        get_loop: symbol!(lib, "pw_thread_loop_get_loop"),
        lock: symbol!(lib, "pw_thread_loop_lock"),
        unlock: symbol!(lib, "pw_thread_loop_unlock"),
        props_new: symbol!(lib, "pw_properties_new"),
        props_set: symbol!(lib, "pw_properties_set"),
        props_free: symbol!(lib, "pw_properties_free"),
        context_create: symbol!(lib, "pw_context_new"),
        context_destroy: symbol!(lib, "pw_context_destroy"),
        context_connect: symbol!(lib, "pw_context_connect"),
        context_loop: symbol!(lib, "pw_context_get_data_loop"),
        context_properties: symbol!(lib, "pw_context_get_properties"),
        context_object: symbol!(lib, "pw_context_get_object"),
        utilities_thread: symbol!(lib, "pw_thread_utils_get"),
        data_thread: symbol!(lib, "pw_data_loop_get_thread"),
        data_utilities: symbol!(lib, "pw_data_loop_set_thread_utils"),
        data_get_loop: symbol!(lib, "pw_data_loop_get_loop"),
        data_stop: symbol!(lib, "pw_data_loop_stop"),
        make: symbol!(lib, "pw_stream_new"),
        add_events: symbol!(lib, "pw_stream_add_listener"),
        establish_connection: symbol!(lib, "pw_stream_connect"),
        destroy_value: symbol!(lib, "pw_stream_destroy"),
        update_properties: symbol!(lib, "pw_stream_update_properties"),
        establish_active: symbol!(lib, "pw_stream_set_active"),
        get_time: symbol!(lib, "pw_stream_get_time_n"),
        get_properties: symbol!(lib, "pw_stream_get_properties"),
        fetch_property: symbol!(lib, "pw_properties_get"),
        data_loop: symbol!(lib, "pw_stream_get_data_loop"),
        dequeue: symbol!(lib, "pw_stream_dequeue_buffer"),
        queue: symbol!(lib, "pw_stream_queue_buffer"),
        return_result: symbol!(lib, "pw_stream_return_buffer"),
    })
}
