# BlindText and Daniela on 64-bit ARM

Date: 2026-12-23. Point `f13.032`.

## Environment

- Debian 13 for arm64 in a virtual machine of an Apple M5, with 4 cores,
  4 GB and kernel 6.12.118. The guest runs ARM instructions natively.
- The official ONNX Runtime 1.31.1 for aarch64, on the processor.
- Daniela through `piper_benchmark`, 20 repetitions of three phrases, with
  profiles `1,2,64,128,16`, `2,2,64,128,16` and `4,2,64,128,16`.

## Build and tests

The release build finishes without changes to the code. The workspace tests
gave 2,470 passes and 32 failures, all because the guest had no
`libxkbcommon0`. With the library installed, the three affected crates gave
226 passes and no failure.

## First audio

Milliseconds, p50, p95 and maximum, for the short, medium and long phrases.

- 1 thread: 112, 118, 125. 129, 131, 135. 187, 196, 204.
- 2 threads: 66, 68, 68. 77, 79, 82. 113, 117, 121.
- 4 threads: 46, 46, 48. 54, 58, 61. 80, 86, 87.

Data: 1 thread, 2 and
4.

## Limits

The M5 is faster than the small ARM boards. These numbers prove that the
reader and the voice work on aarch64, not that any ARM machine is fast
enough. The guest had no sound device, so nothing was listened to here.
