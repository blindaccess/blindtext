# Blocked `recv` thread against the `epoll` loop

Measured on 2026-12-14 on Debian VM 201 at the reference allocation:
four vCPUs, a CPU limit of 2, affinity 0-7, on an Intel Core i5-1240P.
The VM returned to eight cores and no limit afterwards.

`crates/infrastructure_dbus/tests/wakeup_comparison.rs` sends one
recorded-size `StateChanged` signal every 0.5 ms over a local socket
and times the write until the receiver marks it:

- Loop: the real bus loop, asleep in `epoll_wait`, reads with
  `recvmsg`, checks the header and runs the signal callback.
- Blocked: a thread asleep in `read` on the socket checks the same
  message.

Each run has 5,000 samples per receiver. Run it with
`BLINDTEXT_MEASURE_WAKEUP=1 cargo test --release -p infrastructure_dbus
--test wakeup_comparison -- --nocapture`; without the variable the gate
runs 20 samples. Eight runs.

- p50: both about 50 µs in every run. Waking a sleeping vCPU dominates.
- p99: the median over the eight runs is 97 µs for the loop and 64 µs
  for the blocked thread. Both reach about 125 µs in some runs.

## Decision

The main socket stays on `epoll`. The blocked thread only gains about
30 µs at p99, which is 0.2 percent of the 13 to 22 ms key-to-audio
time of the GTK3 Tab series. In exchange it cannot also wait for the
client's commands and the deadline timer: writes and deadlines would
need a second thread and a handoff for every reply. The comparison is
repeated on physical hardware with `f01.033`, where a vCPU wakeup does
not hide the difference. This credits `f02.035`.
