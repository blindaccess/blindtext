# 0127. The silent output can rest

Date: 2026-12-24. Points `f09.017` and `f09.036`.

## Context

The reader keeps its output awake, so that the first sound never waits for
it. That costs [about 0.3 W](../mediciones/2026-12-24-awake-output/README.md).

The review of the audio phase found that the battery setting of `f09.017`
existed in the domain and in the stream, but the reader never used it: no
preference reached it.

## Decision

The `output-awake` preference says when the silent output stays awake:

- `always`, the default. Nothing changes.
- `plugged-in` lets it rest only on battery. An unknown power source counts
  as plugged in, because a desktop computer has no battery.
- `never` lets it rest with any power source.

It works like this:

- After 10 seconds without voice the reader pauses its stream. The session
  manager suspends the device 5 seconds later.
- The key that cuts the voice starts the stream again, before the
  application answers. A phrase that no key asked for starts it too.
- The power source is read after the silence and in its own thread, because
  some laptops take long to answer.
- Playback through ALSA, without PipeWire, does not rest.

Changing `node.always-process` was discarded. An active stream keeps its
output running even without that property, so it saved nothing.

## Consequences

- Starting the stream again costs less than the VM can tell in 20 keys: 13.3 ms
  of mean awake and 14.8 after a rest. On the laptop, waking the suspended
  card added 2.8 ms of median and 7.8 ms at p95
  ([decision 0117](0117-physical-audio-settings.md)).
- An output that is slow to wake can lose the start of a phrase. That is why
  the default is `always`.
- After each rest the reader asks PipeWire once for its output, because
  headphones may have been connected meanwhile.
- Evidence.
