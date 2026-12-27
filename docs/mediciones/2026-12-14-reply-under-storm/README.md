# A request's reply under a storm of signals (f02.040)

`crates/infrastructure_atspi/tests/reply_under_storm.rs` runs the bus
loop against a local socket with the reader's production callback,
`EmitterEvents::publish_value`, and a core that drains the event ring.
The test sends a ping through the loop, reads the call, and times the
reply from its write until the client collects it. Meanwhile a second
thread writes `ChildrenChanged` signals, which have low priority, in
bursts of 16. The storm runs in four modes:

- none;
- paced at 20,000 signals per second;
- paced at 200,000 signals per second;
- unpaced flood, as fast as the socket takes them.

Each series has 2,000 replies.

The change ([decision 0107](../../decisiones/0107-la-respuesta-se-avisa-al-despacharla.md))
makes `drain_contents` announce a reply as soon as it is dispatched.
Before, the reply waited for every message of the same read.

## Setup

- VM 201 at the reference allocation: `cores: 4`, `cpulimit: 2`,
  `affinity: 0-7`, checked with `qm config 201` and restored to
  `cores: 8`, `cpulimit: 0` afterwards.
- Debian 13, rustc 1.100.1, release test binaries:
  - before: commit `ecf1c832`, sha256 `71661889…`;
  - after: the change, sha256 `1518ea65…`.
- Three alternating runs of each binary with `BLINDTEXT_MEASURE_STORM=1`.
  Raw output.

## Results

- No storm: p50 9.0 to 10.8 µs, p99 13.5 to 15.4 µs, before and after.
- 20,000 signals/s:
  - before: p99 22.9 to 24.2 µs;
  - after: p99 17.4 to 23.3 µs.
  - p50 stayed between 9.5 and 11.4 µs.
- 200,000 signals/s:
  - before: p99 24.7 to 26.3 µs;
  - after: p99 21.2 to 22.9 µs.
  - p50 stayed between 11.3 and 12.3 µs.
- Unpaced flood, about 1.8 to 2.0 million signals/s:
  - p50 0.77 to 0.96 ms;
  - p99 9 to 28 ms, before and after.

A paced storm of 200,000 signals per second leaves the median reply
where it was. At p99 it adds about 7 to 10 µs, and the change trims
about 3 µs of that. The largest event volume recorded from a real
provider, LibreOffice Calc with 6,673 events in one run
(event properties),
is far below that rate.

The unpaced flood is faster than the loop can filter. It fills the
socket buffer, and the reply queues behind what is already there. A
stream socket delivers in order, so the reader cannot move the reply
ahead of bytes it has not read yet. That limit is recorded in the
decision.

This credits `f02.040`.
