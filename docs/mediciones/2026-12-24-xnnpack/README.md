# Daniela with XNNPACK

Date: 2026-12-24. Point `f13.014`.

## Environment

- ONNX Runtime 1.31.1 built from its source with the XNNPACK provider, which
  the official package does not include. [Build](build-runtime.sh).
- [A test patch](patch.py) registers the provider when a variable asks for
  it, so every series uses the same library.
- The aarch64 guest of
  [the ARM measurement](../2026-12-24-aarch64/README.md).
- Five rounds that alternate the three modes, 4 repetitions of each phrase
  per round. [Rounds](run-rounds.sh).

## Results

Milliseconds until the first audio, median of 20, for the short, medium and
long phrases.

- Processor alone, 4 threads: 42, 50 and 76. Data.
- XNNPACK with 1 thread, plus 4 of the runtime: 43, 52 and 78.
  Data.
- XNNPACK with 4 threads, plus 1 of the runtime: 113, 142 and 194.
  Data.

The processor alone with 1 thread needed 112, 129 and 187 in the ARM
measurement.

## Reading

- With XNNPACK registered, Daniela speaks as fast as without it.
- Giving the threads to XNNPACK leaves her as slow as with one thread. So
  the provider does little or none of her work. The nodes that it took were
  not listed.

## Limits

The computer was also doing other work in the last two rounds, which raised
the times of the first two modes. The first three rounds, without that load,
lead to the same reading. An x86-64 processor was not measured.

## Decision

The reader does not use XNNPACK. It has no gain here, and it would require
a build of the runtime of our own.
