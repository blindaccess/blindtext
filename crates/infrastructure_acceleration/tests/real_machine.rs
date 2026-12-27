//! Detects the hardware of the machine that runs the tests and prints the inventory.

#![allow(clippy::unwrap_used)]

#[cfg(target_os = "linux")]
#[test]
fn detects_this_machine() {
    let inventory = infrastructure_acceleration::detect().unwrap();
    eprintln!("hardware {inventory:#?}");
    assert!(inventory.cpu.performance_cpus > 0);
}
