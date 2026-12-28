//! Sends a key of a virtual keyboard without waiting for ever.

use std::error::Error;

use ffi_linux::{
    InterestSocket, KeyboardVirtual, ResultEmptyingVirtual, StateKeyVirtual, wait_socket,
};

#[path = "retry_until.rs"]
mod retry_until;
use retry_until::{ROOM, empty_in_time};

pub(crate) fn transmit_message(
    keyboard: &mut KeyboardVirtual,
    source_code: u16,
    current_status: StateKeyVirtual,
) -> Result<(), Box<dyn Error>> {
    keyboard.enqueue_key(source_code, current_status)?;
    empty_in_time(
        keyboard,
        ROOM,
        |keyboard| Ok(keyboard.empty_pending()? == ResultEmptyingVirtual::CompleteItem),
        |keyboard, limit| Ok(wait_socket(&*keyboard, InterestSocket::Writing, limit)?),
    )
}
