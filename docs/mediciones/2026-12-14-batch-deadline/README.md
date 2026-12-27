# Focus batch deadline per application

Date: 2026-12-14. Debian VM 201 with 8 cores and no CPU limit. The
deadline does not depend on the CPU allocation.

The focus batch deadline adapts to each application
(`crates/infrastructure_atspi/src/deadline_adaptive.rs`). Each
application keeps its last 32 batch durations. With 32 samples the
largest one is a conservative estimate of the 99th percentile. The
next deadline is twice that value, between a floor of 20 ms and a
ceiling of 250 ms. An application without history gets the ceiling.
A batch that expires is recorded as the deadline it had, so a slow
application keeps or raises its deadline.

`blindtext diagnostico arbol --simular-foco N` now prints the deadline
of each batch as `plazo_us`. `scripts/atspi-tree-tests.sh` ran it in
the headless GNOME session.

- GTK3, GTK4 and Qt: 18 batches. GNOME Shell took 68 to
  307 µs and the GTK3 dialog 54 to 83 µs. GTK4 and Qt exposed no
  focusable object in the mirror, so they had no batch.
- Firefox: 32 batches. Firefox took 78 µs to 1.6 ms and
  GNOME Shell 67 to 191 µs.

In both runs the first batch of each application had 250 ms and every
later one 20 ms. No batch expired. A hung application now costs 20 ms
at focus time instead of 250 ms once it has history. The unit tests of
`deadline_adaptive.rs` and `application_latency.rs` cover the expired
and slow cases. This credits `f06.034`.
