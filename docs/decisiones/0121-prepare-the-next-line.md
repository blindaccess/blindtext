# 0121. Prepare the next line in advance

Date: 2026-12-23. It closes f12.032, f12.033 and f12.034.

## Context

Daniela High needs about 90 ms until her first audio. During flat and web
review the next line is usually the one that follows in the same direction.

## Decision

- After each line of review, the reader gives Daniela the next one in the
  direction of the movement. She prepares it only when she has nothing to
  say, and keeps it in her phrase cache.
- The same worker does it, instead of the separate `hilo_especulacion` of
  the architecture. Two inferences at once would compete for the cores.
- Any real order replaces the hint, and the worker abandons the preparation
  between two steps of the model.
- Only Daniela alone does it. eSpeak needs no preparation, and the mixed
  voice navigates with a fast voice (decision 0119).
- It is always on. From two seconds per line it removes the wait without
  more CPU. At one second it costs 23 % more CPU and 5 ms
  of median, which nobody hears.

## Verification

- [Measurement](../mediciones/2026-12-23-anticipated-lines/README.md).
- Unit tests of the hint, its replacement and its cancellation.
