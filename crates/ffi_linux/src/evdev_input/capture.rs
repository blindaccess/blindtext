//! The exclusive capture of an input device.

use std::os::fd::{AsFd, BorrowedFd};

use super::{
    CapabilitiesInput, DeviceInput, ErrorReadingInput, EventInputRaw, StateKeysInput, set_capture,
};

/// Exclusive capture that owns the device and its descriptor.
///
/// `Drop` attempts `EVIOCGRAB(0)` and then closes the descriptor even if the ioctl fails. To
/// observe the release error, `release_resource` must be used. As with `OwnedFd`, externally duplicating the
/// descriptor or leaking this guard with `mem::forget` falls outside the RAII closing guarantee.
#[derive(Debug)]
pub struct CaptureInput {
    pub(super) device: DeviceInput,
    pub(super) captured_item: bool,
}

impl CaptureInput {
    /// Reads raw events with the same contract as `DeviceInput::read_from`.
    ///
    /// # Errors
    /// Returns read failures without converting or hiding them.
    pub fn read_from(
        &mut self,
        destination: &mut [EventInputRaw],
    ) -> Result<usize, ErrorReadingInput> {
        self.device.read_from(destination)
    }

    /// Selects the monotonic clock for the captured opening.
    ///
    /// # Errors
    /// Returns the `Errno` of `EVIOCSCLOCKID`.
    pub fn set_clock_monotonic(&self) -> rustix::io::Result<()> {
        self.device.set_clock_monotonic()
    }

    /// Synchronizes the keys with the effects of [`DeviceInput::synchronize_state_keys`].
    ///
    /// Purges pending `EV_KEY` events of this opening even with capture active. It is a control
    /// operation; it does not replace the safe initial handover.
    ///
    /// # Errors
    /// Preserves the ioctl `Errno`; a failure leaves the state unknown.
    pub fn synchronize_state_keys(&self) -> rustix::io::Result<StateKeysInput> {
        self.device.synchronize_state_keys()
    }

    /// Capabilities queried when opening the captured device.
    #[must_use]
    pub const fn capabilities(&self) -> &CapabilitiesInput {
        self.device.capabilities()
    }

    /// Releases the capture and keeps the descriptor, to read what came before the release.
    ///
    /// # Errors
    /// Returns the original error of `EVIOCGRAB(0)`, and then the device is still captured.
    pub fn let_go(&mut self) -> rustix::io::Result<()> {
        set_capture(&self.device.descriptor, false)?;
        self.captured_item = false;
        Ok(())
    }

    /// Explicitly releases the capture and closes the guard's descriptor.
    ///
    /// # Errors
    /// Returns the original error of `EVIOCGRAB(0)`. In that case `Drop` tries the release again
    /// before closing; it never returns an open FD.
    pub fn release_resource(mut self) -> rustix::io::Result<()> {
        self.let_go()
    }
}

impl AsFd for CaptureInput {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.device.as_fd()
    }
}

impl Drop for CaptureInput {
    fn drop(&mut self) {
        if self.captured_item {
            let _ = set_capture(&self.device.descriptor, false);
        }
        // The `DeviceInput` field and its OwnedFd are destroyed even if the ioctl failed;
        // the descriptor is neither transferred nor forgotten.
    }
}
