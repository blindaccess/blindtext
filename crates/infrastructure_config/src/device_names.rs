//! File names of the inference devices.

use domain::InferenceDevice;

/// The device names, in the order of [`InferenceDevice::ALL`].
pub(crate) const NAMES_DEVICE: [&str; 4] = [
    device_name(InferenceDevice::ALL[0]),
    device_name(InferenceDevice::ALL[1]),
    device_name(InferenceDevice::ALL[2]),
    device_name(InferenceDevice::ALL[3]),
];

/// The file name of an inference device.
#[must_use]
pub const fn device_name(device: InferenceDevice) -> &'static str {
    match device {
        InferenceDevice::Processor => "cpu",
        InferenceDevice::OpenVinoProcessor => "openvino-cpu",
        InferenceDevice::OpenVinoGraphics => "openvino-gpu",
        InferenceDevice::OpenVinoNeural => "openvino-npu",
    }
}

/// The inference device of a name, or `None` if it does not exist.
#[must_use]
pub fn device_by_name(name: &str) -> Option<InferenceDevice> {
    InferenceDevice::ALL
        .into_iter()
        .find(|device| device_name(*device) == name)
}
