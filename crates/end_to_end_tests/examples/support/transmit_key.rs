//! Sends a key of a virtual keyboard without waiting for ever.

use std::error::Error;
use std::time::{Duration, Instant};

use ffi_linux::{
    InterestSocket, KeyboardVirtual, ResultEmptyingVirtual, StateKeyVirtual, wait_socket,
};

#[path = "retry_until.rs"]
mod retry_until;
use retry_until::retry_until;

pub(crate) fn transmit_message(
    keyboard: &mut KeyboardVirtual,
    source_code: u16,
    current_status: StateKeyVirtual,
) -> Result<(), Box<dyn Error>> {
    keyboard.enqueue_key(source_code, current_status)?;
    // the device may have no room for a moment
    let limit = Instant::now() + Duration::from_secs(2);
    retry_until(limit, || {
        if keyboard.empty_pending()? == ResultEmptyingVirtual::CompleteItem {
            return Ok(true);
        }
        wait_socket(&*keyboard, InterestSocket::Writing, limit)?;
        Ok(false)
    })
}
