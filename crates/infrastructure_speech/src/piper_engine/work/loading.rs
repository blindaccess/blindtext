//! Loading of the models and their owners for the lifetime of the sessions.

use ffi_onnxruntime::{ModelOrtMapped, PolicyMemoryOrt, RuntimeOnnx};

use super::{ErrorPiperEngine, ModelsDaniela};
use crate::piper::{MAX_BYTES_JSON, split_voice};
use crate::piper_engine::PartsModel;

/// More than ten times the longest model.
const LONGEST_MODEL: u64 = 1 << 31;

/// Normal loading keeps the previous path; the locked one owns the mapping.
pub(super) enum ModelLoaded {
    Normal(Vec<u8>),
    Mapped(ModelOrtMapped),
}

impl ModelLoaded {
    fn open_resource(
        file_path: &std::path::Path,
        policy: PolicyMemoryOrt,
    ) -> Result<Self, ErrorPiperEngine> {
        if policy == PolicyMemoryOrt::Normal {
            return ffi_linux::read_regular(file_path, LONGEST_MODEL)
                .map(Self::Normal)
                .map_err(|_| ErrorPiperEngine::Model);
        }
        ModelOrtMapped::from_file(file_path, policy)
            .map(Self::Mapped)
            .map_err(ErrorPiperEngine::Mapping)
    }

    // The same for a part that was made here instead of being in a file.
    fn keep(bytes: Vec<u8>, policy: PolicyMemoryOrt) -> Result<Self, ErrorPiperEngine> {
        if policy == PolicyMemoryOrt::Normal {
            return Ok(Self::Normal(bytes));
        }
        ModelOrtMapped::from_bytes(&bytes, policy)
            .map(Self::Mapped)
            .map_err(ErrorPiperEngine::Mapping)
    }

    pub(super) fn bytes(&self) -> &[u8] {
        match self {
            Self::Normal(bytes) => bytes,
            Self::Mapped(model) => model.bytes(),
        }
    }
}

/// The model owners remain alive until the sessions are destroyed.
pub(super) type Load = (Vec<u8>, ModelLoaded, ModelLoaded, RuntimeOnnx);

pub(super) fn load_data(
    models: &ModelsDaniela,
    policy: PolicyMemoryOrt,
) -> Result<Load, ErrorPiperEngine> {
    let json = ffi_linux::read_regular(&models.json, MAX_BYTES_JSON as u64)
        .map_err(|_| ErrorPiperEngine::Model)?;
    let (encoder, decoder) = open_parts(&models.parts, policy)?;
    let runtime =
        ffi_onnxruntime::RuntimeOnnx::load_data(&models.library).map_err(ErrorPiperEngine::Onnx)?;
    Ok((json, encoder, decoder, runtime))
}

// Open the two graphs, or split them here if the voice comes in only one file.
fn open_parts(
    parts: &PartsModel,
    policy: PolicyMemoryOrt,
) -> Result<(ModelLoaded, ModelLoaded), ErrorPiperEngine> {
    match parts {
        PartsModel::Split { encoder, decoder } => Ok((
            ModelLoaded::open_resource(encoder, policy)?,
            ModelLoaded::open_resource(decoder, policy)?,
        )),
        PartsModel::Whole { model, speaker } => {
            let file = ffi_linux::read_regular(model, LONGEST_MODEL)
                .map_err(|_| ErrorPiperEngine::Model)?;
            let parts = split_voice(&file, *speaker).map_err(ErrorPiperEngine::Graph)?;
            Ok((
                ModelLoaded::keep(parts.encoder, policy)?,
                ModelLoaded::keep(parts.decoder, policy)?,
            ))
        }
    }
}
