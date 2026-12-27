# Round trips against zbus

Measured on 2026-12-14 on Debian VM 201 at the reference allocation:
four vCPUs, a CPU limit of 2, affinity 0-7, on an Intel Core i5-1240P.
The VM returned to eight cores and no limit afterwards.

`ping_round_trips_against_zbus` in
`crates/infrastructure_dbus/tests/real_bus.rs` starts a private
dbus-daemon 1.16.6 and sends 20,000 sequential `Peer.Ping` calls to it
from three clients, in rotated order:

- Loop: this crate's bus loop on its own thread. The calling thread
  hands each request to the loop and waits for the reply, as the
  reader does.
- Direct: this crate writes and reads on the calling thread, with the
  test client of `real_bus.rs`.
- zbus: zbus 6.6.0 on its single-thread runtime (`zbus::block_on`),
  also on the calling thread (decision 0106).

Run it with `BLINDTEXT_MEASURE_ZBUS=1 cargo test --release -p
infrastructure_dbus --test real_bus ping_round -- --nocapture`;
without the variable the gate runs 50 pings. Six series.

- Direct: p50 19.4 to 19.5 µs, p99 25 to 31 µs, 48,300 to 49,400 round
  trips per second.
- zbus: p50 24.0 to 24.1 µs, p99 29 to 32 µs, 38,600 to 40,900 per
  second.
- Loop: p50 32.1 to 34.9 µs, p99 41 to 48 µs, 28,100 to 31,000 per
  second.

On the same thread this crate is about 4.6 µs faster than zbus at p50
and makes about 22 percent more round trips per second. The loop adds
about 15 µs per round trip: two handoffs between threads, the request
to the loop and the reply back. That cost belongs to the reader's
threading, not to the wire, and zbus would pay it as well behind a
dedicated bus thread. This credits `f02.032`.
[Decision d03](../../decisiones.md#d03-cliente-d-bus-propio).
