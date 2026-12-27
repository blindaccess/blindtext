# PipeWire monitor calibration

The private Debian PipeWire graph played 1,000 Hz and 500 Hz tones at
48 kHz. Each tone lasted 360 ms and the second began 580 ms after the
first. The recorded PCM reproduced both frequencies. The recorder's
monotonic spans lasted 359.86 and 359.99 ms, with 580.05 ms between
onsets. Each non-silent block reported valid first and last sample
positions. Tone record and spans.

The measurement validates the existing
monitor recorder for `f01.002` and
the known-tone calibration for `f01.003`. It verifies the test graph
and timestamps. Physical output is measured separately in `f01.023`.
Reproducible test.

The standalone test also passed on the tree that had already passed all
eight Debian gates. Repeat and
Debian manifest.
