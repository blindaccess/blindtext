//! Linux probe for double tap and virtual modifiers.

#[cfg(target_os = "linux")]
#[path = "keyboard_common/mod.rs"]
#[allow(dead_code)]
mod keyboard_common;

#[cfg(target_os = "linux")]
#[path = "keyboard_common/double_tap.rs"]
mod double_tap;

#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    const NOTIFY_SECOND_TOUCH_FAST: bool = false;
    use double_tap::{CodesKeyboard, execute};

    execute(
        Some(CodesKeyboard {
            caps: 66,
            escape: 9,
            letter: 38,
        }),
        NOTIFY_SECOND_TOUCH_FAST,
    )
}

#[cfg(not(target_os = "linux"))]
fn main() {}
