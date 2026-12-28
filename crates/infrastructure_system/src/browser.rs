//! Check for a local browser without reading arguments, URLs or environment variables.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// Goes over every process, so it is not for a thread in a hurry. Ignores inaccessible or exiting
/// processes.
#[must_use]
pub fn chromium_running() -> bool {
    let Ok(owner) = fs::metadata("/proc/self") else {
        return false;
    };
    let Ok(entries) = fs::read_dir("/proc") else {
        return false;
    };
    entries
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .as_encoded_bytes()
                .iter()
                .all(u8::is_ascii_digit)
        })
        .any(|entry| browser_owned_by(&entry.path(), owner.uid()))
}

// Match the executable name of a process owned by this user.
fn browser_owned_by(process: &Path, uid: u32) -> bool {
    let executable = process.join("exe");
    if !fs::symlink_metadata(&executable).is_ok_and(|entry| entry.uid() == uid) {
        return false;
    }
    fs::read_link(executable).is_ok_and(|path| {
        matches!(
            path.file_name().and_then(|name| name.to_str()),
            Some("chrome" | "chromium")
        )
    })
}
