# 0128. Daniela on a graphics card

Date: 2026-12-24. Points `f13.020`, `f13.023`, `f13.031` and `f13.035`. It
extends [decision 0110](0110-openvino-for-daniela.md) and
[decision 0122](0122-choose-daniela-device.md).

## Context

The reader could ask OpenVINO for a graphics card, but it had never run on
one. On an Iris Xe every phrase failed and Daniela went back to the processor.

## Decision

- A graphics card or an NPU decodes with two fixed widths, 32 frames for the
  first window and 64 for the others. The end of a phrase repeats its last
  frame to fill the window, and that part is not played.
- The encoder stays on the processor there. The length of a phrase is only
  known after encoding it, and encoding takes from 10 to 56 ms.
- The package carries the decoder with its operations in two dimensions. The
  audio is the same, and the processor is also faster with it.
- The reader accepts audio in memory that the card shares with the processor.
- The precision is the default of the driver, 16 bits.
- The 60 ms rule that decides who navigates looks at the short and the medium
  phrase. The long one has three sentences, and only reading uses it.
- With `--choose-voice` the tool also returns navigation to Daniela when the
  device is fast enough. The check at login still leaves the voice alone.

Not added:

- WebGPU, three times slower than OpenVINO on the same card.
- A heartbeat, because the card does not get slower after a pause.

## Consequences

- On that card the voice of a navigation phrase starts in 27 to 38 ms. The
  processor needs 92 to 100
  ([measurement](../mediciones/2026-12-24-daniela-first-sound/README.md)).
- Debian 13 does not package Intel's driver, so the user installs it from
  Intel's releases. Without it Daniela speaks with the processor, as before.
- An existing installation keeps working with its decoder. A card needs the
  new one to be faster than the processor.
- [Measurement](../mediciones/2026-12-24-iris-xe/README.md).
