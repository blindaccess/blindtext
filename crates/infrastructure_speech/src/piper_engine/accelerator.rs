//! Runs Daniela on a device of the `OpenVINO` execution provider plugin.

use std::ffi::{CStr, CString};
use std::num::NonZeroU8;
use std::path::PathBuf;

use ffi_onnxruntime::{DeviceRequest, EnvironmentOnnx, ErrorOnnx, SessionOnnx, ThreadsSession};

use super::ErrorPiperEngine;
use crate::piper::{ConfigurationPiper, DecoderPiper, EncoderPiper, WindowsPiper};

/// Provider name that the plugin publishes.
const PROVIDER: &CStr = c"OpenVINOExecutionProvider";
/// Frames of the first window and of the other ones on a device that needs fixed widths.
const FIXED_WIDTHS: (usize, usize) = (32, 64);

/// An `OpenVINO` device that Daniela must use while it works.
#[derive(Clone, Debug)]
pub struct AcceleratorDaniela {
    /// Installed plugin library.
    pub library: PathBuf,
    /// Requested device.
    pub device: OpenVinoDevice,
    /// Folder for the compiled models.
    pub cache: Option<PathBuf>,
    /// Called once when Daniela leaves the device for the CPU provider.
    pub on_fallback: fn(),
}

/// Device names of `OpenVINO`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenVinoDevice {
    Cpu,
    Gpu,
    Npu,
}

impl OpenVinoDevice {
    const fn name(self) -> &'static CStr {
        match self {
            Self::Cpu => c"CPU",
            Self::Gpu => c"GPU",
            Self::Npu => c"NPU",
        }
    }

    // A graphics card compiles each new width for seconds, and an NPU only accepts fixed ones.
    const fn needs_fixed_widths(self) -> bool {
        matches!(self, Self::Gpu | Self::Npu)
    }
}

impl AcceleratorDaniela {
    /// Registers the plugin and selects its device in this environment.
    ///
    /// # Errors
    /// The plugin cannot be loaded or lacks the device.
    pub fn apply(
        &self,
        environment: &mut EnvironmentOnnx<'_>,
        threads: NonZeroU8,
    ) -> Result<(), ErrorPiperEngine> {
        let options = self.load_config(threads)?;
        environment
            .use_accelerator(DeviceRequest {
                library: &self.library,
                provider: PROVIDER,
                identity: (c"ov_device", self.device.name()),
                options: &[(c"load_config", &options)],
            })
            .map_err(ErrorPiperEngine::Onnx)
    }

    /// Opens the encoder and the decoder, after [`Self::apply`].
    ///
    /// The length of a phrase is only known after encoding it, so a device with fixed widths
    /// decodes and the processor encodes.
    ///
    /// # Errors
    /// A model does not work on its device.
    pub fn open<'model>(
        &self,
        environment: &'model EnvironmentOnnx<'_>,
        (encoder, decoder): (&'model [u8], &'model [u8]),
        configuration: &'model ConfigurationPiper,
        margin: usize,
    ) -> Result<(EncoderPiper<'model>, DecoderPiper<'model>), ErrorPiperEngine> {
        let fixed = self.device.needs_fixed_widths();
        let encoder = if fixed {
            environment.create_session(encoder, ThreadsSession::SharedItems)
        } else {
            environment.create_session_on_device(encoder, &[])
        };
        let encoder =
            EncoderPiper::from_session(encoder.map_err(ErrorPiperEngine::Onnx)?, configuration);
        let decoder = if fixed {
            fixed_decoder(environment, decoder, margin)?
        } else {
            let session = environment
                .create_session_on_device(decoder, &[])
                .map_err(ErrorPiperEngine::Onnx)?;
            DecoderPiper::from_session_daniela(session, margin)
                .map_err(|_| ErrorPiperEngine::Model)?
        };
        Ok((encoder.map_err(|_| ErrorPiperEngine::Model)?, decoder))
    }

    // One stream gives the lowest latency. The plugin deprecates the separate options.
    fn load_config(&self, threads: NonZeroU8) -> Result<CString, ErrorPiperEngine> {
        let mut settings = serde_json::Map::new();
        let mut put = |key: &str, value: String| settings.insert(key.to_owned(), value.into());
        put("PERFORMANCE_HINT", "LATENCY".to_owned());
        put("NUM_STREAMS", "1".to_owned());
        if self.device == OpenVinoDevice::Cpu {
            put("INFERENCE_NUM_THREADS", threads.to_string());
        }
        if let Some(folder) = self.cache.as_ref().and_then(|folder| folder.to_str()) {
            put("CACHE_DIR", folder.to_owned());
            put("CACHE_MODE", "OPTIMIZE_SPEED".to_owned());
        }
        let device = self.device.name().to_string_lossy();
        let config = serde_json::json!({ device: settings });
        CString::new(config.to_string()).map_err(|_| ErrorPiperEngine::Model)
    }
}

// Compile the decoder once for each fixed width.
fn fixed_decoder<'model>(
    environment: &'model EnvironmentOnnx<'_>,
    model: &'model [u8],
    margin: usize,
) -> Result<DecoderPiper<'model>, ErrorPiperEngine> {
    let windows = WindowsPiper::new_item(FIXED_WIDTHS.0, FIXED_WIDTHS.1, margin)
        .map_err(|_| ErrorPiperEngine::Model)?;
    let open = |width| -> Result<SessionOnnx<'model>, ErrorOnnx> {
        let shape = CString::new(format!("z[1,192,{width}]")).unwrap_or_default();
        environment.create_session_on_device(model, &[(c"reshape_input", &shape)])
    };
    let [first, following] = windows.widths().map(open);
    let sessions = [
        first.map_err(ErrorPiperEngine::Onnx)?,
        following.map_err(ErrorPiperEngine::Onnx)?,
    ];
    DecoderPiper::from_fixed_sessions(sessions, windows).map_err(|_| ErrorPiperEngine::Model)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use std::num::NonZeroU8;
    use std::path::PathBuf;

    use super::{AcceleratorDaniela, OpenVinoDevice};

    fn config(device: OpenVinoDevice, cache: Option<&str>) -> serde_json::Value {
        let accelerator = AcceleratorDaniela {
            library: PathBuf::from("/plugin.so"),
            device,
            cache: cache.map(PathBuf::from),
            on_fallback: || {},
        };
        let text = accelerator.load_config(NonZeroU8::MIN).unwrap();
        serde_json::from_slice(text.to_bytes()).unwrap()
    }

    #[test]
    fn processor_uses_one_stream_a_thread_limit_and_a_quoted_cache_path() {
        let config = config(OpenVinoDevice::Cpu, Some("/a \"b\""));
        assert_eq!(config["CPU"]["PERFORMANCE_HINT"], "LATENCY");
        assert_eq!(config["CPU"]["NUM_STREAMS"], "1");
        assert_eq!(config["CPU"]["INFERENCE_NUM_THREADS"], "1");
        assert_eq!(config["CPU"]["CACHE_DIR"], "/a \"b\"");
        assert_eq!(config["CPU"]["CACHE_MODE"], "OPTIMIZE_SPEED");
    }

    #[test]
    fn other_devices_have_no_processor_threads() {
        let config = config(OpenVinoDevice::Gpu, None);
        assert_eq!(config["GPU"]["NUM_STREAMS"], "1");
        assert!(config["GPU"].get("INFERENCE_NUM_THREADS").is_none());
        assert!(config["GPU"].get("CACHE_DIR").is_none());
    }
}
