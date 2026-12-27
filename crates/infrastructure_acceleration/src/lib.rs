//! Hardware detection and selection bank for inference.

#![forbid(unsafe_code)]

mod cpu;
mod inventory;
mod kernel_modules;
mod libraries;
mod pci_devices;
#[cfg(test)]
mod test_tree;

pub use cpu::{CpuFeatures, InstructionSet};
#[cfg(target_os = "linux")]
pub use inventory::detect;
pub use inventory::{HardwareInventory, detect_under};
pub use kernel_modules::KernelModules;
pub use libraries::{RUNTIME_LIBRARIES, Runtime};
pub use pci_devices::{DeviceNode, Vendor};
