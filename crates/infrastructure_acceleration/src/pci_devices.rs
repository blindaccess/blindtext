//! Graphics cards from `/sys/class/drm` and accelerators from `/sys/class/accel`.

use std::fs;
use std::path::Path;

/// Who made a device, from its PCI vendor identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vendor {
    Intel,
    Amd,
    Nvidia,
    Other(u16),
}

impl Vendor {
    // Maps the PCI vendor identifier to a known maker.
    fn from_identifier(identifier: u16) -> Self {
        match identifier {
            0x8086 => Self::Intel,
            0x1002 | 0x1022 => Self::Amd,
            0x10de => Self::Nvidia,
            other => Self::Other(other),
        }
    }
}

/// One device node with its maker, model and kernel driver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceNode {
    /// Node name, such as `card0` or `accel0`.
    pub node: String,
    pub vendor: Vendor,
    pub device_id: u16,
    /// Bound kernel driver, absent when no driver claimed the device.
    pub driver: Option<String>,
}

/// Lists the graphics cards under `root`, skipping the connector entries such as `card0-HDMI-A-1`.
#[must_use]
pub fn detect_gpus(root: &Path) -> Vec<DeviceNode> {
    nodes(&root.join("sys/class/drm"), "card")
}

/// Lists the compute accelerators under `root`, such as Intel NPUs and AMD XDNA.
#[must_use]
pub fn detect_accelerators(root: &Path) -> Vec<DeviceNode> {
    nodes(&root.join("sys/class/accel"), "accel")
}

// Reads every `<prefix><number>` node of a device class, sorted by name.
fn nodes(class: &Path, prefix: &str) -> Vec<DeviceNode> {
    let Ok(entries) = fs::read_dir(class) else {
        return Vec::new();
    };
    let mut found: Vec<DeviceNode> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let node = entry.file_name().into_string().ok()?;
            let number = node.strip_prefix(prefix)?;
            if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            device_node(&class.join(&node), node)
        })
        .collect();
    found.sort_by(|a, b| a.node.cmp(&b.node));
    found
}

// Reads the vendor, model and driver of one node; `None` without a readable PCI identity.
fn device_node(path: &Path, node: String) -> Option<DeviceNode> {
    let device = path.join("device");
    let vendor = hexadecimal(&device.join("vendor"))?;
    let device_id = hexadecimal(&device.join("device"))?;
    let driver = fs::read_link(device.join("driver"))
        .ok()
        .and_then(|target| target.file_name()?.to_str().map(str::to_owned));
    Some(DeviceNode {
        node,
        vendor: Vendor::from_identifier(vendor),
        device_id,
        driver,
    })
}

// Parses a sysfs identifier such as `0x8086`.
fn hexadecimal(path: &Path) -> Option<u16> {
    let text = fs::read_to_string(path).ok()?;
    u16::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok()
}

#[cfg(test)]
mod test_suite {
    use super::{DeviceNode, Vendor, detect_accelerators, detect_gpus};
    use crate::test_tree::TestTree;

    // Writes a node with its PCI identity and the driver link.
    fn node(tree: &TestTree, class: &str, node: &str, ids: (&str, &str), driver: Option<&str>) {
        let device = format!("sys/class/{class}/{node}/device");
        tree.write(&format!("{device}/vendor"), ids.0);
        tree.write(&format!("{device}/device"), ids.1);
        if let Some(driver) = driver {
            tree.link(
                &format!("{device}/driver"),
                &format!("/sys/bus/pci/drivers/{driver}"),
            );
        }
    }

    #[test]
    fn lists_cards_and_skips_connectors() {
        let tree = TestTree::new("drm");
        node(
            &tree,
            "drm",
            "card1",
            ("0x10de\n", "0x2684\n"),
            Some("nvidia"),
        );
        node(
            &tree,
            "drm",
            "card0",
            ("0x8086\n", "0x46a6\n"),
            Some("i915"),
        );
        tree.write("sys/class/drm/card0-HDMI-A-1/status", "connected\n");
        tree.write("sys/class/drm/renderD128/dev", "226:128\n");
        let gpus = detect_gpus(tree.root());
        assert_eq!(
            gpus,
            vec![
                DeviceNode {
                    node: "card0".into(),
                    vendor: Vendor::Intel,
                    device_id: 0x46a6,
                    driver: Some("i915".into()),
                },
                DeviceNode {
                    node: "card1".into(),
                    vendor: Vendor::Nvidia,
                    device_id: 0x2684,
                    driver: Some("nvidia".into()),
                },
            ]
        );
    }

    #[test]
    fn lists_accelerators_and_tolerates_missing_class() {
        let tree = TestTree::new("accel");
        assert_eq!(detect_accelerators(tree.root()), Vec::new());
        node(&tree, "accel", "accel0", ("0x1022\n", "0x1502\n"), None);
        let accelerators = detect_accelerators(tree.root());
        assert_eq!(accelerators.len(), 1);
        assert_eq!(accelerators[0].vendor, Vendor::Amd);
        assert_eq!(accelerators[0].driver, None);
    }
}
