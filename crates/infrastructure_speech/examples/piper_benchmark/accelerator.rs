//! Chooses the `OpenVINO` device of a run.

use std::ffi::{OsStr, OsString};

#[cfg(target_os = "linux")]
pub(super) use infrastructure_speech::AcceleratorDaniela;
#[cfg(target_os = "linux")]
use infrastructure_speech::OpenVinoDevice;
#[cfg(not(target_os = "linux"))]
use infrastructure_speech::piper::{ConfigurationPiper, DecoderPiper, EncoderPiper};

/// `OpenVINO` only runs on Linux, so elsewhere this value cannot exist.
#[cfg(not(target_os = "linux"))]
pub(super) enum AcceleratorDaniela {}

#[cfg(not(target_os = "linux"))]
impl AcceleratorDaniela {
    /// Matches the call that Linux makes.
    pub(super) fn apply(
        &self,
        _environment: &mut ffi_onnxruntime::EnvironmentOnnx<'_>,
        _threads: std::num::NonZeroU8,
    ) -> Result<(), ffi_onnxruntime::ErrorOnnx> {
        match *self {}
    }

    /// Matches the call that Linux makes.
    pub(super) fn open<'model>(
        &self,
        _environment: &'model ffi_onnxruntime::EnvironmentOnnx<'_>,
        _models: (&'model [u8], &'model [u8]),
        _configuration: &'model ConfigurationPiper,
        _margin: usize,
    ) -> Result<(EncoderPiper<'model>, DecoderPiper<'model>), ffi_onnxruntime::ErrorOnnx> {
        match *self {}
    }
}

/// Reads the `OpenVINO` device and its plugin, which come last; none if the device is unknown.
pub(super) fn read_accelerator(
    options: &[OsString],
) -> Option<(Option<AcceleratorDaniela>, &[OsString])> {
    let [remainder @ .., selection_option, device, library] = options else {
        return Some((None, options));
    };
    if selection_option != "--openvino" {
        return Some((None, options));
    }
    build_accelerator(device, library).map(|accelerator| (Some(accelerator), remainder))
}

/// Names the device that the reader's preference would use.
#[cfg(target_os = "linux")]
fn build_accelerator(device: &OsStr, library: &OsStr) -> Option<AcceleratorDaniela> {
    let device = match device.to_str() {
        Some("cpu") => OpenVinoDevice::Cpu,
        Some("gpu") => OpenVinoDevice::Gpu,
        Some("npu") => OpenVinoDevice::Npu,
        _ => return None,
    };
    Some(AcceleratorDaniela {
        library: library.into(),
        device,
        cache: None,
        on_fallback: || {},
    })
}

/// Refuses the option where there is no `OpenVINO`.
#[cfg(not(target_os = "linux"))]
fn build_accelerator(_device: &OsStr, _library: &OsStr) -> Option<AcceleratorDaniela> {
    None
}
