//! Loading of the models and their owners for the lifetime of the sessions.

use ffi_onnxruntime::{ModelOrtMapped, PolicyMemoryOrt, RuntimeOnnx};

use super::{ErrorPiperEngine, ModelsDaniela};
use crate::piper::{MAX_BYTES_JSON, split_voice};
use crate::piper_engine::{CardVoice, PartsModel};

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
        longest: u64,
    ) -> Result<Self, ErrorPiperEngine> {
        if policy == PolicyMemoryOrt::Normal {
            return ffi_linux::read_regular(file_path, longest)
                .map(Self::Normal)
                .map_err(|_| ErrorPiperEngine::Model);
        }
        ModelOrtMapped::from_file_with_limit(file_path, policy, longest)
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
    let json = match &models.json {
        CardVoice::Contents(card) => card.clone(),
        CardVoice::Path(path) => ffi_linux::read_regular(path, MAX_BYTES_JSON as u64)
            .map_err(|_| ErrorPiperEngine::Model)?,
    };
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
            ModelLoaded::open_resource(encoder, policy, LONGEST_MODEL)?,
            ModelLoaded::open_resource(decoder, policy, LONGEST_MODEL)?,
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

#[cfg(test)]
mod test_suite {
    #![allow(clippy::unwrap_used)]

    use ffi_onnxruntime::ErrorMappingOrt;

    use super::*;

    // A file that is too long is refused before its memory is taken, whatever the policy is.
    #[test]
    fn both_policies_have_a_limit() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("model");
        std::fs::write(&path, b"12345").unwrap();
        let refused = |policy| ModelLoaded::open_resource(&path, policy, 4).err();
        assert!(matches!(
            refused(PolicyMemoryOrt::Normal),
            Some(ErrorPiperEngine::Model)
        ));
        // a computer that lets nobody lock memory fails too, but that is not the limit
        assert!(matches!(
            refused(PolicyMemoryOrt::Blocked),
            Some(ErrorPiperEngine::Mapping(
                ErrorMappingOrt::LengthInvalidates
            ))
        ));
        let model = ModelLoaded::open_resource(&path, PolicyMemoryOrt::Normal, 5).unwrap();
        assert_eq!(model.bytes(), b"12345");
    }
}
