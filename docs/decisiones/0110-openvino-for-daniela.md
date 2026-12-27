# 0110. OpenVINO as an optional device for Daniela

Date: 2026-12-21. Points `f13.011`, `f13.012`, `f13.015` to `f13.019`,
`f13.033` and `f13.034`.

## Context

Daniela only ran on the CPU provider of ONNX Runtime. The official
OpenVINO plugin 1.9.0 registers with the pinned ONNX Runtime 1.31.1.

## Decision

- The `daniela-device` preference forces a device. Its default is `cpu`.
- `scripts/install-openvino.py` installs one pinned wheel, and only next
  to the ONNX Runtime library that was tested with it.
- The session refuses to split work with the CPU provider. A device runs
  the whole model or fails in the open.
- After any failure Daniela continues on the processor until the reader
  restarts. An interrupted phrase starts again from its beginning.
- Compiled models live in `~/.cache/blindtext/openvino`.

## Discarded

- OpenVINO on the CPU by default. It opens sooner with a filled cache,
  but its first sample comes later.
- Dropping the rest of an interrupted phrase. The listener would lose
  text without knowing it.
- Returning to the device on its own. A failing driver would interrupt
  every phrase.

## Undo

Set `daniela-device` to `cpu` and delete
`~/.local/lib/blindtext/openvino`.
