//! Orders and questions to a live stream, from the control thread.

use std::ffi::{CStr, c_int};
use std::mem;

use super::StreamOutput;
use super::resources::Resources;
use super::types::{ErrorStream, ProcessAudio, StateOutput, TimeOutput};
use crate::linux::dictionary::{properties_awake_match, with_properties_awake};

impl<P: ProcessAudio> StreamOutput<P> {
    /// Gives an order to a live stream, with its lock taken.
    pub(super) fn order<T>(
        &self,
        work: impl FnOnce(&Resources<P>) -> Result<T, ErrorStream>,
    ) -> Result<T, ErrorStream> {
        if self.quarantine {
            return Err(ErrorStream::Obstacle);
        }
        if matches!(
            self.current_status(),
            StateOutput::ClosedItem | StateOutput::Error
        ) {
            return Err(ErrorStream::NoAvailable);
        }
        let r = self.resources.as_ref().ok_or(ErrorStream::NoAvailable)?;
        r.locked(|| {
            if r.is_available() {
                work(r)
            } else {
                Err(ErrorStream::NoAvailable)
            }
        })
    }

    /// Updates the processing request without links from the control thread. Does not guarantee
    /// processing without an available driver and does not change `set_active`. Success confirms
    /// only the local properties; it does not confirm propagation to the server nor audio activity
    /// or scheduling. It may allocate and block; do not use it in a callback.
    /// # Errors
    /// Rejects a closed, failed or quarantined stream, keeps negative `PipeWire` errors, and reports
    /// whether the local properties do not reflect the requested values.
    pub fn maintain_awake(&mut self, maintain: bool) -> Result<(), ErrorStream> {
        self.order(|r| {
            let mut applied = true;
            with_properties_awake(maintain, |dict| {
                // SAFETY: stream stays alive under lock; dict and its strings live during the
                // synchronous call. stream.c:1870 and properties.c:480 copy their values.
                let outcome = unsafe { (r.api.update_properties)(r.stream.as_ptr(), dict) };
                if outcome >= 0 {
                    applied = r.reflects_awake(maintain);
                }
                outcome
            })?;
            if applied {
                Ok(())
            } else {
                Err(ErrorStream::PropertyNoApplied)
            }
        })
    }

    /// Pause the stream or start it again. Its queues keep their contents. It can
    /// block, so it does not belong in the callback.
    /// # Errors
    /// The stream is closed or failed, or `PipeWire` rejects the change.
    pub fn set_active(&mut self, active: bool) -> Result<(), ErrorStream> {
        self.order(|r| {
            // SAFETY: stream alive under lock, signature from stream.h 1.6.11; no borrowed memory.
            let outcome = unsafe { (r.api.establish_active)(r.stream.as_ptr(), active) };
            if outcome < 0 {
                Err(ErrorStream::Operation(outcome))
            } else {
                Ok(())
            }
        })
    }

    /// Obtains a native snapshot from control; it may block and is not for a callback. These are
    /// raw graph values; they do not measure key-to-audio or physical latency.
    /// # Errors
    /// Rejects a closed, failed or quarantined stream; `PipeWire` may reject if it is not playing.
    pub fn time_elapsed(&mut self) -> Result<TimeOutput, ErrorStream> {
        self.order(|r| {
            read_time_with(|time_elapsed| {
                // SAFETY: stream alive under lock; struct initialized with the size and layout of
                // pw_time in stream.h 1.6.11, valid during the entire synchronous call.
                unsafe {
                    (r.api.get_time)(
                        r.stream.as_ptr(),
                        time_elapsed,
                        mem::size_of::<TimeOutput>(),
                    )
                }
            })
        })
    }
}

impl<P: ProcessAudio> Resources<P> {
    /// Whether the local properties have the requested values. It needs the lock.
    pub(super) fn reflects_awake(&self, maintain: bool) -> bool {
        // SAFETY: the stream remains alive under lock; the pointer is borrowed.
        let properties = unsafe { (self.api.get_properties)(self.stream.as_ptr()) };
        !properties.is_null()
            && properties_awake_match(maintain, |keycode, anticipated| {
                // SAFETY: properties is not null and stays alive under the same lock; the key is a
                // static C string.
                let value = unsafe { (self.api.fetch_property)(properties, keycode.as_ptr()) };
                // SAFETY: the native provider returns a borrowed C string valid until the next
                // modification; no modifications are made here.
                !value.is_null() && unsafe { CStr::from_ptr(value) } == anticipated
            })
    }
}

pub(super) fn read_time_with(
    read_from: impl FnOnce(&mut TimeOutput) -> c_int,
) -> Result<TimeOutput, ErrorStream> {
    let mut time_elapsed = TimeOutput::default();
    let outcome = read_from(&mut time_elapsed);
    if outcome < 0 {
        Err(ErrorStream::Operation(outcome))
    } else {
        Ok(time_elapsed)
    }
}
