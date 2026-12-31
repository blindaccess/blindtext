//! Joining of the RT thread of the library, credited before anything is freed.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::{mem, ptr};

use super::native_api::ApiOutput;
use super::resources::Published;
use crate::linux::dictionary::Dictionary;

// Public prefix SPA ThreadUtils v0 until join; it is installed only when closing, after control is
// joined. No start or provider change is allowed in that stretch.
pub(super) type CreateThreadSpa = unsafe extern "C" fn(
    *mut c_void,
    *const Dictionary,
    unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    *mut c_void,
) -> *mut c_void;
pub(super) type JoinThreadSpa =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> c_int;
#[repr(C)]
pub(super) struct ReturnsSpa {
    pub(super) functions: *const c_void,
    pub(super) project_data: *mut c_void,
}
#[repr(C)]
pub(super) struct UtilitiesThreadSpa {
    pub(super) value_type: *const c_char,
    pub(super) version: u32,
    pub(super) returns: ReturnsSpa,
}
#[repr(C)]
pub(super) struct MethodsThreadSpa {
    pub(super) version: u32,
    pub(super) make: Option<CreateThreadSpa>,
    pub(super) combine: Option<JoinThreadSpa>,
}
const _: () = {
    assert!(mem::size_of::<UtilitiesThreadSpa>() == 32);
    assert!(mem::offset_of!(UtilitiesThreadSpa, version) == 8);
    assert!(mem::offset_of!(UtilitiesThreadSpa, returns) == 16);
    assert!(mem::size_of::<MethodsThreadSpa>() == 24);
    assert!(mem::offset_of!(MethodsThreadSpa, make) == 8);
    assert!(mem::offset_of!(MethodsThreadSpa, combine) == 16);
};
pub(super) static METHODS_UNION: MethodsThreadSpa = MethodsThreadSpa {
    version: 0,
    make: None,
    combine: Some(join_registered),
};

#[repr(C)]
pub(super) struct UnionThread {
    pub(super) interface: UtilitiesThreadSpa,
    pub(super) original: JoinThreadSpa,
    pub(super) accessible_object: *mut c_void,
    pub(super) threadlet: NonNull<c_void>,
    pub(super) attempt: AtomicBool,
    pub(super) invalid_value: AtomicBool,
    pub(super) outcome: AtomicI32,
}
impl UnionThread {
    pub(super) fn new(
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
        Published::new(union)
    }

    // stop may skip join if running is already false; keeping the early handle allows joining that
    // thread while still in cleanup. A failed attempt is not retried.
    pub(super) unsafe fn finish_work(&self) -> bool {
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
pub(super) unsafe extern "C" fn join_registered(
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

// The provider of threads of the context, or the global one, with its operation to join.
//
// SAFETY: `native` is a live private context, with its control stopped and no provider changes.
pub(super) unsafe fn find_utilities(
    api: &ApiOutput,
    native: NonNull<c_void>,
) -> Option<(NonNull<UtilitiesThreadSpa>, JoinThreadSpa)> {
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
    let original = NonNull::new(original)?;
    // SAFETY: public provider interface conforming, stable until the context is destroyed.
    let interface = unsafe { original.as_ref() };
    if interface.value_type.is_null() || interface.version != 0 || interface.returns.functions.is_null()
        // SAFETY: type is the public static C string of the conforming interface.
        || unsafe { CStr::from_ptr(interface.value_type) } != c"Spa:Pointer:Interface:ThreadUtils"
    {
        return None;
    }
    // SAFETY: ThreadUtils v0 keeps this public prefix; no private state is read.
    let methods = unsafe { &*interface.returns.functions.cast::<MethodsThreadSpa>() };
    if methods.version != 0 {
        return None;
    }
    Some((original, methods.combine?))
}

// The wrapper is leaked with the quarantine if join is not credited. A pointer to a stack installed
// in C is never left, and it is not freed automatically on exit by error.
pub(super) unsafe fn stop_and_join(
    api: &ApiOutput,
    native: NonNull<c_void>,
    data: NonNull<c_void>,
    threadlet: NonNull<c_void>,
) -> bool {
    // SAFETY: the context is private and alive, and control is stopped.
    let Some((original, combine)) = (unsafe { find_utilities(api, native) }) else {
        return false;
    };
    // SAFETY: the interface that was found stays alive until the context is destroyed.
    let accessible_object = unsafe { original.as_ref() }.returns.project_data;
    let union = UnionThread::new(combine, accessible_object, threadlet);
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
