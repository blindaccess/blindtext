//! The device of Daniela: the installed `OpenVINO` plugin, its cache and the fallback notice.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use domain::InferenceDevice;
use infrastructure_speech::{AcceleratorDaniela, OpenVinoDevice};

/// Plugin installed by `scripts/install-openvino.py`, relative to the home folder.
const PLUGIN: &str = ".local/lib/blindtext/openvino/libonnxruntime_providers_openvino_plugin.so";

/// The voice thread left the device, and the reader has not told the user yet.
static DEVICE_LEFT: AtomicBool = AtomicBool::new(false);

/// Take the news that Daniela left the requested device.
pub(in crate::screen_reader) fn take_device_left() -> bool {
    DEVICE_LEFT.swap(false, Ordering::Relaxed)
}

/// The accelerator that the preference asks for, or `None` for the processor.
pub(super) fn accelerator(device: InferenceDevice) -> Option<AcceleratorDaniela> {
    Some(AcceleratorDaniela {
        device: requested_device(device)?,
        library: crate::voice_places::home_path(PLUGIN),
        cache: cache_folder(),
        on_fallback: || DEVICE_LEFT.store(true, Ordering::Relaxed),
    })
}

// The device of `OpenVINO` for a preference, if it is not the usual processor.
const fn requested_device(device: InferenceDevice) -> Option<OpenVinoDevice> {
    match device {
        InferenceDevice::Processor => None,
        InferenceDevice::OpenVinoProcessor => Some(OpenVinoDevice::Cpu),
        InferenceDevice::OpenVinoGraphics => Some(OpenVinoDevice::Gpu),
        InferenceDevice::OpenVinoNeural => Some(OpenVinoDevice::Npu),
    }
}

// Compiled models are disposable, so they live in the cache folder of the user.
fn cache_folder() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| crate::voice_places::home_path(".cache"));
    let folder = base.join("blindtext/openvino");
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
}

#[cfg(test)]
mod test_suite {
    use domain::InferenceDevice;
    use infrastructure_speech::OpenVinoDevice;

    use super::requested_device as device;

    #[test]
    fn only_the_openvino_preferences_request_an_accelerator() {
        assert_eq!(device(InferenceDevice::Processor), None);
        assert_eq!(
            device(InferenceDevice::OpenVinoProcessor),
            Some(OpenVinoDevice::Cpu)
        );
        assert_eq!(
            device(InferenceDevice::OpenVinoGraphics),
            Some(OpenVinoDevice::Gpu)
        );
        assert_eq!(
            device(InferenceDevice::OpenVinoNeural),
            Some(OpenVinoDevice::Npu)
        );
    }
}
