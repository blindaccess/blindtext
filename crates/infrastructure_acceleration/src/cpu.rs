//! Processor features and hybrid core types, read from `/proc/cpuinfo` and `/sys/devices`.

use std::fs;
use std::io;
use std::path::Path;

/// An instruction set that speeds up inference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstructionSet {
    Avx2,
    Avx512,
    /// VNNI in its AVX-512 form or in the AVX form of hybrid processors.
    Vnni,
    Amx,
}

// Each instruction set with the `/proc/cpuinfo` flags that announce it.
const FLAGS: [(InstructionSet, &[&str]); 4] = [
    (InstructionSet::Avx2, &["avx2"]),
    (InstructionSet::Avx512, &["avx512f"]),
    (InstructionSet::Vnni, &["avx512_vnni", "avx_vnni"]),
    (InstructionSet::Amx, &["amx_tile"]),
];

/// Inference-relevant instruction sets and how many logical CPUs each core type has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CpuFeatures {
    pub instruction_sets: Vec<InstructionSet>,
    /// Logical CPUs on performance cores; every CPU when the processor is not hybrid.
    pub performance_cpus: usize,
    /// Logical CPUs on efficiency cores; zero when the processor is not hybrid.
    pub efficiency_cpus: usize,
}

impl CpuFeatures {
    /// Whether the processor announces `set`.
    #[must_use]
    pub fn has(&self, set: InstructionSet) -> bool {
        self.instruction_sets.contains(&set)
    }
}

/// Reads the features of the first processor and the core types under `root`.
///
/// # Errors
/// `/proc/cpuinfo` cannot be read.
pub fn detect_cpu(root: &Path) -> io::Result<CpuFeatures> {
    let cpuinfo = fs::read_to_string(root.join("proc/cpuinfo"))?;
    let flags: Vec<&str> = cpuinfo
        .lines()
        .find_map(|line| line.strip_prefix("flags"))
        .and_then(|rest| rest.split_once(':'))
        .map_or_else(Vec::new, |(_, list)| list.split_whitespace().collect());
    let logical = cpuinfo
        .lines()
        .filter(|l| l.starts_with("processor"))
        .count();
    let devices = root.join("sys/devices");
    let performance = cpu_list_size(&devices.join("cpu_core/cpus"));
    let efficiency = cpu_list_size(&devices.join("cpu_atom/cpus"));
    // Without the hybrid PMU directories every CPU counts as a performance CPU.
    let (performance_cpus, efficiency_cpus) = match (performance, efficiency) {
        (Some(core), Some(atom)) => (core, atom),
        (Some(core), None) => (core, 0),
        _ => (logical, 0),
    };
    let instruction_sets = FLAGS
        .iter()
        .filter(|(_, names)| names.iter().any(|name| flags.contains(name)))
        .map(|(set, _)| *set)
        .collect();
    Ok(CpuFeatures {
        instruction_sets,
        performance_cpus,
        efficiency_cpus,
    })
}

// Counts the CPUs of a kernel CPU list such as `0-7,12`; `None` when the file is absent or its
// numbers make no sense.
fn cpu_list_size(path: &Path) -> Option<usize> {
    let contents = fs::read_to_string(path).ok()?;
    contents
        .trim()
        .split(',')
        .filter(|part| !part.is_empty())
        .map(|part| match part.split_once('-') {
            Some((first, last)) => last
                .parse::<usize>()
                .ok()?
                .checked_sub(first.parse::<usize>().ok()?)?
                .checked_add(1),
            None => part.parse::<usize>().ok().map(|_| 1),
        })
        .try_fold(0_usize, |total, size| total.checked_add(size?))
}

#[cfg(test)]
mod test_suite {
    use super::{CpuFeatures, InstructionSet, detect_cpu};
    use crate::test_tree::TestTree;

    const HYBRID: &str = "processor\t: 0\nflags\t\t: fpu avx2 avx_vnni\n\nprocessor\t: 1\n";
    const SERVER: &str = "processor\t: 0\nflags\t\t: avx2 avx512f avx512_vnni amx_tile\n";

    #[test]
    fn hybrid_processor_reports_both_core_types() {
        let tree = TestTree::new("hybrid");
        tree.write("proc/cpuinfo", HYBRID);
        tree.write("sys/devices/cpu_core/cpus", "0-7\n");
        tree.write("sys/devices/cpu_atom/cpus", "8-15,20\n");
        let cpu = detect_cpu(tree.root()).unwrap();
        assert_eq!(
            cpu,
            CpuFeatures {
                instruction_sets: vec![InstructionSet::Avx2, InstructionSet::Vnni],
                performance_cpus: 8,
                efficiency_cpus: 9,
            }
        );
    }

    #[test]
    fn plain_processor_counts_every_cpu_as_performance() {
        let tree = TestTree::new("server");
        tree.write("proc/cpuinfo", SERVER);
        let cpu = detect_cpu(tree.root()).unwrap();
        assert_eq!(cpu.instruction_sets.len(), 4);
        assert!(cpu.has(InstructionSet::Amx));
        assert_eq!((cpu.performance_cpus, cpu.efficiency_cpus), (1, 0));
    }

    // Each range fits, and all of them together do not.
    #[test]
    fn a_list_that_does_not_fit_is_not_counted() {
        let tree = TestTree::new("overflow");
        tree.write("proc/cpuinfo", HYBRID);
        let list = format!("0-{},{}\n", usize::MAX - 1, usize::MAX);
        tree.write("sys/devices/cpu_core/cpus", &list);
        let cpu = detect_cpu(tree.root()).unwrap();
        assert_eq!((cpu.performance_cpus, cpu.efficiency_cpus), (2, 0));
    }

    #[test]
    fn missing_cpuinfo_is_an_error() {
        let tree = TestTree::new("empty");
        assert!(detect_cpu(tree.root()).is_err());
    }
}
