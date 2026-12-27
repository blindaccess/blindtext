//! Accelerator kernel modules, seen as directories under `/sys/module`.

use std::path::Path;

/// Which accelerator drivers the running kernel has loaded or built in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KernelModules {
    /// Intel NPU driver.
    pub intel_vpu: bool,
    /// AMD XDNA NPU driver.
    pub amdxdna: bool,
    /// NVIDIA proprietary or open GPU driver.
    pub nvidia: bool,
}

/// Reads the accelerator modules under `root`.
#[must_use]
pub fn detect_modules(root: &Path) -> KernelModules {
    let modules = root.join("sys/module");
    let loaded = |name: &str| modules.join(name).is_dir();
    KernelModules {
        intel_vpu: loaded("intel_vpu"),
        amdxdna: loaded("amdxdna"),
        nvidia: loaded("nvidia"),
    }
}

#[cfg(test)]
mod test_suite {
    use super::{KernelModules, detect_modules};
    use crate::test_tree::TestTree;

    #[test]
    fn reports_only_the_loaded_modules() {
        let tree = TestTree::new("modules");
        tree.write("sys/module/intel_vpu/refcnt", "0\n");
        tree.write("sys/module/i915/refcnt", "3\n");
        assert_eq!(
            detect_modules(tree.root()),
            KernelModules {
                intel_vpu: true,
                amdxdna: false,
                nvidia: false,
            }
        );
    }
}
