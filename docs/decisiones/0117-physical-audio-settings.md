# 0117. Physical audio: 256 frames and no CPU latency request

Date: 2026-12-22. Points `f00.029`, `f01.022`, `f01.023`, `f09.022` and
`f09.033`.

## Context

These points need a physical x86_64 machine with direct audio. Until now
every number came from a virtual machine.

## Decision

- The HP laptop with a Core 2 Duo T5670 and an AD1981 codec is the
  physical machine for the final measurements. It is the only one
  available, and it is a lower bound: it has no AVX2 and no hybrid cores.
- The reader keeps asking for 256 frames. It was the only size without
  errors in four minutes; 128 had one and 64 had five.
- The reader does not open `/dev/cpu_dma_latency`. It would save 43 µs per
  wake-up, under 1 % of a cycle, and it needs root and stops the CPU from
  resting.
- The reader keeps its output awake. Waking it costs about 3 ms of median
  and 8 ms at p95, and more if the codec is asleep too.

[Measurements](../mediciones/2026-12-22-physical-laptop/README.md).

## Consequences

- A result on this laptop does not decide anything about AVX2 or about
  performance and efficiency cores.
- Review the second and third choices with a processor that has deeper
  idle states.
