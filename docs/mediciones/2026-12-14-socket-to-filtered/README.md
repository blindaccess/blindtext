# Stage E1: readable socket to filtered event (f02.038)

`crates/infrastructure_atspi/tests/socket_to_filtered.rs` runs the bus
loop against a local socket with the reader's production callback:
`EmitterEvents::publish_value` filters the event, copies it and
publishes it to the core ring. The first mark is taken just before the
test writes a recorded provider event into the socket. On a Unix
stream the data is readable when that write returns, so the
measurement also includes the write call itself. The second mark is
taken on `hilo_bus` right after `publish_value` returns. Every event
was checked to reach the core receiver.

The recorded events are the GTK4, Firefox and Chromium focus messages
from `crates/infrastructure_dbus/tests/recorded/`. Each series has
5,000 events with a 0.5 ms pause between them.

## Setup

- VM 201 at the reference allocation: `cores: 4`, `cpulimit: 2`,
  `affinity: 0-7`, checked with `qm config 201` before the runs and
  restored to `cores: 8`, `cpulimit: 0` afterwards.
- Debian 13, kernel 7.3.4+deb13-cloud-amd64, rustc 1.100.1, release
  build of commit `4db79381` plus this test.
- Command: `BLINDTEXT_MEASURE_E1=1 cargo test --release -p
  infrastructure_atspi --test socket_to_filtered -- --nocapture`,
  three times. Raw output.

## Results

- GTK4: p50 53.2 to 54.4 µs, p99 78.7 to 136.4 µs.
- Firefox: p50 23.4 to 48.6 µs, p99 69.2 to 128.2 µs.
- Chromium: p50 23.0 to 52.0 µs, p99 77.5 to 129.9 µs.

The p50 values fall into two groups, about 23 µs and about 53 µs, and
the group changes between runs. Most of the interval is the wakeup of
`hilo_bus` from `epoll`, which
[the wakeup comparison](../2026-12-14-recv-thread/README.md) measured
at about 50 µs at p50 under the same allocation. Filtering costs
about 150 ns per event
([discard cost](../2026-12-14-discard-cost/README.md)).

The highest p99 across the nine series was 136.4 µs. That is within
the 200 µs E1 budget of [latency.md](../../plan/latencia.md). This
credits `f02.038`.
