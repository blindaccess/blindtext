//! Dynamic link with ONNX Runtime for preparing the neural engine.

#![allow(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod native;

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use native::{
    CancellationOnnx, DataTensorOnnx, DeviceRequest, EnvironmentOnnx, ErrorOnnx, ExecutionOnnx,
    OutputTensorOnnx, RuntimeOnnx, SessionOnnx, TensorInputOnnx, ThreadsSession, ViewTensorF32,
};

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use native::{ErrorMappingOrt, ModelOrtMapped, PolicyMemoryOrt};
