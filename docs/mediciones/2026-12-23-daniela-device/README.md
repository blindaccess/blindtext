# Choose Daniela's device on the installation target

Date: 2026-12-23. It covers f13.009, f13.010, f13.013, f13.024, f13.036 and
f39.006. [Decision 0122](../../decisiones/0122-choose-daniela-device.md).

## Environment

- VM 201 with four CPUs, a limit of two and affinity 0-7, on an i5-1240P.
- Debian 13, ONNX Runtime 1.31.1 and its OpenVINO plugin 1.9.0.
- Daniela High with two threads. The VM has no graphics card and no NPU.
- The packaged installer ran in a disposable account.
  Transcript and [published profile](hardware_profile.toml).

## Result

Each device spoke three phrases four times after warmup and four times
after ten seconds of rest. Times are p99 until the first audio.

- Native processor: 108.0 ms warm and 106.3 ms after rest, real-time
  factor 0.36. Winner.
- OpenVINO on the processor: 116.7 ms warm and 113.9 ms after rest,
  real-time factor 0.37.

With twelve samples for each state, p99 is the slowest sample.

The winner is over the 60 ms target for navigation, so the installer left
the mixed voice: eSpeak navigates and Daniela reads. The next check found
nothing changed and ended in 0.13 s without measuring.

## oneDNN

OpenVINO's processor plugin contains Intel's oneDNN, built from
`src/plugins/intel_cpu/thirdparty/onednn`. That series is therefore the
oneDNN test. It was 8 % slower than the native kernels of ONNX Runtime.

## Cost of ONNX Runtime around OpenVINO

`profiled-runtime.c` turns on the profile of each session without changing
the reader. `layer-cost.py` subtracts the time of the nodes from the time
of the run. Values.

- Encoder: 25 us at p50 and 38 us at p95, in runs of 25 ms.
- Decoder: 24 us at p50 and 33 us at p95, in runs of 203 ms.

OpenVINO receives each model as one node. Its own C API could save at most
those 25 us per run, about 0.1 % of the time. It does not justify a second
binding.

The native values of the file also include the profiler, which writes 2477
events for each encoder run. They are not the cost of a normal run.

## Repeat

```sh
scripts/package-daniela.sh --salida FOLDER --benchmark-binary piper_benchmark
FOLDER/blindtext-daniela-es_AR-high-debian13-x86_64/instalar.sh
docs/mediciones/2026-12-23-daniela-device/measure-layer.sh \
  piper_benchmark profiled-runtime.so libonnxruntime.so PLUGIN VOICE EMPTY_FOLDER
```

## Not verified

- An NPU. Its choice is covered by tests with a synthetic benchmark.

A graphics card was verified the next day
([Iris Xe](../2026-12-24-iris-xe/README.md)).
