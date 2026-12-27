# The keyboard grab is released on every signal

The reader in production does not grab a keyboard: the passive Linux
cutoff only reads evdev. The grab exists in `ffi_linux::DeviceInput`
for the evdev fallback, and `SignalsTermination` takes HUP, INT, QUIT
and TERM through `signalfd` on the owning thread, so the loop can drop
the grab before exiting.

`crates/end_to_end_tests/examples/signals_capture.rs` creates its own
`uinput` keyboard. For each of HUP, INT, QUIT, TERM and KILL it:

1. starts a child that grabs the device with `EVIOCGRAB` and waits on
   `signalfd`;
2. checks that a second grab fails with `EBUSY`, so the first grab is
   exclusive;
3. sends the signal, and checks a clean exit for the first four and
   death by signal 9 for KILL;
4. grabs the device again, which only works if the child released it.
   For KILL, the kernel releases it when it closes the descriptor.

On 2026-12-15 the probe passed all five signals on VM 201, on commit
`eb89e744`. It ran with the Debian 6.12.116 kernel, booted once
because the cloud kernel has no `uinput`, and the VM then went back to
its default kernel. Run.

This credits `f08.040`.
