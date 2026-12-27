//! Finds the performance cores of a hybrid processor.

use std::fs;
use std::path::Path;

/// Kernel directory that describes the processors.
pub(super) const DEVICES: &str = "/sys/devices";

/// CPUs with the highest performance, or `None` when every core is alike or unknown.
///
/// Intel publishes the list of its performance cores. Other processors publish a relative
/// capacity for each CPU.
pub(super) fn performance_cpus(devices: &Path) -> Option<Vec<u32>> {
    if let Ok(list) = fs::read_to_string(devices.join("cpu_core/cpus")) {
        return parse_cpu_list(&list).filter(|cpus| !cpus.is_empty());
    }
    let capacities = read_capacities(&devices.join("system/cpu"));
    let highest = capacities.iter().map(|(_, capacity)| *capacity).max()?;
    let fastest: Vec<u32> = capacities
        .iter()
        .filter(|(_, capacity)| *capacity == highest)
        .map(|(cpu, _)| *cpu)
        .collect();
    (fastest.len() < capacities.len()).then_some(fastest)
}

// Read the capacity of each numbered CPU directory.
fn read_capacities(directory: &Path) -> Vec<(u32, u32)> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let cpu = entry
                .file_name()
                .to_str()?
                .strip_prefix("cpu")?
                .parse()
                .ok()?;
            let capacity = fs::read_to_string(entry.path().join("cpu_capacity")).ok()?;
            Some((cpu, capacity.trim().parse().ok()?))
        })
        .collect()
}

// Expand a kernel list such as "0-3,8". A malformed list is rejected whole.
fn parse_cpu_list(text: &str) -> Option<Vec<u32>> {
    let mut cpus = Vec::new();
    for part in text.trim().split(',').filter(|part| !part.is_empty()) {
        let (start, end) = part.split_once('-').unwrap_or((part, part));
        let (start, end): (u32, u32) = (start.parse().ok()?, end.parse().ok()?);
        if end < start || end > 4096 {
            return None;
        }
        cpus.extend(start..=end);
    }
    Some(cpus)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use std::fs;

    use super::{parse_cpu_list, performance_cpus};

    struct Devices(tempfile::TempDir);

    impl Devices {
        fn new(files: &[(&str, &str)]) -> Self {
            let root = tempfile::tempdir().unwrap();
            for (path, text) in files {
                let path = root.path().join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
            Self(root)
        }
    }

    #[test]
    fn expands_kernel_lists_and_rejects_damaged_ones() {
        assert_eq!(parse_cpu_list("0-2,8\n"), Some(vec![0, 1, 2, 8]));
        assert_eq!(parse_cpu_list("3-1"), None);
        assert_eq!(parse_cpu_list("0-x"), None);
    }

    #[test]
    fn reads_the_performance_cores_of_a_hybrid_processor() {
        let devices = Devices::new(&[("cpu_core/cpus", "0-3\n")]);
        assert_eq!(performance_cpus(devices.0.path()), Some(vec![0, 1, 2, 3]));
    }

    #[test]
    fn compares_capacities_and_ignores_equal_cores() {
        let hybrid = Devices::new(&[
            ("system/cpu/cpu0/cpu_capacity", "1024"),
            ("system/cpu/cpu1/cpu_capacity", "446"),
        ]);
        assert_eq!(performance_cpus(hybrid.0.path()), Some(vec![0]));
        let equal = Devices::new(&[
            ("system/cpu/cpu0/cpu_capacity", "1024"),
            ("system/cpu/cpu1/cpu_capacity", "1024"),
        ]);
        assert_eq!(performance_cpus(equal.0.path()), None);
    }
}
