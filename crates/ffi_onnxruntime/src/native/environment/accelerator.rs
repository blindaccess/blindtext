//! Runs sessions on a device published by an execution provider plugin.

use std::ffi::{CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{self, NonNull};

use super::{
    Api, EnvironmentOnnx, ErrorOnnx, OrtSessionOptions, Resource, SessionOnnx, ThreadsSession,
};
use crate::native::abi::{OrtEnv, OrtEpDevice};

/// Name that identifies the plugin library inside the environment.
const REGISTRATION: &CStr = c"blindtext-accelerator";

/// Device requested from a plugin.
#[derive(Clone, Copy, Debug)]
pub struct DeviceRequest<'a> {
    /// Installed plugin library. The caller answers for its origin.
    pub library: &'a Path,
    /// Provider name that the plugin publishes.
    pub provider: &'a CStr,
    /// Metadata key and value that identify the device.
    pub identity: (&'a CStr, &'a CStr),
    /// Provider options for every session on the device.
    pub options: &'a [(&'a CStr, &'a CStr)],
}

/// Registered plugin and its selected device.
pub(super) struct Accelerator<'runtime> {
    device: NonNull<OrtEpDevice>,
    options: Vec<(CString, CString)>,
    _registration: Registration<'runtime>,
}

// Unregister the plugin before the environment disappears.
struct Registration<'runtime> {
    api: &'runtime Api,
    environment: *mut OrtEnv,
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        // SAFETY: the environment outlives this field and has no sessions while it is dropped.
        let status =
            unsafe { (self.api.unregister_plugin)(self.environment, REGISTRATION.as_ptr()) };
        let _ = self
            .api
            .verify_project("UnregisterExecutionProviderLibrary", status);
    }
}

impl EnvironmentOnnx<'_> {
    /// Loads a plugin and selects the device for [`Self::create_session_on_device`].
    ///
    /// # Errors
    /// The library cannot be loaded, or it does not publish that device.
    pub fn use_accelerator(&mut self, request: DeviceRequest<'_>) -> Result<(), ErrorOnnx> {
        if !request.library.is_absolute() {
            return Err(ErrorOnnx::PathRelative);
        }
        self.accelerator = None;
        let api = self.runtime.api();
        let environment = self.environment.pointer();
        let library = CString::new(request.library.as_os_str().as_bytes())
            .map_err(|_| ErrorOnnx::DeviceUnavailable)?;
        // SAFETY: both strings end in NUL and the installation answers for the library.
        let status =
            unsafe { (api.register_plugin)(environment, REGISTRATION.as_ptr(), library.as_ptr()) };
        api.verify_project("RegisterExecutionProviderLibrary", status)?;
        let registration = Registration { api, environment };
        let device = find_device(api, environment, &request)?;
        self.accelerator = Some(Accelerator {
            device,
            options: request
                .options
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
            _registration: registration,
        });
        Ok(())
    }

    /// Loads the model on the selected device, with more provider options for this session.
    ///
    /// A model that the device cannot run completely fails to load instead of using the CPU
    /// provider in silence.
    ///
    /// # Errors
    /// No device was selected, or it cannot run the model.
    pub fn create_session_on_device<'session>(
        &'session self,
        model: &'session [u8],
        options: &[(&CStr, &CStr)],
    ) -> Result<SessionOnnx<'session>, ErrorOnnx> {
        let accelerator = self
            .accelerator
            .as_ref()
            .ok_or(ErrorOnnx::DeviceUnavailable)?;
        self.create_session_configured(model, ThreadsSession::SharedItems, |api, session| {
            self.append_device(accelerator, options, (api, session))
        })
    }

    // Add the device to the options of a new session.
    fn append_device(
        &self,
        accelerator: &Accelerator<'_>,
        options: &[(&CStr, &CStr)],
        (api, session): (&Api, &Resource<'_, OrtSessionOptions>),
    ) -> Result<(), ErrorOnnx> {
        let (keys, values): (Vec<_>, Vec<_>) = accelerator
            .options
            .iter()
            .map(|(key, value)| (key.as_c_str(), value.as_c_str()))
            .chain(options.iter().copied())
            .map(|(key, value)| (key.as_ptr(), value.as_ptr()))
            .unzip();
        let device = accelerator.device.as_ptr().cast_const();
        // SAFETY: the session options, the registered device and the strings live during both calls.
        unsafe {
            api.verify_project(
                "AddSessionConfigEntry",
                (api.configure_session)(
                    session.pointer(),
                    c"session.disable_cpu_ep_fallback".as_ptr(),
                    c"1".as_ptr(),
                ),
            )?;
            api.verify_project(
                "SessionOptionsAppendExecutionProvider_V2",
                (api.append_device)(
                    session.pointer(),
                    self.environment.pointer(),
                    &raw const device,
                    1,
                    keys.as_ptr(),
                    values.as_ptr(),
                    keys.len(),
                ),
            )
        }
    }
}

// Find the requested device among those that the environment lists.
fn find_device(
    api: &Api,
    environment: *mut OrtEnv,
    request: &DeviceRequest<'_>,
) -> Result<NonNull<OrtEpDevice>, ErrorOnnx> {
    let mut devices = ptr::null();
    let mut count = 0;
    // SAFETY: the environment is alive and both destinations belong to this function.
    let status = unsafe { (api.list_devices)(environment, &raw mut devices, &raw mut count) };
    api.verify_project("GetEpDevices", status)?;
    if devices.is_null() {
        return Err(ErrorOnnx::DeviceUnavailable);
    }
    // SAFETY: the successful call lends an array of that length until the plugins change.
    let devices = unsafe { std::slice::from_raw_parts(devices, count) };
    devices
        .iter()
        .copied()
        .filter_map(|device| NonNull::new(device.cast_mut()))
        .find(|device| {
            // SAFETY: the environment owns the listed device and its strings during the search.
            unsafe {
                let name = (api.provider_name)(device.as_ptr());
                let metadata = (api.device_metadata)(device.as_ptr());
                same_text(name, request.provider)
                    && !metadata.is_null()
                    && same_text(
                        (api.metadata_value)(metadata, request.identity.0.as_ptr()),
                        request.identity.1,
                    )
            }
        })
        .ok_or(ErrorOnnx::DeviceUnavailable)
}

// SAFETY: a non-null pointer must address a C string that is alive during the call.
unsafe fn same_text(pointer: *const std::ffi::c_char, expected: &CStr) -> bool {
    // SAFETY: the caller guarantees the string.
    !pointer.is_null() && unsafe { CStr::from_ptr(pointer) } == expected
}
