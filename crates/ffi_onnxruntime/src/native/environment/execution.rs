use std::ffi::CStr;
use std::sync::Arc;

use super::super::abi::{Api, OrtRunOptions};
use super::super::runtime_resource::Resource;
use super::{ErrorOnnx, OutputTensorOnnx, SessionOnnx, TensorInputOnnx};

struct Options<'api> {
    runtime_resource: Resource<'api, OrtRunOptions>,
}

// SAFETY: OrtRunOptions has no thread affinity. The last Arc frees it with the original table, lent
// by Recurso while the library stays loaded.
unsafe impl Send for Options<'_> {}
// SAFETY: the RunOptionsSetTerminate API authorizes its concurrent use with Run. Only the single
// handle can write and the Arc covers both complete calls.
unsafe impl Sync for Options<'_> {}

/// Successive blocks of the same order, under a single cut request.
///
/// ```compile_fail,E0277
/// # use ffi_onnxruntime::ExecutionOnnx;
/// // Keep the execution on the creating thread.
/// fn move_execution(order: ExecutionOnnx<'_>) {
///     std::thread::scope(|threads| {
///         threads.spawn(move || drop(order));
///     });
/// }
/// ```
pub struct ExecutionOnnx<'session> {
    session: &'session SessionOnnx<'session>,
    options: Arc<Options<'session>>,
}

/// Handle transferable to another thread while the runtime loan lives.
pub struct CancellationOnnx<'api> {
    api: &'api Api,
    options: Arc<Options<'api>>,
}

impl<'environment> SessionOnnx<'environment> {
    /// Prepares an order and the handle that requests its cut, even before running it.
    ///
    /// # Errors
    ///
    /// Propagates the ONNX Runtime error when creating the options.
    pub fn prepare_execution(
        &self,
    ) -> Result<(ExecutionOnnx<'_>, CancellationOnnx<'environment>), ErrorOnnx> {
        let api = self.environment.runtime.api();
        let runtime_resource = api.acquire(
            "CreateRunOptions",
            api.release_options_execution,
            |output_result| {
                // SAFETY: acquire provides a slot for the options of this same API.
                unsafe { (api.create_options_execution)(output_result) }
            },
        )?;
        let options = Arc::new(Options { runtime_resource });
        let order = ExecutionOnnx {
            session: self,
            options: Arc::clone(&options),
        };
        Ok((order, CancellationOnnx { api, options }))
    }
}

impl<'session> ExecutionOnnx<'session> {
    /// Runs one block of the order. The options are kept between blocks, and a cut already
    /// requested stays active in all following calls.
    ///
    /// # Errors
    ///
    /// Rejects tensors from another runtime and propagates Run errors, including the cut.
    pub fn execute<'project_data, const N: usize>(
        &mut self,
        entries: [(&CStr, TensorInputOnnx<'project_data>); N],
        name_output: &CStr,
    ) -> Result<OutputTensorOnnx<'project_data, N>, ErrorOnnx>
    where
        'session: 'project_data,
    {
        self.execute_in(self.session, entries, name_output)
    }

    /// Runs a block of the order in another session, under the same request to stop.
    ///
    /// # Errors
    ///
    /// The session or a tensor belongs to another runtime, or the run fails.
    pub fn execute_in<'project_data, const N: usize>(
        &mut self,
        session: &'project_data SessionOnnx<'_>,
        entries: [(&CStr, TensorInputOnnx<'project_data>); N],
        name_output: &CStr,
    ) -> Result<OutputTensorOnnx<'project_data, N>, ErrorOnnx> {
        if !std::ptr::eq(
            self.session.environment.runtime,
            session.environment.runtime,
        ) {
            return Err(ErrorOnnx::RuntimeTensorDifferent);
        }
        session.execute_with_options(entries, name_output, Some(&self.options.runtime_resource))
    }
}

impl CancellationOnnx<'_> {
    /// Requests the cut of this order. Run observes the request at its checkpoints.
    ///
    /// # Errors
    ///
    /// Propagates the ONNX Runtime error when activating the termination flag.
    pub fn cancel(&mut self) -> Result<(), ErrorOnnx> {
        // SAFETY: the Arc keeps these options alive during the permitted concurrent call.
        let current_status =
            unsafe { (self.api.request_cutoff)(self.options.runtime_resource.pointer()) };
        self.api
            .verify_project("RunOptionsSetTerminate", current_status)
    }
}
