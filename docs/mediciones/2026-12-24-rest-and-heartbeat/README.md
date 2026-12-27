# First audio after silence, and a heartbeat for Daniela

Date: 2026-12-23. Point `f12.044`.

## Environment

- Virtual machine 201 at its reference: 4 cores, 2 CPUs of quota, Intel
  i5-1240P performance cores. ONNX Runtime 1.31.1 on the processor.
- Daniela through `piper_benchmark`, profile `2,2,64,128,16`, 34
  repetitions of a short, a medium and a long phrase in each series.
- Before each phrase the process sleeps 1, 10 or 60 seconds. The heartbeat
  synthesizes a short fragment, without playing it, every 5 seconds of a
  rest of 10 seconds. [Series](run-series.sh).
- The power is that of the whole processor package of the host, read from
  its energy counter. It includes the other guests.

## Results

Milliseconds until the first audio: p50, p95 and p99.

- After 1 s: short 66, 79, 83. Medium 77, 88, 99. Long 112, 133, 138.
- After 10 s, three series, 102 samples of each phrase: short 64, 85, 108.
  Medium 75, 106, 125. Long 109, 149, 185.
- After 60 s: short 64, 67, 109. Medium 75, 91, 126. Long 108, 121, 155.
- After 10 s with the heartbeat: short 65, 96, 109. Medium 75, 105, 107.
  Long 109, 153, 158.

With 34 samples the p99 is the worst sample.

Mean power during the series of 10 s: 11.1 W without the heartbeat and
13.5 W with it. The series of 60 s used 4.9 W.

## Reading

- The median does not depend on the rest: the model stays in memory and the
  processor wakes in microseconds.
- The slow answers appear in some samples of every series. A rest of 60 s
  has no more of them than a rest of 10 s, so they do not come from a cold
  model.
- The heartbeat leaves the short phrase equal, with a worse p95. The medium
  and long p99 are 18 and 27 ms lower, which is less than the difference
  between two series without it (104 and 125 ms in the medium phrase).

## Decision

BlindText does not adopt a heartbeat. It has no gain that these series can
tell from chance, and it costs about 2.4 W while the reader is silent.
