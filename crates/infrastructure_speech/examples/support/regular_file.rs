//! Reads the files that somebody names, without waiting for a pipe.

use std::io::{self, Read as _};
use std::path::Path;

/// The largest model takes about a hundred megabytes.
const LIMIT: u64 = 1 << 30;

/// Reads a regular file whole; anything else is an error at once.
pub(super) fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = ffi_linux::open_regular(path.as_ref())?;
    let read = file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if u64::try_from(read).is_ok_and(|read| read <= LIMIT) {
        Ok(bytes)
    } else {
        Err(io::ErrorKind::FileTooLarge.into())
    }
}
