# 0130. Daniela measures her pace

Date: 2026-12-24. It replaces
[decision 0075](0075-primer-tramo-de-lectura-mixta.md).

## Context

Fixed sizes, two frames and then 64, left a pause after a first segment that
nobody could hear. The right size depends on the processor, on its load and
on the speed of the voice.

## Decision

- The reader measures how long the device takes for each frame. It starts
  with the warm-up and keeps the median of the last three windows from one
  phrase to the next.
- The first segment is the smallest one whose audio lasts until the second
  arrives. The next ones are as large as the pending audio allows, up to 128
  frames, because larger ones cost less.
- Shortening the audio keeps some of it until more arrives. The reader
  measures that part with silence when it starts, and the first segment covers
  it too (added on 2026-12-25).
- One sixth is added to the measured time, and no segment has less than eight
  frames, in case the system delays the next one.
- The silence before the voice, below -50 dBFS, is not played.
- Reading and navigation follow the same rule.
- The margin between segments is 13 frames, the smallest one that gives the
  same audio.
- A device with fixed windows fills them instead of choosing sizes.
- The benchmark and the installer count the time until the voice.

## Consequences

- On the processor of the VM the voice of a usual phrase starts at 100 ms
  instead of 314, without pauses
  ([measurement](../mediciones/2026-12-24-daniela-first-sound/README.md)).
- A very short word starts 33 ms later than before, but it is no longer cut
  in two.
- Older measurements of her first audio counted the silent start.
- At 375 words per minute a phrase starts 20 ms later than with the first
  version of this decision. It is no longer interrupted, so it ends earlier
  ([measurement](../mediciones/2026-12-25-long-texts/README.md)).
