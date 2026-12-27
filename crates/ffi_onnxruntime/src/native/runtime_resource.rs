use std::ffi::CStr;
use std::ptr::{self, NonNull};

use super::ErrorOnnx;
use super::abi::{Api, ReleaseKey, State};

pub(super) struct Resource<'api, T> {
    pointer: NonNull<T>,
    release_input: ReleaseKey<T>,
    // Drop requires the owner's table and loans to stay alive.
    _api: &'api Api,
}

impl<'api, T> Resource<'api, T> {
    pub(super) fn new_item(
        pointer: NonNull<T>,
        release_input: ReleaseKey<T>,
        api: &'api Api,
    ) -> Self {
        Self {
            pointer,
            release_input,
            _api: api,
        }
    }

    pub(super) fn pointer(&self) -> *mut T {
        self.pointer.as_ptr()
    }
}

impl<T> Drop for Resource<'_, T> {
    fn drop(&mut self) {
        // SAFETY: the constructor receives its own resource and its destructor from the same live
        // API.
        unsafe { (self.release_input)(self.pointer()) }
    }
}

impl Api {
    pub(super) fn verify_project(
        &self,
        operation: &'static str,
        current_status: State,
    ) -> Result<(), ErrorOnnx> {
        let Some(current_status) = NonNull::new(current_status) else {
            return Ok(());
        };
        let current_status = Resource::new_item(current_status, self.release_state, self);
        // SAFETY: the state returned by this API stays alive until the error is returned.
        let (source_code, correspondence) = unsafe {
            (
                (self.code_error)(current_status.pointer()),
                (self.message_error)(current_status.pointer()),
            )
        };
        let detail = if correspondence.is_null() {
            String::new()
        } else {
            // SAFETY: GetErrorMessage lends a C string owned by the state.
            unsafe { CStr::from_ptr(correspondence) }
                .to_string_lossy()
                .into_owned()
        };
        Err(ErrorOnnx::Operation {
            operation,
            source_code,
            detail,
        })
    }

    pub(super) fn acquire<T>(
        &self,
        operation: &'static str,
        release_input: ReleaseKey<T>,
        make: impl FnOnce(*mut *mut T) -> State,
    ) -> Result<Resource<'_, T>, ErrorOnnx> {
        let mut pointer = ptr::null_mut();
        self.verify_project(operation, make(&raw mut pointer))?;
        let pointer = NonNull::new(pointer).ok_or(ErrorOnnx::ResultNull(operation))?;
        Ok(Resource::new_item(pointer, release_input, self))
    }
}
