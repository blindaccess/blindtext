# Socket drain per wakeup

Date: 2026-12-14. Debian VM 201, kernel 7.3.4, 8 cores without a CPU
limit. The count does not depend on CPU time, so the reference
allocation was not needed.

The loop tests in `crates/infrastructure_dbus/tests/local_loop.rs`
connect the loop to a local socket without a bus. A guard counts the
loop turns and each signal records the turn it arrived in. The
reception buffer has 4 KiB.

- Queued storm: 1,000 signals wait in the socket before the loop
  starts.
- Live storm: a thread writes 10,000 signals in 100 writes of 100 while
  the loop runs, faster than the loop reads them.

Before the change the loop read once per wakeup:

- Queued storm: 26 wakeups, about 38 signals per wakeup.
- Live storm: 257 wakeups, 38 signals per wakeup on average.

After the change the loop reads until `EAGAIN`, with at most 64 reads:

- Queued storm: 1 wakeup with all 1,000 signals.
- Live storm: 5 wakeups, 2,000 signals per wakeup on average.

Both tests fail on the previous loop and pass on the new one. Command:
`cargo test -p infrastructure_dbus --test local_loop -- --nocapture storm`.
This credits `f02.039`. [Decision](../../decisiones/0105-el-lazo-lee-hasta-eagain.md).
