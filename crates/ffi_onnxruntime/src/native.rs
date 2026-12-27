mod abi;
mod environment;
mod ort_model;
mod runtime_resource;

use std::ffi::CStr;
use std::path::Path;
use std::ptr::NonNull;

use libloading::Library;

use self::abi::{Api, GetBase, VERSION, VERSION_API};

pub use self::environment::{
    CancellationOnnx, DataTensorOnnx, DeviceRequest, EnvironmentOnnx, ExecutionOnnx,
    OutputTensorOnnx, SessionOnnx, TensorInputOnnx, ThreadsSession, ViewTensorF32,
};

#[derive(Debug, thiserror::Error)]
pub enum ErrorOnnx {
    #[error("la ruta de ONNX Runtime debe ser absoluta")]
    PathRelative,
    #[error("carga de ONNX Runtime: {0}")]
    Load(#[from] libloading::Error),
    #[error("ONNX Runtime requiere versión {VERSION}; se encontró {0:?}")]
    VersionIncompatible(Option<String>),
    #[error("ONNX Runtime no entregó la API {VERSION_API}")]
    ApiIncompatible,
    #[error("the accelerator plugin does not publish the requested device")]
    DeviceUnavailable,
    #[error("ya hay un entorno global de ONNX Runtime en uso")]
    EnvironmentBusy,
    #[error("ONNX Runtime devolvió un puntero nulo en {0}")]
    ResultNull(&'static str),
    #[error("las dimensiones del tensor ONNX no coinciden con sus datos")]
    FormTensor,
    #[error("el tensor ONNX pertenece a otro runtime")]
    RuntimeTensorDifferent,
    #[error("la salida de ONNX Runtime no es un tensor f32 de CPU accesible")]
    OutputTensorInvalidates,
    #[error("ONNX Runtime en {operation}: código {source_code}, {detail}")]
    Operation {
        operation: &'static str,
        source_code: i32,
        detail: String,
    },
}

/// Owner of the library and of the table it lends to its environments and sessions.
pub struct RuntimeOnnx {
    api: NonNull<Api>,
    _library: Library,
}

impl RuntimeOnnx {
    /// Loads the official library from a trusted installation path.
    ///
    /// No need for `ORT_DISABLE_TELEMETRY` in the environment: each environment is created with
    /// `DisableTelemetryEvents` (`native/entorno.rs`), which is the documented ONNX Runtime route
    /// and does not depend on how the process is launched.
    ///
    /// # Errors
    ///
    /// Returns an error if the path is relative or the library cannot be loaded with the pinned
    /// version and ABI.
    pub fn load_data(file_path: &Path) -> Result<Self, ErrorOnnx> {
        if !file_path.is_absolute() {
            return Err(ErrorOnnx::PathRelative);
        }
        // SAFETY: the path identifies code from the process's trusted installation.
        let library = unsafe { Library::new(file_path) }?;
        let api = get_api(&library)?;
        Ok(Self {
            api,
            _library: library,
        })
    }

    fn api(&self) -> &Api {
        // SAFETY: OrtGetApiBase lends a static table of the requested version while the library
        // lives.
        unsafe { self.api.as_ref() }
    }
}

fn get_api(library: &Library) -> Result<NonNull<Api>, ErrorOnnx> {
    // SAFETY: the official symbol has a stable signature and the library lives during the query.
    let base = unsafe {
        let get_base = library.get::<GetBase>(b"OrtGetApiBase\0")?;
        get_base().as_ref()
    }
    .ok_or(ErrorOnnx::ResultNull("OrtGetApiBase"))?;
    // SAFETY: the live base API lends a static C string or returns NULL.
    let version = unsafe { (base.get_version)() };
    if version.is_null() {
        return Err(ErrorOnnx::VersionIncompatible(None));
    }
    // SAFETY: GetVersionString returned a static C string from the live library.
    let version = unsafe { CStr::from_ptr(version) };
    if version.to_bytes() != VERSION.as_bytes() {
        return Err(ErrorOnnx::VersionIncompatible(Some(
            version.to_string_lossy().into_owned(),
        )));
    }
    // SAFETY: the requested version matches the signatures and layout of table 1.31.1.
    NonNull::new(unsafe { (base.get_api)(VERSION_API) }.cast_mut())
        .ok_or(ErrorOnnx::ApiIncompatible)
}

pub use ort_model::{ErrorMappingOrt, ModelOrtMapped, PolicyMemoryOrt};
