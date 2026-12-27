//! Independent witness of the Rust query API: calls the C symbol directly.
use std::ffi::c_int;

pub(super) fn parameters_current() -> [c_int; 3] {
    // SAFETY: isolated test, same soname and ABI 1.52.0; dlopen keeps the engine alive.
    let library = unsafe { libloading::Library::new("libespeak-ng.so.1") }.unwrap();
    // SAFETY: exact signature of speak_lib.h; the symbol does not survive the library.
    let query_state = unsafe {
        library.get::<unsafe extern "C" fn(c_int, c_int) -> c_int>(b"espeak_GetParameter\0")
    }
    .unwrap();
    [1, 3, 2].map(|parameter| {
        // SAFETY: read-only query between synchronous calls, within the single cycle.
        unsafe { query_state(parameter, 1) }
    })
}
