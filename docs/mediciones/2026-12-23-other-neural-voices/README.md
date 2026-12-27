# Kokoro and Supertonic in the engine of the reader

Date: 2026-12-23. Points `f12.025` and `f12.026`.

## What was tried

- Kokoro 82M in its streaming export, smallest fixed size (96, fp16), voice
  `ef_dora`. Model `msgflux/Kokoro-82M-streaming-onnx`, revision
  `31b4170`. Apache 2.0.
- Supertonic 3 from the archived weights, voice `F1`, with 5 and 2 steps.
  Model `supertone-oss-archive/supertonic-3`, revision `aafc6e3`.
  OpenRAIL-M, which adds conditions of use.

Both run on the reader's own ONNX Runtime binding, in the example
`other_voices_benchmark`. [prepare.py](prepare.py) turns the phrases into
the inputs of each model, with the phonemes of eSpeak for Kokoro.

## Environment

The aarch64 guest of
[the ARM measurement](../2026-12-24-aarch64/README.md), with 4 threads and
5 repetitions after 3 warm-ups. Daniela needs 46 ms for a short phrase and
80 ms for a long one on the same guest.

## Results

Milliseconds until the first audio, median and maximum, for "Sí.",
"Guardar como, botón." and a line of 13 words.

- Kokoro: 943 and 954. 977 and 980. 997 and 1,001.
- Supertonic, 5 steps: 281 and 284. 415 and 419. 739 and 742.
- Supertonic, 2 steps: 127 and 130. 191 and 192. 346 and 347.

The audio of both has a normal level and the expected length. The user
listened to them on 2026-12-24 and found both metallic and robotic. Daniela is
the best of the three
(listening).

## Reading

- The streaming export of Kokoro has a fixed size, so one word costs almost
  the same as a line: about one second.
- Supertonic delivers the whole phrase at once. Its first audio grows with
  the text, and with 2 steps it is still three times slower than Daniela.

## Decision

Neither replaces Daniela, and neither can be used for navigation. The
reader does not add them as voices. The example stays in the repository to
measure them again if a smaller or truly incremental export appears.
