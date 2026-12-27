# Preparing the next line in advance

Evidence for f12.032, f12.033 and f12.034. VM 201, Debian 13, four CPUs
limited to two on the i5-1240P, ONNX Runtime 1.31.1, Daniela High alone,
release build.

The benchmark walks down a page of twelve lines and goes back one line
every eight. Each file has 144 lines: 72 with the preparation and 72
without it, in alternate rounds. The time goes from the order to the first
PCM in the reader's hands. The CPU covers the whole process per line,
including the line that is prepared.

Time that the user stays on each line:

- 4 s. First PCM: p50 from 88.2 to 0.17 ms, p95 from 109.4 to 0.32 ms.
  All 72 lines were ready. CPU per line: from 1.86 to 1.68 s.
- 2 s. First PCM: p50 from 86.6 to 0.17 ms, p95 from 108.5 to 0.20 ms.
  All 72 lines were ready. CPU per line: from 1.86 to 1.62 s.
- 1 s. First PCM: p50 from 95.4 to 100.3 ms, p95 from 118.5 to 120.8 ms.
  24 lines were ready, against 15 from the phrase cache alone. CPU per
  line: from 1.52 to 1.87 s.

What the numbers say:

- From two seconds per line every line starts at once, even after the step
  back, because the previous line is in the phrase cache. The CPU does not
  grow: the line would be synthesized anyway.
- At one second Daniela has no time to finish, and the work is abandoned.
  It costs 23 % more CPU and 5 ms of median.

Repeat with
`cargo run --release -p infrastructure_speech --example
anticipation_benchmark -- LIBRARY VOICE_FOLDER 2000`.

- 1 s, 2 s and
  4 s.
