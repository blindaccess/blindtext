use std::ffi::{CStr, c_int, c_void};
use std::marker::PhantomData;
use std::ptr::NonNull;
use std::{mem, ptr};

use super::super::abi::{
    ALLOCATOR_ARENA, Api, MEMORY_DEFAULT, OrtMemoryInfo, OrtRunOptions, OrtValue, TENSOR_F32,
    TENSOR_I64,
};
use super::super::runtime_resource::Resource;
use super::{ErrorOnnx, RuntimeOnnx, SessionOnnx};

mod view;

pub use view::ViewTensorF32;

/// Data that ONNX Runtime borrows while the tensor lives.
pub enum DataTensorOnnx<'project_data> {
    Integers(&'project_data mut [i64]),
    Real(&'project_data mut [f32]),
}

enum ValueInput<'project_data> {
    Own(Resource<'project_data, OrtValue>),
    Lent(&'project_data Resource<'project_data, OrtValue>),
}

/// Input tensor bound to its runtime and to its data owner.
///
/// ```compile_fail,E0597
/// # use ffi_onnxruntime::{DataTensorOnnx, SessionOnnx};
/// // Keep the input slice alive through tensor destruction.
/// fn tensor_outlives_data(session: &SessionOnnx<'_>) {
///     let _tensor;
///     {
///         let mut project_data = [42_f32];
///         _tensor = session.tensor(&[1], DataTensorOnnx::Real(&mut project_data)).unwrap();
///     }
/// }
/// ```
pub struct TensorInputOnnx<'project_data> {
    input_value: ValueInput<'project_data>,
    runtime: &'project_data RuntimeOnnx,
    _data: PhantomData<&'project_data mut ()>,
}

/// Result of an inference of an output where data may be shared with the inputs.
pub struct OutputTensorOnnx<'project_data, const N: usize> {
    input_value: Resource<'project_data, OrtValue>,
    _entries: [TensorInputOnnx<'project_data>; N],
    runtime: &'project_data RuntimeOnnx,
}

impl TensorInputOnnx<'_> {
    fn pointer(&self) -> *const OrtValue {
        match &self.input_value {
            ValueInput::Own(runtime_resource) => runtime_resource.pointer(),
            ValueInput::Lent(runtime_resource) => runtime_resource.pointer(),
        }
    }
}

impl DataTensorOnnx<'_> {
    fn parts(self) -> (*mut c_void, usize, usize, c_int) {
        match self {
            Self::Integers(project_data) => (
                project_data.as_mut_ptr().cast(),
                project_data.len(),
                mem::size_of_val(project_data),
                TENSOR_I64,
            ),
            Self::Real(project_data) => (
                project_data.as_mut_ptr().cast(),
                project_data.len(),
                mem::size_of_val(project_data),
                TENSOR_F32,
            ),
        }
    }
}

pub(super) fn amount_elements(form: &[i64]) -> Result<usize, ErrorOnnx> {
    form.iter().try_fold(1_usize, |quantity, dimension| {
        usize::try_from(*dimension)
            .ok()
            .and_then(|dimension| quantity.checked_mul(dimension))
            .ok_or(ErrorOnnx::FormTensor)
    })
}

pub(super) fn memory_cpu(api: &Api) -> Result<Resource<'_, OrtMemoryInfo>, ErrorOnnx> {
    api.acquire(
        "CreateCpuMemoryInfo",
        api.release_memory_cpu,
        |output_result| {
            // SAFETY: output is an initialized location to write this API's result.
            unsafe { (api.create_memory_cpu)(ALLOCATOR_ARENA, MEMORY_DEFAULT, output_result) }
        },
    )
}

impl SessionOnnx<'_> {
    /// Creates a CPU tensor that borrows the buffer provided by the caller.
    ///
    /// # Errors
    ///
    /// Returns an error if the shape does not match the buffer or the API fails.
    pub fn tensor<'project_data>(
        &'project_data self,
        form: &[i64],
        project_data: DataTensorOnnx<'project_data>,
    ) -> Result<TensorInputOnnx<'project_data>, ErrorOnnx> {
        let (project_data, quantity, bytes, value_type) = project_data.parts();
        if amount_elements(form)? != quantity {
            return Err(ErrorOnnx::FormTensor);
        }
        let runtime = self.environment.runtime;
        let api = runtime.api();
        let memory = self.environment.memory_cpu.pointer();
        let input_value = api.acquire(
            "CreateTensorWithDataAsOrtValue",
            api.release_value,
            |output_result| {
                // SAFETY: type, size and shape match the lent buffer; the shape lives during the
                // call and the data loan is kept in TensorEntradaOnnx.
                unsafe {
                    (api.create_tensor)(
                        memory,
                        project_data,
                        bytes,
                        form.as_ptr(),
                        form.len(),
                        value_type,
                        output_result,
                    )
                }
            },
        )?;
        Ok(TensorInputOnnx {
            input_value: ValueInput::Own(input_value),
            runtime,
            _data: PhantomData,
        })
    }

    /// Runs the session and keeps lent the data needed for its output.
    ///
    /// # Errors
    ///
    /// Rejects tensors from another runtime and propagates inference errors.
    pub fn execute<'project_data, const N: usize>(
        &'project_data self,
        entries: [(&CStr, TensorInputOnnx<'project_data>); N],
        name_output: &CStr,
    ) -> Result<OutputTensorOnnx<'project_data, N>, ErrorOnnx> {
        self.execute_with_options(entries, name_output, None)
    }

    pub(super) fn execute_with_options<'project_data, const N: usize>(
        &'project_data self,
        entries: [(&CStr, TensorInputOnnx<'project_data>); N],
        name_output: &CStr,
        options: Option<&Resource<'_, OrtRunOptions>>,
    ) -> Result<OutputTensorOnnx<'project_data, N>, ErrorOnnx> {
        let runtime = self.environment.runtime;
        if entries
            .iter()
            .any(|(_, input_entry)| !ptr::eq(input_entry.runtime, runtime))
        {
            return Err(ErrorOnnx::RuntimeTensorDifferent);
        }
        let names = entries
            .each_ref()
            .map(|(object_name, _)| object_name.as_ptr());
        let input_values = entries
            .each_ref()
            .map(|(_, input_entry)| input_entry.pointer());
        let api = runtime.api();
        let name_output = name_output.as_ptr();
        let mut output_result = ptr::null_mut();
        // SAFETY: session, names, pointers and tensors stay alive during the call.
        let current_status = unsafe {
            (api.execute)(
                self.session.pointer(),
                options.map_or(ptr::null(), |runtime_resource| runtime_resource.pointer()),
                names.as_ptr(),
                input_values.as_ptr(),
                N,
                &raw const name_output,
                1,
                &raw mut output_result,
            )
        };
        // Run receives an input/output slot. If it filled it, the value already has an owner.
        let output_result = NonNull::new(output_result)
            .map(|pointer| Resource::new_item(pointer, api.release_value, api));
        api.verify_project("Run", current_status)?;
        let input_value = output_result.ok_or(ErrorOnnx::ResultNull("Run"))?;
        Ok(OutputTensorOnnx {
            input_value,
            _entries: entries.map(|(_, input_entry)| input_entry),
            runtime,
        })
    }
}

impl<const N: usize> OutputTensorOnnx<'_, N> {
    /// Lends the value for a session of the same runtime.
    #[must_use]
    pub fn as_input(&self) -> TensorInputOnnx<'_> {
        TensorInputOnnx {
            input_value: ValueInput::Lent(&self.input_value),
            runtime: self.runtime,
            _data: PhantomData,
        }
    }
}
