# Daniela on performance and efficiency cores (f12.043, f13.021)

The host of VM 201 is an Intel Core i5-1240P: four performance cores (CPU
0 to 7, two threads each) and eight efficiency cores (CPU 8 to 15).
run-host.sh pins each of the four virtual CPUs from the
host, and [run-guest.sh](run-guest.sh) runs `piper_benchmark` with ONNX
Runtime 1.31.1, two threads and the reader's profile for long reading
(`2,10,16,128,16`). The groups ran in mirrored order, twice each, with 20
observations of three phrases per run and no CPU limit.

First audio, median and p95 of 40 observations, for the short, medium and
long phrase:

- Performance cores: 88.8 and 93.0 ms, 98.2 and 100.6 ms, 133.7 and
  136.4 ms.
- Performance cores with the process fixed to two of them: 86.7 and
  92.1 ms, 95.6 and 99.6 ms, 130.2 and 139.2 ms.
- Free, chosen by the host among its 16 CPUs: 89.0 and 90.4 ms, 99.2 and
  101.4 ms, 133.6 and 137.1 ms.
- Efficiency cores: 232.6 and 238.9 ms, 259.2 and 264.9 ms, 350.1 and
  357.9 ms.

Synthesis takes 0.45 to 0.72 of the length of the audio on performance
cores and 1.83 to 2.14 on efficiency cores. There the voice cannot keep up
with its own speech.

## Result

- The inference threads must stay on performance cores. The reader does
  that already: the voice thread takes their mask before it creates the
  ONNX Runtime threads, which inherit it
  ([decision 0109](../../decisiones/0109-thread-priority.md)). A phrase
  cannot migrate to an efficiency core.
- Fixing the process to two CPUs saves 2 to 3.5 ms of median and its p95
  for the long phrase is worse. The reader keeps the whole group, so other
  work on one core does not stop the voice.
- On an idle host the free run matches the performance cores. The mask
  protects against load and power saving, which this does not measure.

The cores are physical, but the system under test is a virtual machine.
Inside it all CPUs look alike, so the reader's own detection was checked
separately with a simulated topology
(evidence).

Summary, made by [summarize.py](summarize.py).
