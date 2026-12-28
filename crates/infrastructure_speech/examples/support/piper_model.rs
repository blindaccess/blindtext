use std::error::Error;
use std::path::Path;

use ffi_onnxruntime::{
    EnvironmentOnnx, ErrorOnnx, ModelOrtMapped, PolicyMemoryOrt, SessionOnnx, ThreadsSession,
};

pub(super) enum ModelProbe {
    Onnx(Vec<u8>),
    Ort(ModelOrtMapped),
}

impl ModelProbe {
    pub(super) fn open_resource(
        file_path: &Path,
        policy: PolicyMemoryOrt,
    ) -> Result<Self, Box<dyn Error>> {
        if file_path
            .extension()
            .is_some_and(|extension| extension == "ort")
        {
            let model = ModelOrtMapped::from_file(file_path, policy)?;
            return Ok(Self::Ort(model));
        }
        if policy != PolicyMemoryOrt::Normal {
            return Err("la política de memoria requiere un grafo .ort".into());
        }
        Ok(Self::Onnx(super::regular_file::read(file_path)?))
    }

    // The model in memory, for a device that takes it whole.
    #[allow(dead_code, reason = "only the benchmark uses a device")]
    pub(super) fn bytes(&self) -> &[u8] {
        match self {
            Self::Onnx(model) => model,
            Self::Ort(model) => model.bytes(),
        }
    }

    pub(super) fn session<'model>(
        &'model self,
        environment: &'model EnvironmentOnnx<'_>,
    ) -> Result<SessionOnnx<'model>, ErrorOnnx> {
        match self {
            Self::Onnx(model) => environment.create_session(model, ThreadsSession::SharedItems),
            Self::Ort(model) => {
                environment.create_session_ort_borrowed(model.bytes(), ThreadsSession::SharedItems)
            }
        }
    }
}
