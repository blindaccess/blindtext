//! Whether a shared library can be loaded, checked with `dlopen` without linking it.
//!
//! Loading runs the library's constructors, so this is only for detection at setup, never on
//! the fast path. The handle is closed right away.

use std::ffi::CStr;

/// Returns `true` when the dynamic loader finds and loads `name` with its dependencies.
#[must_use]
pub fn shared_library_available(name: &CStr) -> bool {
    // SAFETY: `name` is a valid NUL-terminated string for the whole call. `RTLD_LAZY` defers
    // symbol binding and `RTLD_LOCAL` keeps the symbols out of the global namespace, so nothing
    // in this process starts resolving against the probed library.
    let handle = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
    if handle.is_null() {
        return false;
    }
    // SAFETY: `handle` came from the successful `dlopen` above and is closed exactly once; no
    // symbol from it was taken, so nothing can point into the library after it is unloaded.
    unsafe { libc::dlclose(handle) };
    true
}

#[cfg(test)]
mod test_suite {
    use super::shared_library_available;

    #[test]
    fn finds_the_c_library_and_rejects_a_missing_one() {
        assert!(shared_library_available(c"libc.so.6"));
        assert!(!shared_library_available(c"libblindtext-does-not-exist.so"));
    }
}
