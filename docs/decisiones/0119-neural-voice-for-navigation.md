# 0119. A second neural voice for navigation

Date: 2026-12-23. It closes f12.042 and extends decision 0075,
which [decision 0130](0130-daniela-measures-her-pace.md) replaced later.

## Context

Daniela High needs 77 to 140 ms until her first audio, above the target of
60 ms at p95. A medium Piper voice meets the target. The reader only loaded
files with Daniela's names, and its mixed voice navigated with eSpeak.

## Decision

- `--navigation-voice FOLDER` gives the mixed voice a second Piper voice.
  It speaks everything except Say All, which stays with Daniela.
- The folder and its files share one name, with the layout of Daniela:
  `NAME/NAME.onnx.json` and `NAME/transmision/NAME.encoder.onnx` and
  `NAME.decoder.onnx`. The files must be regular files, not links.
- eSpeak only gives phonemes to both voices. One queue orders all phrases.
- If the voice is missing or has another sample rate, eSpeak navigates and
  the greeting says so.
- Several environments of one process may share the pool of ONNX Runtime
  when they ask for the same configuration. ONNX Runtime counts their use.
- The first chunk stays at ten frames in this mode. With a medium voice,
  two frames gained nothing beyond the noise.

## Verification

- Real models in VM 201: order, interruption and first audio.
  [Measurement](../mediciones/2026-12-23-navigation-voice/README.md).
- Unit tests of the option and of the shared environment.

## Consequences

- The second voice adds about 63 MB of weights, so it stays optional.
- No package installs a medium voice. The user has to choose one and
  accept its licence.
