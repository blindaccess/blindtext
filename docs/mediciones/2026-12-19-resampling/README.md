# Keep PipeWire conversion to 48 kHz

For f09.024 retain the native synthesis rate and let PipeWire convert
to the graph rate. The local linear interpolator attenuated the high
test tone and produced a strong spectral image. Optimizing that
interpolator with SIMD would leave the same signal error. A different
filter would need a new comparison.

## Measurement

Run the [probe](resampling.py) from the repository root in the reference VM.

```sh
flock -o ~/verificar.cerrojo timeout -k 5s 65s bash scripts/audio-null.sh -- \
    python3 docs/mediciones/2026-12-19-resampling/resampling.py
```

The reference used the system PipeWire and pw-cat
1.4.2. Each input was a two-second 22,050 Hz sine wave with peak
amplitude 0.5, duplicated to stereo. The local path interpolated two
adjacent samples at each output position before submitting 48 kHz PCM.
The other path submitted native PCM. Both recordings used the same
private sink monitor at 48 kHz. The probe analyzed a one-second window
starting half a second after signal onset.

The results report the amplitude at the fundamental and
at the first image frequency, 22,050 Hz minus the test frequency.
The image level uses the measured fundamental as its reference.

- At 1 kHz PipeWire returned 0.500 and linear interpolation returned 0.497.
- At 4 kHz PipeWire returned 0.500 and linear interpolation returned 0.448.
- At 8 kHz PipeWire returned 0.500 and linear interpolation returned 0.318.
  The local 14,050 Hz image reached 0.103, about 9.8 dB below the
  fundamental. PipeWire's measured image was below 0.000001 for all
  three tones.

This is a signal quality decision. The probe measures individual
frequency bins in one channel. It cannot establish broadband noise,
speech intelligibility, physical latency or relative processor cost.
The earlier [Daniela recordings](../2026-11-28-remuestreo-daniela/README.md)
cover the native speech path. The restored guest has
eight CPUs and no CPU limit.

The restored guest passed the Insert and
Caps Lock controls and the complete gate.
The manifest matched 1,315 sources. Cleanup
removed the guest target.
