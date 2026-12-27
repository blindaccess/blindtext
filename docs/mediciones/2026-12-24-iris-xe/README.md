# Daniela on an Intel Iris Xe graphics card

Date: 2026-12-24. Points `f13.020`, `f13.023`, `f13.031` and `f13.035`.
[Decision 0128](../../decisiones/0128-daniela-on-a-graphics-card.md).

## Environment

- The Iris Xe graphics of the i5-1240P that hosts VM 201, in a Debian 13
  container with the same cores as the VM, which was idle.
- Debian 13 does not package Intel's driver. Its compute runtime
  26.44.40734.8 and its compiler 2.43.9 come from Intel's releases.
- ONNX Runtime 1.31.1, its OpenVINO plugin 1.9.0 and its WebGPU plugin 0.6.0
  over Mesa 25.0.7.
- Daniela High with two threads. [Series](series.sh), [phrases](phrases.py)
  and [probe of the decoder](accelerator-probe.rs), which runs as an example
  of `ffi_onnxruntime`.
- Revision `bf2957a7`. The scripts use its benchmark profile, which later
  revisions do not accept.

## What first audio means here

These series count the first audio that the engine delivers. In that revision
it began with silence, so the voice was heard later: at 26, 72 and 106 ms with
the card, and at 59, 314 and 338 with the processor.
[Decision 0130](../../decisiones/0130-daniela-measures-her-pace.md) removed
that silence. The voice now starts at 27, 38 and 74 ms with the card, and at
92, 100 and 134 with the processor
([measurement](../2026-12-24-daniela-first-sound/README.md)).

## What kept her off the card

- The card returns the audio in memory that it shares with the processor.
  The reader only accepted memory of the processor, so each phrase failed and
  she went back to it.
- The card compiles each new width for seconds. The reader now decodes with
  two fixed widths.
- The one-dimensional operations of the decoder are slow there. The same
  operations in two dimensions with a height of one give the same audio, with
  a difference 112 dB below it.

## Phrases

Milliseconds until the first audio and until the whole phrase, medians for a
phrase of 0.4, 1.4 and 4.3 seconds. Data.

- Card: 27 and 57. 38 and 128. 73 and 405.
- Processor: 59 and 153. 70 and 499. 105 and 1,498.
- OpenVINO on the processor: 61 and 184. 72 and 502. 104 and 1,380.
- Processor with the previous decoder: 67 and 177. 80 and 564. 119 and 1,585.
- Card with the previous decoder, first audio: 87, 98 and 132.

With the card she uses 0.19 seconds of processor for each second of voice,
instead of 0.71.

## Installer

In a new account the package chose the processor. After installing OpenVINO
the same tool chose the card. It counts the time until the voice of the two
shorter phrases, at p99: 39 ms with the card, 104 with the processor and 159
with OpenVINO on the processor. Log and
[profile](hardware_profile.toml), of 2026-12-25.

**Defect found and fixed.** The tool left the mixed voice that it had chosen
for the processor. With `--choose-voice` it now gives navigation back to
Daniela when the device is fast enough.

## Precision

Milliseconds to decode 32 and 64 frames. Data.

- 16 bits, the default of the driver: 16.7 and 29.9. The difference from the
  processor is 29 to 32 dB below the audio with a random input. With the
  latent of a real phrase it was 38 dB below.
- 32 bits: 46.8 and 85.0, with a difference 106 to 109 dB below.

The reader keeps 16 bits. Nobody has compared both by ear.

## Fixed widths

Decoding 16, 24, 32, 48, 64 and 96 frames takes 10.4, 13.9, 16.7, 23.3, 29.7
and 43.8 ms (data). Each window loses 16 frames of margin
at each inner edge. First audio and whole phrase with four pairs of widths:

- 24 and 64: 24 and 54. 35 and 125. 71 and 407.
- 32 and 64: 27 and 57. 39 and 129. 73 and 406.
- 32 and 96: 27 and 71. 38 and 126. 74 and 340.
- 48 and 96: 34 and 34. 44 and 112. 81 and 326.

The reader uses 32 and 64. With 24 the first audio gains 3 ms, but it lasts
half as long, and the next window has less time to arrive.

An NPU only accepts fixed widths, so it receives the same two. It was not
tested ([`f13.022`](../../plan/publicacion-minima.md)).

## WebGPU over Vulkan

It needs no driver of the manufacturer. Milliseconds to decode 18, 32, 64, 96
and 160 frames. Data.

- WebGPU: 41, 55, 103, 160 and 279.
- Processor: 54, 95, 190, 287 and 491.
- OpenVINO on the card, 32, 64 and 96 frames: 17, 30 and 44.

It is 1.3 to 1.8 times as fast as the processor and accepts any width without
compiling. The reader does not add it, because OpenVINO is more than three
times as fast on the same card.

## Rest

Milliseconds to decode 32 frames after a pause, median and maximum.
Data.

- No pause: 17.1 and 18.5.
- 100 ms: 16.8 and 17.9.
- 1 s: 16.9 and 18.6.
- 10 s: 16.9 and 17.5.

The card does not need anything to keep it awake.

## With other work

First audio of the three phrases. Data.

- Card, while another program decodes on it without a pause: 52, 68 and 131.
- Card, with four programs that never leave the processor: 31, 48 and 99.
- Processor, with the same four programs: 93, 112 and 178.

## Start and memory

The engine is ready in 1.7 s the first time and in 1.2 s with its cache of
compiled programs, which takes 65 MB. The benchmark used up to 787 MB with
the card and 336 MB with the processor.

## Limits

- No desktop was drawing on the card.
- The p99 of the installer comes from 12 samples, so it is the slowest one.
