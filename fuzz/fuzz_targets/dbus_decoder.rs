#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/infrastructure_dbus/tests/common/traversal.rs"]
mod traversal;

// Keep coverage on the same decoder entry points as the native robustness suite.
fuzz_target!(|data: &[u8]| {
    traversal::exercise_decoder(data);
});
