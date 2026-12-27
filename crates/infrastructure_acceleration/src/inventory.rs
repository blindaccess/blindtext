//! The whole hardware inventory the selection bench starts from.

use std::ffi::CStr;
use std::io;
use std::path::Path;

use crate::cpu::{CpuFeatures, detect_cpu};
use crate::kernel_modules::{KernelModules, detect_modules};
use crate::libraries::{Runtime, detect_libraries};
use crate::pci_devices::{DeviceNode, detect_accelerators, detect_gpus};

/// Processor, devices, drivers and runtimes found on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HardwareInventory {
    pub cpu: CpuFeatures,
    pub gpus: Vec<DeviceNode>,
    pub accelerators: Vec<DeviceNode>,
    pub modules: KernelModules,
    pub runtimes: Vec<Runtime>,
}

/// Reads the inventory from the files under `root`, asking `available` about each runtime.
///
/// # Errors
/// `/proc/cpuinfo` cannot be read.
pub fn detect_under(
    root: &Path,
    available: impl Fn(&CStr) -> bool,
) -> io::Result<HardwareInventory> {
    Ok(HardwareInventory {
        cpu: detect_cpu(root)?,
        gpus: detect_gpus(root),
        accelerators: detect_accelerators(root),
        modules: detect_modules(root),
        runtimes: detect_libraries(available),
    })
}

/// Reads the inventory of the running machine, probing runtimes with `dlopen`.
///
/// # Errors
/// `/proc/cpuinfo` cannot be read.
#[cfg(target_os = "linux")]
pub fn detect() -> io::Result<HardwareInventory> {
    detect_under(Path::new("/"), ffi_linux::shared_library_available)
}
