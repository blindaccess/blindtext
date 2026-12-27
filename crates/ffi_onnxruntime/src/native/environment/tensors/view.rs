use std::{mem, ptr, slice};

use super::super::super::abi::{DEVICE_CPU, MEMORY_HOST_ACCESSIBLE, TENSOR_F32};
use super::{ErrorOnnx, OrtValue, OutputTensorOnnx, Resource, amount_elements};

/// Shape and values lent by a result, in memory that the processor can read.
pub struct ViewTensorF32<'project_data> {
    pub form: &'project_data [i64],
    pub project_data: &'project_data [f32],
}

impl<const N: usize> OutputTensorOnnx<'_, N> {
    /// Gets the shape and the f32 data without copying them.
    ///
    /// # Errors
    ///
    /// Rejects results of another type or device, and invalid pointers or shapes.
    pub fn view_f32(&self) -> Result<ViewTensorF32<'_>, ErrorOnnx> {
        self.require_readable()?;
        let form = self.form_f32()?;
        let api = self.runtime.api();
        let mut project_data = ptr::null();
        // SAFETY: value belongs to self, and data is a valid output of GetTensorData.
        let current_status =
            unsafe { (api.data_tensor)(self.input_value.pointer(), &raw mut project_data) };
        api.verify_project("GetTensorData", current_status)?;
        // SAFETY: GetTensorData lends the CPU f32 buffer with the shape declared by this value.
        let project_data = unsafe {
            lend_buffer(
                &self.input_value,
                project_data.cast(),
                amount_elements(form)?,
            )
        }?;
        Ok(ViewTensorF32 { form, project_data })
    }

    fn form_f32(&self) -> Result<&[i64], ErrorOnnx> {
        let api = self.runtime.api();
        let mut value_type = 0;
        let mut axes = ptr::null();
        let mut range_extent = 0;
        // SAFETY: value is alive and the three outputs match the function's contract.
        let current_status = unsafe {
            (api.form_type_tensor)(
                self.input_value.pointer(),
                &raw mut value_type,
                &raw mut axes,
                &raw mut range_extent,
            )
        };
        api.verify_project("GetTensorElementTypeAndShapeDataReference", current_status)?;
        if value_type != TENSOR_F32 {
            return Err(ErrorOnnx::OutputTensorInvalidates);
        }
        // SAFETY: the API lends the axes of this same value for its whole lifetime.
        unsafe { lend_buffer(&self.input_value, axes, range_extent) }
    }

    // Accept processor memory and the memory that a graphics card shares with it.
    fn require_readable(&self) -> Result<(), ErrorOnnx> {
        let api = self.runtime.api();
        let mut tensor = 0;
        // SAFETY: value is alive and tensor is an integer output of IsTensor.
        let current_status =
            unsafe { (api.is_tensor)(self.input_value.pointer(), &raw mut tensor) };
        api.verify_project("IsTensor", current_status)?;
        if tensor == 0 {
            return Err(ErrorOnnx::OutputTensorInvalidates);
        }
        let mut memory = ptr::null();
        // SAFETY: memory is a valid output of the live tensor.
        let current_status =
            unsafe { (api.memory_tensor)(self.input_value.pointer(), &raw mut memory) };
        api.verify_project("GetTensorMemoryInfo", current_status)?;
        if memory.is_null() {
            return Err(ErrorOnnx::ResultNull("GetTensorMemoryInfo"));
        }
        let mut device = -1;
        // SAFETY: GetTensorMemoryInfo lent this pointer while the OrtValue lives.
        let kind = unsafe {
            (api.device_memory)(memory, &raw mut device);
            (api.memory_kind)(memory)
        };
        if device == DEVICE_CPU || kind == MEMORY_HOST_ACCESSIBLE {
            Ok(())
        } else {
            Err(ErrorOnnx::OutputTensorInvalidates)
        }
    }
}

// The caller provides the pointer to a span of given length lent by this OrtValue.
unsafe fn lend_buffer<'input_value, T>(
    _value: &'input_value Resource<'_, OrtValue>,
    pointer: *const T,
    sequence_length: usize,
) -> Result<&'input_value [T], ErrorOnnx> {
    if sequence_length == 0 {
        return Ok(&[]);
    }
    if pointer.is_null()
        || !pointer.is_aligned()
        || sequence_length > isize::MAX as usize / mem::size_of::<T>()
    {
        return Err(ErrorOnnx::OutputTensorInvalidates);
    }
    // SAFETY: for this type and span, the caller guarantees the validity of the memory.
    Ok(unsafe { slice::from_raw_parts(pointer, sequence_length) })
}
