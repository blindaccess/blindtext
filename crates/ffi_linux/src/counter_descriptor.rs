//! Reading of the counter that `eventfd` and `timerfd` share.

use std::os::fd::OwnedFd;

use rustix::io::Errno;

/// Takes what the counter has. Returns `false` if there was nothing.
///
/// # Errors
/// System errors other than `EAGAIN` and `EINTR`.
pub(crate) fn take_counter(descriptor: &OwnedFd) -> rustix::io::Result<bool> {
    let mut counter = [0_u8; 8];
    loop {
        match rustix::io::read(descriptor, &mut counter) {
            Ok(_) => return Ok(true),
            Err(Errno::AGAIN) => return Ok(false),
            Err(Errno::INTR) => {}
            Err(error) => return Err(error),
        }
    }
}
