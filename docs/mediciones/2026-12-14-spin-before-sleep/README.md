# Busy wait before sleeping

Measured on 2026-12-14 on Debian VM 201 at the reference allocation:
four vCPUs, a CPU limit of 2, affinity 0-7, on an Intel Core i5-1240P.
The VM returned to eight cores and no limit afterwards.

`spinning_before_sleep_trades_cpu_for_wakeup` in
`crates/infrastructure_dbus/tests/wakeup_comparison.rs` sends one
recorded-size signal every 0.5 ms. One receiver blocks in `read`. The
other polls a nonblocking socket for up to 1 ms before it blocks, so it
never sleeps between events. The test reads each thread's CPU time from
`/proc/thread-self/schedstat`. Three runs.

- Blocked: p50 49 to 51 µs, p99 63 to 134 µs, 2 percent of a core.
- Spinning: p50 1.2 to 1.3 µs, p99 7.2 to 7.4 µs, 99 percent of a core.

## Decision

The loop does not busy wait. Spinning saves about 50 µs at p50 and up
to 125 µs at p99, under 1 percent of the 13 to 22 ms key-to-audio time
of the GTK3 Tab series. It costs a whole core for the window: covering
the 20 ms after each key at five keys per second keeps a tenth of a
core busy while typing, which matters on battery. On physical hardware
a deep C-state exit can cost more than a vCPU wakeup, so the comparison
is repeated with `f01.033`. This credits `f02.041`.
[Blocked thread against the loop](../2026-12-14-recv-thread/README.md).
