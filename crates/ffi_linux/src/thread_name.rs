//! Name of the calling thread, as shown by `/proc/<pid>/task/<tid>/comm` and `ps -L`.
//!
//! The kernel stores up to 15 bytes plus the terminator; a longer name does not fit. The operation
//! does not allocate memory nor block: it is used at mount time, on the thread to be named. It
//! serves the main thread, which does not go through `thread::Builder::name`.

use crate::Errno;

/// Bytes of the name the kernel stores, without the terminator.
pub const MAXIMUM_BYTES_NAME: usize = 15;

/// Sets `object_name` as the name of the calling thread. Threads it creates later inherit it at birth
/// and can change it with this same function.
///
/// # Errors
/// `EINVAL` if the name exceeds [`MAXIMUM_BYTES_NAME`] bytes or contains a null byte; the system
/// error if `prctl` fails for another reason.
pub fn name_a_thread(object_name: &str) -> Result<(), Errno> {
    let bytes = object_name.as_bytes();
    if bytes.len() > MAXIMUM_BYTES_NAME || bytes.contains(&0) {
        return Err(Errno::INVAL);
    }
    let mut buffer = [0_u8; MAXIMUM_BYTES_NAME + 1];
    buffer[..bytes.len()].copy_from_slice(bytes);
    let zero: libc::c_ulong = 0;
    // The argument of `prctl` is an `unsigned long` in the interface; the kernel treats it as a
    // pointer.
    let pointer = buffer.as_ptr() as libc::c_ulong;
    // SAFETY: `buffer` is a 16-byte zero-terminated array on the stack and stays alive during the
    // call; `PR_SET_NAME` copies up to 16 bytes from that pointer and does not retain it; unused
    // arguments are zero, as the `prctl` interface requires.
    let outcome = unsafe { libc::prctl(libc::PR_SET_NAME, pointer, zero, zero, zero) };
    if outcome == -1 {
        let source_code = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
        return Err(Errno::from_raw_os_error(source_code));
    }
    Ok(())
}
