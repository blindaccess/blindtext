//! Identity of a compositor whose file capabilities hide its executable.

use std::fs::{self, File};
use std::os::fd::AsRawFd;

use super::ErrorIdentityCompositor;

pub(super) const PRIVILEGED_COMPOSITOR: &str = "/usr/bin/kwin_wayland";
const PROCESS_NAME: &str = "kwin_wayland";
// Debian grants only CAP_SYS_NICE to this executable.
const CAPABILITY_SYS_NICE: u64 = 1 << 23;

// Require a capability that a process of the user cannot give itself.
pub(super) fn check_process(procedure: &File) -> Result<(), ErrorIdentityCompositor> {
    let status = read_entry(procedure, "status")?;
    let process_map = read_entry(procedure, "uid_map")?;
    let reader_map =
        fs::read_to_string("/proc/self/uid_map").map_err(ErrorIdentityCompositor::Process)?;
    if matches_compositor(&status) && same_namespace(&process_map, &reader_map) {
        Ok(())
    } else {
        Err(ErrorIdentityCompositor::NoAllowed)
    }
}

// Read through the open directory, so a reused PID cannot answer.
fn read_entry(procedure: &File, entry: &str) -> Result<String, ErrorIdentityCompositor> {
    fs::read_to_string(format!("/proc/self/fd/{}/{entry}", procedure.as_raw_fd()))
        .map_err(ErrorIdentityCompositor::Process)
}

// Compare the process name and its exact permitted capabilities.
fn matches_compositor(status: &str) -> bool {
    let field = |label: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(label))
            .map(str::trim)
    };
    let permitted = field("CapPrm:").and_then(|value| u64::from_str_radix(value, 16).ok());
    field("Name:") == Some(PROCESS_NAME) && permitted == Some(CAPABILITY_SYS_NICE)
}

// Reject capabilities obtained inside a private user namespace.
fn same_namespace(process_map: &str, reader_map: &str) -> bool {
    !process_map.trim().is_empty() && process_map == reader_map
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    const INITIAL_MAP: &str = "         0          0 4294967295\n";

    fn status(name: &str, permitted: &str) -> String {
        format!("Name:\t{name}\nUid:\t1000\t1000\t1000\t1000\nCapPrm:\t{permitted}\n")
    }

    #[test]
    fn accepts_only_the_exact_capability_and_name() {
        assert!(matches_compositor(&status(
            "kwin_wayland",
            "0000000000800000"
        )));
        assert!(!matches_compositor(&status(
            "kwin_wayland",
            "0000000000000000"
        )));
        assert!(!matches_compositor(&status(
            "kwin_wayland",
            "000001ffffffffff"
        )));
        assert!(!matches_compositor(&status("other", "0000000000800000")));
        assert!(!matches_compositor("Name:\tkwin_wayland\n"));
    }

    #[test]
    fn rejects_a_private_user_namespace() {
        assert!(same_namespace(INITIAL_MAP, INITIAL_MAP));
        assert!(!same_namespace(
            "      1000       1000          1\n",
            INITIAL_MAP
        ));
        assert!(!same_namespace("", ""));
    }

    #[test]
    fn rejects_the_test_process() {
        let procedure = File::open("/proc/self").unwrap();
        assert!(matches!(
            check_process(&procedure),
            Err(ErrorIdentityCompositor::NoAllowed)
        ));
    }
}
