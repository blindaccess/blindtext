# First PCM at the user's speech rate (f10.024)

The first PCM probe (`crates/end_to_end_tests/examples/first_pcm.rs`)
now reads `BLINDTEXT_FIRST_PCM_SPEED`, in words per minute, and queues
that eSpeak rate before the first order. The protocol is the one of
[2026-11-13](../2026-11-13-primer-pcm/README.md). Two processes each
run one initial order, four warm-up orders and twenty measured orders
of «prueba de voz del lector de pantalla». The measurement goes from
the speech order to the first nonzero sample in the PipeWire callback,
on a null sink.

The reader maps Daniela's speed percentage to eSpeak between 80 and
450 words per minute (`speed_espeak` in `startup_layer`). The user's
own setting lives on their machine, so the series cover the default
rate, a fast rate and the ceiling: 175, 300 and 450.

## Setup

- VM 201 at the reference allocation: `cores: 4`, `cpulimit: 2`,
  `affinity: 0-7`, checked with `qm config 201` and restored to
  `cores: 8`, `cpulimit: 0` afterwards.
- Release probe from commit `03c4635e`, sha256 `219db7029c1e5a5e…`.
- `BLINDTEXT_FIRST_PCM_SPEED=<rate> scripts/audio-null.sh -- python3
  scripts/measure-first-pcm.py <probe> <folder>`, then
  `scripts/first_pcm.py` on both series.

## Results

The rate was applied: one phrase took 48,489 samples at 175, 29,182 at
300 and 21,208 at 450.

- 175 wpm: p50 20.63 and 20.91 ms, p99 21.36 and 21.25 ms.
  Summary.
- 300 wpm: p50 20.58 and 20.54 ms, p99 21.33 and 21.19 ms.
  Summary.
- 450 wpm: p50 20.94 and 20.58 ms, p99 21.35 and 21.20 ms.
  Summary.

The first PCM does not depend on the speech rate. The rate changes how
long the phrase lasts, not how soon its first sample reaches the
callback. This credits `f10.024`.
