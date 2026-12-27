//! Nonblocking ALSA playback through an interleaved memory map.
#![allow(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![cfg(target_os = "linux")]

use std::ffi::{CStr, c_int, c_long, c_uint, c_ulong, c_void};
use std::num::NonZeroU32;
use std::ptr::NonNull;

use libloading::Library;
use thiserror::Error;

/// Failures at the ALSA boundary.
#[derive(Debug, Error)]
pub enum PcmError {
    #[error(transparent)]
    Library(#[from] libloading::Error),
    #[error("ALSA open failed ({0})")]
    Open(c_int),
    #[error("ALSA configuration failed ({0})")]
    Configure(c_int),
    #[error("ALSA transfer failed ({0})")]
    Transfer(c_long),
}

// Keep the symbols valid until the last call to close.
struct Api {
    open: unsafe extern "C" fn(*mut *mut c_void, *const std::ffi::c_char, c_int, c_int) -> c_int,
    configure:
        unsafe extern "C" fn(*mut c_void, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int,
    transfer: unsafe extern "C" fn(*mut c_void, *const c_void, c_ulong) -> c_long,
    prepare: unsafe extern "C" fn(*mut c_void) -> c_int,
    close: unsafe extern "C" fn(*mut c_void) -> c_int,
    _library: Library,
}

impl Api {
    // Resolve the playback ABI before opening a device.
    fn load() -> Result<Self, PcmError> {
        // SAFETY: System ALSA 1.x signatures match alsa/pcm.h. Self owns the library.
        unsafe {
            let library = Library::new("libasound.so.2")?;
            Ok(Self {
                open: *library.get(b"snd_pcm_open\0")?,
                configure: *library.get(b"snd_pcm_set_params\0")?,
                transfer: *library.get(b"snd_pcm_mmap_writei\0")?,
                prepare: *library.get(b"snd_pcm_prepare\0")?,
                close: *library.get(b"snd_pcm_close\0")?,
                _library: library,
            })
        }
    }
}

/// A thread-local playback handle for native signed stereo samples.
pub struct Pcm {
    api: Api,
    handle: NonNull<c_void>,
}

impl Pcm {
    /// Open a nonblocking playback device with a 20 ms buffer request.
    ///
    /// # Errors
    /// Returns the loading, open or configuration failure without changing access mode.
    pub fn open(device: &CStr, frequency: NonZeroU32) -> Result<Self, PcmError> {
        const PLAYBACK: c_int = 0;
        const NONBLOCK: c_int = 1;
        let api = Api::load()?;
        let mut raw = std::ptr::null_mut();
        // SAFETY: The output slot is writable and the device name lives through the call.
        let status = unsafe { (api.open)(&raw mut raw, device.as_ptr(), PLAYBACK, NONBLOCK) };
        if status < 0 {
            return Err(PcmError::Open(status));
        }

        // Own the handle before configuration so failures close it too.
        let handle = NonNull::new(raw).ok_or(PcmError::Open(status))?;
        let pcm = Self { api, handle };
        pcm.configure(frequency)?;
        Ok(pcm)
    }

    // Require the exact frame layout used by write.
    fn configure(&self, frequency: NonZeroU32) -> Result<(), PcmError> {
        const S16: c_int = if cfg!(target_endian = "little") { 2 } else { 3 };
        const MMAP_INTERLEAVED: c_int = 0;
        // SAFETY: Only open calls this on a live, unshared playback handle.
        let status = unsafe {
            (self.api.configure)(
                self.handle.as_ptr(),
                S16,
                MMAP_INTERLEAVED,
                2,
                frequency.get(),
                1,
                20_000,
            )
        };
        if status < 0 {
            return Err(PcmError::Configure(status));
        }
        Ok(())
    }

    /// Reset a stream after an underrun.
    ///
    /// # Errors
    /// Returns the ALSA status if the stream cannot be prepared again.
    pub fn prepare(&mut self) -> Result<(), PcmError> {
        // SAFETY: The handle remains open and this call has exclusive access.
        let status = unsafe { (self.api.prepare)(self.handle.as_ptr()) };
        if status < 0 {
            return Err(PcmError::Configure(status));
        }
        Ok(())
    }

    /// Return the number of stereo frames accepted in a single attempt.
    ///
    /// # Errors
    /// Preserves negative ALSA codes including EAGAIN and EPIPE for the caller.
    pub fn write(&mut self, frames: &[[i16; 2]]) -> Result<usize, PcmError> {
        if frames.is_empty() {
            return Ok(0);
        }
        // SAFETY: Each contiguous frame holds two native S16 samples. ALSA copies
        // at most frames.len() frames synchronously into its own mapped buffer.
        let count = unsafe {
            (self.api.transfer)(
                self.handle.as_ptr(),
                frames.as_ptr().cast(),
                frames.len() as c_ulong,
            )
        };
        usize::try_from(count).map_err(|_| PcmError::Transfer(count))
    }
}

impl Drop for Pcm {
    // Release the device before unloading its library.
    fn drop(&mut self) {
        // SAFETY: This owner closes the unique handle once while api is live.
        unsafe { (self.api.close)(self.handle.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const RATE: NonZeroU32 = NonZeroU32::new(48_000).unwrap();

    // Exercise the actual mmap plugin without requiring a sound card.
    #[test]
    fn writes_stereo_frames_to_null_pcm() -> Result<(), PcmError> {
        let mut pcm = Pcm::open(c"null", RATE)?;
        assert_eq!(pcm.write(&[])?, 0);
        for _ in 0..32 {
            assert_eq!(pcm.write(&[[123, -456]; 64])?, 64);
        }
        Ok(())
    }

    // Keep an unavailable device distinguishable from a short transfer.
    #[test]
    fn rejects_missing_pcm() {
        assert!(matches!(
            Pcm::open(c"blindtext_missing_pcm", RATE),
            Err(PcmError::Open(_))
        ));
    }
}
