//! ORT graph loading and lending of initializers to the runtime.

use super::{
    Api, EnvironmentOnnx, ErrorOnnx, OrtSessionOptions, Resource, SessionOnnx, ThreadsSession,
};

impl EnvironmentOnnx<'_> {
    /// Loads an ORT graph and keeps its bytes lent until the session is released.
    ///
    /// Configures direct use of the buffer and of the eligible initializers. Disables weight
    /// prepacking to keep that loan. The session may reserve memory for other uses. The caller
    /// chooses how to obtain the model's bytes.
    ///
    ///
    /// ```compile_fail,E0597
    /// use ffi_onnxruntime::{EnvironmentOnnx, ThreadsSession, ModelOrtMapped};
    ///
    /// // Keep borrowed weights alive through session destruction.
    /// fn session_outlives_weights(environment: &EnvironmentOnnx<'_>, model: ModelOrtMapped) {
    ///     let session;
    ///     {
    ///         let weights = model;
    ///         session = environment.create_session_ort_borrowed(weights.bytes(), ThreadsSession::SharedItems);
    ///     }
    ///     drop(session);
    /// }
    /// ```
    ///
    /// # Errors
    ///
    /// Propagates configuration, format or initialization failures from ONNX Runtime.
    pub fn create_session_ort_borrowed<'session>(
        &'session self,
        model: &'session [u8],
        threads: ThreadsSession,
    ) -> Result<SessionOnnx<'session>, ErrorOnnx> {
        self.create_session_configured(model, threads, configure_ort)
    }
}

fn configure_ort(api: &Api, options: &Resource<'_, OrtSessionOptions>) -> Result<(), ErrorOnnx> {
    for (keycode, input_value) in [
        (c"session.load_model_format", c"ORT"),
        (c"session.use_ort_model_bytes_directly", c"1"),
        (c"session.use_ort_model_bytes_for_initializers", c"1"),
        (c"session.disable_prepacking", c"1"),
    ] {
        // SAFETY: the options belong to this live API and the two C strings are static.
        let current_status = unsafe {
            (api.configure_session)(options.pointer(), keycode.as_ptr(), input_value.as_ptr())
        };
        api.verify_project("AddSessionConfigEntry", current_status)?;
    }
    Ok(())
}
